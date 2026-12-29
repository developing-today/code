// Usage: node room-continuation.mjs [--endurance]. Node 24, Linux.
// Oracle: uninterrupted web guests (`../ABI.md`, `web_*` ABI v1) here,
// durable Plaza guests (`../../roc-world/ABI.md`: `plaza_update`,
// `plaza_view`, `plaza_records`, `plaza_wants`, `plaza_snapshot`,
// `plaza_restore`) in a child. Every restart occurs *after* SQLite
// commit and before a TCP reply.
import assert from "node:assert/strict";
import { fork } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { once } from "node:events";
import { mkdtemp, readFile, rm, stat } from "node:fs/promises";
import { createConnection } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { board, checkExpedition, expedition, open, spectator } from "./continuation-fixtures.mjs";

const endurance = process.argv.length === 3 && process.argv[2] === "--endurance";
if (!endurance && process.argv.length !== 2) {
  console.error("Usage: node room-continuation.mjs [--endurance]");
  process.exit(2);
}
const bounds = { roundMs: 5_000, rssKiB: 1536 * 1024, consecutiveLateRounds: 3 };
const now = () => performance.now();
const elapsed = start => +(now() - start).toFixed(3);

function stats(values) {
  assert.ok(values.length);
  values.sort((a, b) => a - b);
  const quantile = p => values[Math.ceil(p * values.length) - 1];
  return { count: values.length, p50: quantile(.5), p95: quantile(.95), p99: quantile(.99) };
}

// One persistent TCP connection per role. One outstanding action per room.
// Tests compare both seats and the spectator to the same public guest view.
async function connect(port, room, client, sockets) {
  const socket = createConnection({ host: "127.0.0.1", port });
  sockets.push(socket);
  socket.setNoDelay();
  socket.setEncoding("utf8");
  await once(socket, "connect");
  let pending, buffer = "";
  const send = msg => socket.write(JSON.stringify({ room: room.id, ...msg }) + "\n");
  client.call = msg => new Promise((resolve, reject) => {
    assert.ok(!pending);
    pending = { resolve, reject };
    send(msg);
  });
  socket.on("data", chunk => {
    buffer += chunk;
    if (buffer.endsWith("\n")) {
      assert.ok(pending, "unexpected acknowledgement");
      pending.resolve(JSON.parse(buffer));
      pending = undefined;
      buffer = "";
    }
  });
  socket.on("error", error => pending?.reject(error));
  socket.on("close", () => pending?.reject(new Error("disconnected")));
  client.noReply = send;
  client.pause = () => socket.pause();
  await verifyView(room, client, { ticket: client.ticket });
}

async function verifyView(room, client, options = {}) {
  const actual = await client.call({ op: "view", ...options });
  assert.deepEqual(actual, {
    room: room.id, seat: client.seat, seq: room.seq, screen: room.game.view(),
  });
}

async function makeRoom(id) {
  const title = id % 2 === 0 ? "loomdeep" : "tide-lines";
  const players = [100 * id + 13, 100 * id + 82];
  const bytes = await readFile(new URL("../../../apps/" + title + "/web/" + title + "-web.wasm", import.meta.url));
  const game = await open({ web: bytes }, "web", 0);
  const inputs = title === "loomdeep" ? expedition(players) : board("xsxwddxsxwxsxwddx", players);
  const role = (seat, role) => ({ seat, role, ticket: randomUUID() });
  const clients = [role(players[0], "play"), role(players[1], "play"), role(spectator, "watch")];
  if (title === "loomdeep") clients.push(role(0, "clock"));
  return { title, id, players, clients, game, inputs, seq: 0, index: 0, wins: 0 };
}

function advance(room) {
  const { game, inputs, players, title } = room;
  let player, key;
  do {
    [player, key] = inputs.next().value;
    room.index++;
  } while (player === spectator); // Watchers are refused before sequence allocation.
  if (key === "reset") {
    const final = game.records();
    assert.equal(final.app_result.outcome, "X");
    assert.equal(final.plays, 7);
    room.wins++;
  }
  room.seq++;
  game.update(player, key);
  if (title === "loomdeep" && room.seq >= 2) checkExpedition(game, room.index, game.records(), players);
  const client = room.clients.find(c => c.seat === player);
  room.last = { client, msg: { op: "input", seq: room.seq, key } };
  return room.last;
}

async function trial(population) {
  const extended = endurance && population === 128;
  const events = extended ? 4096 : 320;
  const cuts = [3, 255, 256, 257];
  if (extended) cuts.push(events - 1);
  const limits = { ...bounds, levelMs: extended ? 360_000 : 120_000 };
  const start = now();
  const directory = await mkdtemp(join(tmpdir(), "id-duels-"));
  const database = join(directory, "rooms.sqlite");
  const rooms = [];
  const times = { roundMs: [], inputCommitMs: [], playerAckMs: [], clockAckMs: [], lostCommitMs: [], reconnectMs: [] };
  const sockets = [];
  const metrics = { population, rooms: population / 2, eventsPerRoom: events, crashes: 0,
    playerCommands: 0, ticks: 0, durableUpdates: 0, idleUpdates: 0,
    peakHostKiB: 0, maxSnapshotBytes: 0, tcpBytes: 0, maxDbAndWalBytes: 0 };
  let host, exited, waitInfo, stalled;
  const dropped = new Map();
  let n = 0;
  function budget() {
    assert.ok(now() - start < limits.levelMs, "time budget");
    assert.ok(metrics.peakHostKiB + process.resourceUsage().maxRSS <= limits.rssKiB, "memory budget");
  }
  const watchdog = setTimeout(() => {
    console.error("Timeout", { lastPass, firstFailure: population, n, metrics });
    host?.kill("SIGKILL");
    process.exit(1);
  }, limits.levelMs);
  async function stop() {
    if (!host) return;
    host.kill("SIGKILL");
    for (const socket of sockets.splice(0)) {
      metrics.tcpBytes += socket.bytesRead + socket.bytesWritten;
      socket.destroy();
    }
    const [, signal] = await exited;
    host = undefined;
    assert.equal(signal, "SIGKILL");
  }
  async function inspect(full = false) {
    const response = new Promise(resolve => { waitInfo = resolve; });
    host.send(full ? "inspect" : "stats");
    const info = await response;
    metrics.peakHostKiB = Math.max(metrics.peakHostKiB, info.maxRSSKiB);
    metrics.maxSnapshotBytes = Math.max(metrics.maxSnapshotBytes, info.largest);
    budget();
    if (full) {
      assert.deepEqual(info.rooms, rooms.map(({ id, seq, game }) => ({
        id, seq, save: game.snapshot(), records: game.recordsRaw(), wants: game.wantsRaw(),
      })));
      const dbBytes = (await stat(database)).size + (await stat(database + "-wal")).size;
      metrics.maxDbAndWalBytes = Math.max(metrics.maxDbAndWalBytes, dbBytes);
    }
    return info.writes;
  }

  async function startHost(coldStart) {
    host = fork(new URL("./duel-service.mjs", import.meta.url), [], { stdio: ["ignore", "inherit", "inherit", "ipc"] });
    exited = once(host, "exit");
    host.on("exit", (code, signal) => {
      if (signal !== "SIGKILL" || !host.killed) {
        console.error("unexpected child exit", { lastPass, firstFailure: population, n, code, signal });
        process.exit(1);
      }
    });
    const ready = new Promise(resolve => {
      host.on("message", m => {
        if (m.port) return resolve(m.port);
        if (m.info) return waitInfo(m.info);
        assert.equal(m.seq, n);
        assert.ok(dropped.has(m.committed));
        dropped.get(m.committed)(m.committedNs);
        dropped.delete(m.committed);
      });
    });
    const roster = n ? undefined : rooms.map(({ id, title, clients }) => ({
      id, title, clients: id ? clients : [...clients, stalled],
    }));
    host.send({ database, roster, cut: cuts.find(x => x > n) ?? -1 });
    const port = await ready;
    await Promise.all(rooms.flatMap(room => room.clients.map(async client => {
      await connect(port, room, client, sockets);
      if (n && client.role === "play") times.reconnectMs.push(elapsed(coldStart));
    })));
    // Pause an independent spectator after the handshake. With no reads
    // outstanding for other clients, this must not hold up the next turn.
    await connect(port, rooms[0], stalled, sockets);
    stalled.pause();
    stalled.noReply({ op: "view" });
    for (const { id, clients: [player, , watch] } of rooms) {
      const next = { op: "input", seq: n + 1, key: "x" };
      assert.deepEqual(await watch.call(next), { error: "role" });
      assert.deepEqual(await player.call({ ...next, key: "tick" }), { error: "role" });
      assert.deepEqual(await player.call({ ...next, seq: n + 2 }), { error: "sequence" });
      if (rooms.length > 1) {
        const other = (id + 1) % rooms.length;
        assert.deepEqual(await player.call({ op: "view", room: other }), { error: "room" });
        assert.deepEqual(await player.call({ ...next, room: other }), { error: "room" });
      }
    }
    assert.equal(await inspect(true), 0);
  }

  try {
    for (let id = 0; id < population / 2; id++) rooms.push(await makeRoom(id));
    stalled = { role: "watch", seat: 98, ticket: randomUUID() };
    Object.assign(metrics, {
      spectators: rooms.length + 1, clockConnections: rooms.filter(r => r.title === "loomdeep").length,
      distinctPlayerConnections: population,
    });
    await startHost();
    let previous = 0, late = 0;
    for (n = 1; n <= events; n++) {
      const cut = cuts.includes(n);
      const round = now();
      const inputs = rooms.map(advance);
      stalled.noReply({ op: "view" });
      await Promise.all(inputs.map(async ({ client, msg }, id) => {
        const clock = client.role === "clock";
        if (clock) metrics.ticks++;
        else metrics.playerCommands++;
        const sent = now();
        // Linux monotonic clock shared by both processes on this runner.
        const sentNs = process.hrtime.bigint();
        let committedNs;
        if (cut) {
          const lost = new Promise(resolve => dropped.set(id, resolve));
          client.noReply(msg);
          committedNs = await lost;
          times.lostCommitMs.push(elapsed(sent));
        } else {
          const { committedNs: stamp, ...reply } = await client.call(msg);
          committedNs = stamp;
          times[clock ? "clockAckMs" : "playerAckMs"].push(elapsed(sent));
          const state = createHash("sha256").update(rooms[id].game.snapshot()).digest("hex");
          assert.deepEqual(reply, { seq: n, state }, "room " + id + " event " + n);
        }
        const ms = Number(BigInt(committedNs) - sentNs) / 1e6;
        assert.ok(ms >= 0 && ms <= now() - sent);
        if (!clock) times.inputCommitMs.push(+ms.toFixed(3));
      }));
      const duration = elapsed(round);
      times.roundMs.push(duration);
      // Do not accumulate work behind the one-second Loomdeep clock.
      late = duration >= 1000 ? late + 1 : 0;
      assert.ok(late < limits.consecutiveLateRounds, "three missed clock periods");
      assert.ok(duration < limits.roundMs, "round latency budget");
      if (cut || n === events) {
        assert.equal(dropped.size, 0);
        const writes = await inspect(true);
        assert.equal(writes, (n - previous) * rooms.length);
        metrics.durableUpdates += writes;
        previous = n;
        if (cut) {
          const coldStart = now();
          await stop();
          metrics.crashes++;
          await startHost(coldStart);
          // The only prior receipt permitted is a byte-equivalent retry by
          // the same seat. No new durable update or tick is allowed here.
          await Promise.all(rooms.map(async ({ clients, last: { client, msg } }) => {
            assert.deepEqual(await client.call(msg), { seq: n, retry: true });
            if (client.role === "play") {
              const other = clients.find(c => c.role === "play" && c !== client);
              assert.deepEqual(await other.call(msg), { error: "conflict" });
              const key = msg.key === "x" ? "d" : "x";
              assert.deepEqual(await client.call({ ...msg, key }), { error: "conflict" });
            }
          }));
          assert.equal(await inspect(true), 0);
        }
        await Promise.all(rooms.flatMap(room => room.clients.map(client => verifyView(room, client))));
      } else if (n % 32 === 0) {
        await inspect();
      }
    }
    for (const room of rooms) {
      if (room.title === "tide-lines") assert.equal(room.wins, Math.floor(events / 20));
      else assert.ok(room.game.records().day >= (extended ? 3840 : 288));
    }
    assert.equal(times.inputCommitMs.length, metrics.playerCommands);
    assert.equal(metrics.durableUpdates, rooms.length * events);
    assert.ok(metrics.maxSnapshotBytes < 2048);
    assert.equal(times.reconnectMs.length, population * cuts.length);
    const before = await inspect();
    await delay(250);
    metrics.idleUpdates = (await inspect()) - before;
    assert.equal(metrics.idleUpdates, 0);
    await stop();
    budget();
    return { ...metrics, cuts, limits, elapsedMs: elapsed(start),
      ...Object.fromEntries(Object.entries(times).map(([name, values]) => [name, stats(values)])) };
  } catch (error) {
    console.error("Failed replay", { population, event: n,
      inputs: rooms.map(r => [r.id, r.last?.client.seat, r.last?.msg.key]) });
    throw error;
  } finally {
    clearTimeout(watchdog);
    if (host) await stop();
    await rm(directory, { recursive: true, force: true });
  }
}

console.log(JSON.stringify({ node: process.version, endurance, seed: 0, restoreSeed: 91 }));
let lastPass = 0;
for (const population of [2, 8, 32, 64, 128]) {
  try {
    console.log(JSON.stringify(await trial(population)));
    lastPass = population;
  } catch (error) {
    console.error({ lastPass, firstFailure: population });
    throw error;
  }
}
console.log(JSON.stringify({ lastPass, firstFailure: null }));
