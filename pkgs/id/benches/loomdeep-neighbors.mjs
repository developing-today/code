// Run on Fleet with Node 24 after building apps/loomdeep/realm/realm.wasm.
// Oracle: a busy realm cannot change the checkpoint, clock, seat or
// conditional view of its neighbors. No network, real IDs or live bindings.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { Realm } from "../../id-explorer/src/realms.mjs";

const boundaryOnly = process.argv[2] === "--boundaries";
const progressOnly = process.argv[2] === "--progress-comparison";
if (process.argv.length !== (boundaryOnly || progressOnly ? 3 : 2)) {
  throw new Error("usage: node benches/loomdeep-neighbors.mjs [--boundaries|--progress-comparison]");
}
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

// Run both populations on the same four worlds with fresh databases.
// The number of occupied seats determines the tick budget. The world
// capacity determines the version stride, including in a half-full world.
for (const owners of boundaryOnly || progressOnly ? [] : [256, 512]) {
  const rooms = [17, 18, 19, 20].map(open);
  try {
    await exercise(rooms, owners);
  } finally {
    for (const room of rooms) room.close();
  }
}

async function exercise(rooms, owners) {
  const [active, ...quiet] = rooms;
  const owner = actor(owners);
  const idle = [];
  const deliveries = [];
  const versions = [];
  let capacity;
  let period;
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

  // Only realm 17 spent 35 days asleep. Each room uses the same
  // synthetic owners and compiled module, with independent storage.
  for (const room of rooms) {
    const t = room === active ? now - absence : now;
    for (let i = 1; i <= owners; i++) {
      const joined = room.play(actor(i), {command:"join",version:0}, t);
      assert.equal(joined.status, 200);
      const state = await joined.json();
      capacity ??= state.capacity;
      period ??= state.period;
      assert.equal(state.capacity, capacity);
      assert.equal(state.period, period);
      assert.equal(state.world, room.world);
      assert.equal(state.me, i);
      assert.ok(Number.isSafeInteger(state.version) && state.version > capacity);
      if (room === active) versions[i] = state.version;
      assert.equal(state.version, versions[1] + i - 1);
      room.tag = joined.headers.get("etag");
    }
    assert.equal(room.writes(), owners);
    room.original = room.raw();
    assert.ok(JSON.parse(room.original).checkpoint.startsWith("LR2|" + room.world + "|"));
  }
  assert.equal(capacity, 512);
  assert.equal(period, 300_000);
  assert.equal(new Set(rooms.map(room => room.tag)).size, rooms.length);
  assert.equal(quiet[0].play(owner, null, now, active.tag).status, 200);
  assert.equal(quiet[0].play(actor(owners - 1), null, now, quiet[0].tag).status, 200);

  // Even a correctly versioned order must wait for clock recovery.
  const early = {command:"go 1 1", version:versions[owners]};
  const refused = active.play(owner, early, now);
  assert.equal(refused.status, 409);
  assert.match((await refused.json()).error, /Catching up/);
  const days = absence / period;
  const chunk = Math.floor(16384 / owners);
  const passes = Math.ceil(days / chunk);
  let frame;
  let token;
  let bodies = 0;
  let day = chunk; // The rejected order still advanced the first pass.
  do {
    rounds++;
    if (rounds % 16 === 0) for (const room of rooms) room.restart();
    const response = active.play(owner, null, now, token, !!token);
    revalidate();
    const text = await response.text();
    bodies += Buffer.byteLength(text);
    const next = JSON.parse(text);
    day = Math.min(day + chunk, days);
    assert.equal(next.behind, days - day);
    if (rounds === 1 || rounds === 11 || day === days) {
      assert.equal(response.status, 200, "first, lost-reply and final reads need full maps");
      assert.equal(next.day, day);
      assert.equal(next.me, owners);
      assert.equal(next.version, versions[owners]);
      assert.equal(next.world, active.world);
      token = response.headers.get("etag");
      assert.ok(token);
      frame = next;
    } else {
      assert.equal(response.status, 202, "an uninterrupted intermediate read needs progress only");
      assert.ok(next.nextTag && next.behind > 0);
      if (rounds !== 10) token = next.nextTag; // Drop exactly one progress reply.
    }
    assert.ok(rounds < passes);
  } while (day < days);
  assert.equal(rounds, passes - 1);
  assert.equal(frame.day, days);
  assert.equal(frame.nextAt, now + period);
  assert.equal(active.writes(), owners + passes);
  // An LR1 seat number is never a current LR2 order version.
  assert.equal(active.play(owner, {...early, version:owners}, now).status, 409);
  if (owners === capacity) {
    assert.equal(active.play(actor(owners + 1), {command:"join",version:0}, now).status, 409);
  }

  // Four passes over all owners. Drop each acknowledgement, retry the
  // old version, then verify exactly one committed change after restart.
  for (let round = 0; round < 4; round++) {
    for (let id = 1; id <= owners; id++) {
      const seat = actor(id);
      const order = { command:"go " + (id + round) + " " + (100 + round), version:versions[id] };
      const before = performance.now();
      const response = active.play(seat, order, now);
      deliveries.push(performance.now() - before);
      assert.equal(response.status, 200);
      versions[id] += capacity;
      if (id % 64 === 0) active.restart();
      assert.equal(active.play(seat, order, now).status, 409);
      revalidate();
    }
  }
  active.restart();
  const end = await active.play(owner, null, now).json();
  assert.equal(end.version, versions[owners]);
  assert.equal(end.day, days);
  assert.equal(end.sites.length, owners);
  assert.equal(active.writes(), owners + passes + 4 * owners);
  assert.deepEqual(JSON.parse(active.raw()).members.map(m => m.version), versions.slice(1));
  for (const site of end.sites) {
    assert.equal(site.tx, site.id + 3);
    assert.equal(site.ty, 103);
  }
  for (const room of quiet) {
    assert.equal(room.writes(), owners);
    assert.equal(room.raw(), room.original);
  }
  const distribution = samples => {
    samples.sort((a,b) => a-b);
    return { count:samples.length, p95ms:samples[Math.ceil(.95*samples.length)-1], maxMs:samples.at(-1) };
  };
  console.log("ROOM ISOLATION", JSON.stringify({
    rooms: rooms.length, owners, capacity, halls:rooms.length * owners, days:day, daysPerPass:chunk,
    recoveryReads:rounds, recoveryBytes:bodies, accepted:distribution(deliveries),
    refusedRetries:deliveries.length, quietReads:distribution(idle), quietWritesAfterSetup:0,
  }));
}


// Freeze the 256-owner boundary independently of the long absence
// profile. Losing the first reply must not duplicate durable game days.
if (boundaryOnly) {
  for (const due of [63, 64, 65]) {
    const room = open(17);
    try {
      await checkBoundary(room, due);
    } finally {
      room.close();
    }
  }
}

async function checkBoundary(room, due) {
  const owner = actor(256);
  const viewer = actor(255);
  const period = 300_000;
  let initialVersion;
  let oldTag;
  for (let i = 1; i <= 256; i++) {
    const response = room.play(actor(i), {command:"join",version:0}, now - due * period);
    assert.equal(response.status, 200);
    if (i === 256) {
      const initial = await response.json();
      assert.equal(initial.day, 0);
      assert.equal(initial.period, period);
      initialVersion = initial.version;
      oldTag = response.headers.get("etag");
      assert.ok(oldTag);
    }
  }
  assert.equal(room.writes(), 256);
  // Drop the response after the host has committed. The old tag belongs
  // to both the pre-cut checkpoint and the other viewer.
  room.play(owner, null, now, oldTag, true);
  assert.equal(room.writes(), 257);
  room.restart();

  const recovered = room.play(viewer, null, now, oldTag, true);
  assert.equal(recovered.status, 200);
  const frame = await recovered.json();
  assert.equal(frame.me, 255);
  assert.equal(frame.day, due);
  assert.equal(frame.behind, 0);
  assert.equal(frame.nextAt, now + period);
  const catchupWrites = due > 64 ? 2 : 1;
  assert.equal(room.writes(), 256 + catchupWrites);

  const order = {command:"go 10 100",version:initialVersion};
  assert.equal(room.play(viewer, order, now).status, 409);
  assert.equal(room.writes(), 256 + catchupWrites);
  const accepted = room.play(owner, order, now);
  assert.equal(accepted.status, 200);
  const after = await accepted.json();
  assert.equal(after.me, 256);
  assert.equal(after.day, due);
  assert.equal(after.version, initialVersion + after.capacity);
  const committed = room.raw();

  room.restart();
  assert.equal(room.play(owner, order, now).status, 409);
  const reloaded = room.play(owner, null, now, accepted.headers.get("etag"));
  assert.equal(reloaded.status, 304);
  assert.equal(reloaded.body, null);
  assert.equal(room.writes(), 257 + catchupWrites);
  assert.equal(room.raw(), committed);
  console.log("RECOVERY_BOUNDARY_OK=" + due + " catchupWrites=" + catchupWrites + " acceptedOrderWrites=1");
}

// Opt-in clients must use less bandwidth without a different clock,
// durable result or first opportunity to issue an order. One progress
// response is lost after commit; its next request must get a full frame.
if (progressOnly) {
  const fullRoom = open(17);
  const progressRoom = open(17);
  try {
    const full = await measureProgress(fullRoom, false);
    const compact = await measureProgress(progressRoom, true);
    assert.deepEqual(compact.frame, full.frame);
    assert.deepEqual(compact.durable, full.durable);
    assert.deepEqual(full.statuses, [200, 200, 200, 200, 200]);
    assert.deepEqual(compact.statuses, [200, 202, 200, 202, 200]);
    assert.equal(full.writes, 262);
    assert.equal(compact.writes, full.writes);
    assert.ok(compact.bytes < full.bytes, "progress must save wire-body bytes after a lost response");
    console.log("RECOVERY_PROGRESS_COMPARISON_OK", JSON.stringify({
      legacyBytes: full.bytes, progressBytes: compact.bytes,
      savedBytes: full.bytes - compact.bytes, passes: compact.statuses.length,
      writesIncludingJoins: compact.writes,
    }));
  } finally {
    fullRoom.close();
    progressRoom.close();
  }
}

async function measureProgress(room, progress) {
  const due = 257;
  const period = 300_000;
  const owner = actor(256);
  let initialVersion;
  for (let i = 1; i <= 256; i++) {
    const joined = room.play(actor(i), {command:"join",version:0}, now - due * period);
    assert.equal(joined.status, 200);
    if (i === 256) initialVersion = (await joined.json()).version;
  }

  const statuses = [];
  let bytes = 0;
  let frame;
  let token;
  for (let pass = 1; pass <= 5; pass++) {
    const response = room.play(owner, null, now, token, progress);
    statuses.push(response.status);
    const raw = await response.text();
    bytes += Buffer.byteLength(raw);
    const body = JSON.parse(raw);
    const day = Math.min(64 * pass, due);
    assert.equal(body.behind, due - day);
    assert.equal(room.writes(), 256 + pass);
    if (response.status === 202) {
      assert.deepEqual(Object.keys(body).sort(), ["behind","nextTag"]);
      assert.ok(body.nextTag);
      if (pass !== 2) token = body.nextTag;
    } else {
      assert.equal(response.status, 200);
      assert.equal(body.day, day);
      assert.equal(body.me, 256);
      assert.equal(body.version, initialVersion);
      token = response.headers.get("etag");
      assert.ok(token);
      frame = body;
    }
    if (pass === 2) room.restart();
  }
  assert.equal(frame.day, due);
  assert.equal(frame.nextAt, now + period);
  const order = {command:"go 10 100",version:initialVersion};
  const accepted = room.play(owner, order, now);
  assert.equal(accepted.status, 200);
  assert.equal((await accepted.json()).version, initialVersion + 512);
  room.restart();
  assert.equal(room.play(owner, order, now).status, 409);
  const durable = JSON.parse(room.raw());
  delete durable.revision; // The two fixtures intentionally get distinct ETags.
  return {frame, durable, bytes, statuses, writes: room.writes()};
}
