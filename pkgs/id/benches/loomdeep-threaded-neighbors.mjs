// Fleet-only: build the LR2 guest first, then run with Node 24.
// Four actual Node threads with separate SQLite stores; no public HTTP,
// Cloudflare scheduling, or production identity and no throughput claim.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { isMainThread, parentPort, Worker, workerData } from "node:worker_threads";
import { Realm } from "../../id-explorer/src/realms.mjs";

const now = 1_800_000_000_000;
const period = 300_000;
const owners = 256;
const actor = id => "u-" + id.toString(16).padStart(64, "0");

if (isMainThread) {
  if (process.argv.length !== 2) throw new Error("usage: node benches/loomdeep-threaded-neighbors.mjs");
  const rooms = [17, 18, 19, 20].map(openWorker);
  const [active, ...quiet] = rooms;
  try {
    const baseline = await Promise.all(rooms.map(room => room.call({ op: "seed" })));
    const quietBaseline = baseline.slice(1);
    assert.equal(new Set(baseline.map(item => item.tag)).size, rooms.length);
    const versions = baseline[0].versions;
    let idleReads = 0;
    const together = async (activeRequest, idleTag = quietBaseline.map(item => item.tag)) => {
      const [result, ...idle] = await Promise.all([
        active.call(activeRequest),
        ...quiet.map((room, i) => room.call({ op: "play", seat: owners, tag: idleTag[i] })),
      ]);
      for (const answer of idle) {
        assert.equal(answer.status, 304);
        assert.equal(answer.bytes, 0);
      }
      idleReads += idle.length;
      return result;
    };

    const first = await together({ op: "play", seat: owners, drop: true });
    assert.equal(first.status, 200);
    assert.equal(first.writes, owners + 1);
    assert.equal(first.frame, undefined); // Suppress the committed reply body.
    await Promise.all(rooms.map(room => room.call({ op: "restart" })));
    const replay = await together({ op: "play", seat: owners - 1, tag: baseline[0].tag, progress: true });
    assert.equal(replay.status, 200);
    assert.equal(replay.frame.me, owners - 1);
    assert.equal(replay.frame.day, 65);
    assert.equal(replay.frame.behind, 0);
    assert.equal(replay.writes, owners + 2);

    const orders = 16;
    for (let id = 1; id <= orders; id++) {
      const order = { command: "go " + (id + 50) + " 100", version: versions[id - 1] };
      const wrongSeat = await together({ op: "play", seat: id + 1, order });
      assert.equal(wrongSeat.status, 409);
      const accepted = await together({ op: "play", seat: id, order });
      assert.equal(accepted.status, 200);
      assert.equal(accepted.frame.me, id);
      assert.equal(accepted.frame.version, order.version + accepted.frame.capacity);
      const stale = await together({ op: "play", seat: id, order });
      assert.equal(stale.status, 409);
      assert.equal(stale.writes, owners + 2 + id);
    }
    const snapshots = await Promise.all(rooms.map(room => room.call({ op: "snapshot" })));
    for (let i = 0; i < quiet.length; i++) {
      assert.equal(snapshots[i + 1].writes, owners);
      assert.equal(snapshots[i + 1].digest, quietBaseline[i].digest);
    }
    assert.equal(snapshots[0].writes, owners + 2 + orders);
    assert.equal(idleReads, 150);
    console.log("THREADED_REALM_ISOLATION_OK", JSON.stringify({
      threads: rooms.length, ownersPerWorld: owners, acceptedOrders: orders,
      quietReads: idleReads, quietWritesAfterSetup: 0, activeWritesAfterSetup: 2 + orders,
    }));
  } finally {
    await Promise.all(rooms.map(room => room.close()));
  }
} else {
  const { world } = workerData;
  const mod = new WebAssembly.Module(readFileSync(new URL("../apps/loomdeep/realm/realm.wasm", import.meta.url)));
  const db = new DatabaseSync(":memory:");
  let writes = 0;
  const sql = { exec(query, ...args) {
    const rows = db.prepare(query).all(...args);
    if (query.startsWith("INSERT")) writes++;
    return { toArray: () => rows };
  }};
  let host = new Realm(sql, mod, world);
  function snapshot() {
    const row = db.prepare("SELECT data FROM realm").get();
    return { writes, digest: createHash("sha256").update(row.data).digest("hex") };
  }

  parentPort.on("message", async ({ requestId, request }) => {
    try {
      let result;
      switch (request.op) {
        case "seed": {
          const versions = [];
          const start = world === 17 ? now - 65 * period : now;
          let tag;
          for (let id = 1; id <= owners; id++) {
            const response = host.play(actor(id), { command: "join", version: 0 }, start);
            assert.equal(response.status, 200);
            const frame = await response.json();
            assert.equal(frame.me, id);
            assert.equal(frame.world, world);
            assert.equal(frame.day, 0);
            assert.equal(frame.period, period);
            versions.push(frame.version);
            tag = response.headers.get("etag");
          }
          assert.ok(tag);
          assert.equal(writes, owners);
          result = { ...snapshot(), versions, tag };
          break;
        }
        case "restart":
          host = new Realm(sql, mod, world);
          result = { writes };
          break;
        case "snapshot":
          result = snapshot();
          break;
        case "play": {
          const response = host.play(actor(request.seat), request.order ?? null, now, request.tag, request.progress);
          const body = await response.text();
          result = { status: response.status, writes, bytes: Buffer.byteLength(body) };
          if (body && !request.drop) result.frame = JSON.parse(body);
          break;
        }
        default:
          throw new Error("unexpected test operation");
      }
      parentPort.postMessage({ requestId, result });
    } catch (error) {
      parentPort.postMessage({ requestId, error: String(error) });
    }
  });
}

function openWorker(world) {
  const worker = new Worker(new URL(import.meta.url), { workerData: { world } });
  const pending = new Map();
  let next = 0;
  let unavailable;
  const fail = error => {
    unavailable = error;
    for (const { reject } of pending.values()) reject(error);
    pending.clear();
  };
  worker.on("error", fail);
  worker.on("exit", status => fail(new Error("realm thread exited: " + status)));
  worker.on("message", ({ requestId, result, error }) => {
    const slot = pending.get(requestId);
    if (!slot) return;
    pending.delete(requestId);
    if (error) slot.reject(new Error(error));
    else slot.resolve(result);
  });
  return {
    call(request) {
      return new Promise((resolve, reject) => {
        if (unavailable) { reject(unavailable); return; }
        const requestId = ++next;
        pending.set(requestId, { resolve, reject });
        worker.postMessage({ requestId, request });
      });
    },
    close() { return worker.terminate(); },
  };
}
