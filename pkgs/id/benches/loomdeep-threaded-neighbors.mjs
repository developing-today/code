// Fleet-only: build the LR2 guest first, then run with Node 24.
// Four actual Node threads with separate SQLite stores; no public HTTP,
// Cloudflare scheduling, or production identity and no throughput claim.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { isMainThread, parentPort, Worker, workerData } from "node:worker_threads";
import { Realm, routeRealm, serveRealm } from "../../id-explorer/src/realms.mjs";

const now = 1_800_000_000_000;
const period = 300_000;
const owners = 256;
const actor = id => "u-" + id.toString(16).padStart(64, "0");

if (isMainThread) {
  const boundariesOnly = process.argv.length === 3 && process.argv[2] === "--boundaries-only";
  if (process.argv.length !== 2 && !boundariesOnly) throw new Error("usage: node benches/loomdeep-threaded-neighbors.mjs [--boundaries-only]");
  for (const days of [63, 64, 65]) await runBoundary(days);
  if (!boundariesOnly) for (const due of [129, 35 * 24 * 12]) await runProgressComparison(due);
} else {
  runWorker();
}

async function runBoundary(days) {
  const directory = mkdtempSync(join(tmpdir(), "lr2-threaded-"));
  const activePath = join(directory, "world-17.sqlite");
  let active = openWorker(17, activePath);
  const quiet = [18, 19, 20].map(world => openWorker(world));
  const rooms = [active, ...quiet];
  try {
    const baseline = await Promise.all(rooms.map((room, i) => room.call({ op: "seed", days: i === 0 ? days : 0 })));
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

    const first = await together({
      op: "play", seat: owners, drop: true,
      expectedDay: Math.min(days, 64), expectedBehind: Math.max(days - 64, 0),
    });
    assert.equal(first.status, 200);
    assert.equal(first.writes, owners + 1);
    assert.equal(first.frame, undefined); // Suppress the committed reply body.
    const committed = await active.call({ op: "snapshot" });
    await active.close();
    active = rooms[0] = openWorker(17, activePath);
    const reopened = await active.call({ op: "snapshot" });
    assert.equal(reopened.digest, committed.digest);
    assert.equal(reopened.writes, 0);
    const replay = await together({ op: "play", seat: owners - 1, tag: baseline[0].tag, progress: true });
    assert.equal(replay.status, 200);
    assert.equal(replay.frame.me, owners - 1);
    assert.equal(replay.frame.day, days);
    assert.equal(replay.frame.behind, 0);
    const recoveryWrites = days > 64 ? 1 : 0;
    assert.equal(replay.writes, recoveryWrites);

    const orders = 16;
    const parallel = [];
    for (let i = 1; i <= orders; i++) {
      const id = i === orders ? owners : i;
      const order = { command: "go " + (i + 50) + " 100", version: versions[id - 1] };
      const wrongSeat = await together({ op: "play", seat: id === owners ? owners - 1 : id + 1, order });
      assert.equal(wrongSeat.status, 409);
      const accepted = await together({ op: "play", seat: id, order });
      assert.equal(accepted.status, 200);
      assert.equal(accepted.frame.me, id);
      assert.equal(accepted.frame.version, order.version + accepted.frame.capacity);
      const stale = await together({ op: "play", seat: id, order });
      assert.equal(stale.status, 409);
      assert.equal(stale.writes, recoveryWrites + i);
      parallel.push({ seat: id, order: { command: "go " + (i + 60) + " 101", version: accepted.frame.version } });
    }
    // Queue both copies of every command before awaiting any reply. Replies
    // may interleave, but each hall must consume its version exactly once.
    const replies = await Promise.all(parallel.map(async request => {
      const activeOrder = { op: "play", ...request };
      return Promise.all([together(activeOrder), together(activeOrder)]);
    }));
    for (const [i, pair] of replies.entries()) {
      assert.deepEqual(pair.map(item => item.status).sort(), [200, 409]);
      const ok = pair.find(item => item.status === 200);
      assert.equal(ok.frame.me, parallel[i].seat);
      assert.equal(ok.frame.version, parallel[i].order.version + ok.frame.capacity);
    }
    const lastAccepted = replies.at(-1).find(item => item.status === 200).frame;
    const interrupted = {
      op: "play",
      seat: owners,
      order: { command: "go 120 102", version: lastAccepted.version },
    };
    const lost = await together({ ...interrupted, drop: true, expectedDay: days, expectedBehind: 0 });
    assert.equal(lost.status, 200);
    assert.equal(lost.frame, undefined);
    assert.equal(lost.writes, recoveryWrites + 2 * orders + 1);
    const savedOrder = await active.call({ op: "snapshot" });
    assert.equal(savedOrder.writes, lost.writes);
    await active.close();
    active = rooms[0] = openWorker(17, activePath);
    const restoredOrder = await active.call({ op: "snapshot" });
    assert.equal(restoredOrder.digest, savedOrder.digest);
    assert.equal(restoredOrder.writes, 0);

    const adjacent = await together({ op: "play", seat: owners - 1 });
    assert.equal(adjacent.status, 200);
    assert.equal(adjacent.frame.me, owners - 1);
    assert.equal(adjacent.frame.day, days);
    const retried = await together(interrupted);
    assert.equal(retried.status, 409);
    assert.equal(retried.writes, 0);
    const current = await together({ op: "play", seat: owners });
    assert.equal(current.status, 200);
    assert.equal(current.frame.me, owners);
    assert.equal(current.frame.version, lastAccepted.version + current.frame.capacity);
    assert.equal(current.frame.day, days);
    const quietRead = (tag) => quiet[0].call({ op: "play", seat: owners, tag, transport: "fetch" });
    const foreign = await quietRead(current.tag);
    assert.equal(foreign.status, 200);
    assert.equal(foreign.frame.world, 18);
    assert.equal(foreign.frame.me, owners);
    assert.equal(foreign.frame.day, 0);
    assert.equal(foreign.tag, quietBaseline[0].tag);
    assert.notEqual(foreign.tag, current.tag);
    const own = await quietRead(foreign.tag);
    assert.equal(own.status, 304);
    assert.equal(own.bytes, 0);
    assert.equal(foreign.writes, quietBaseline[0].writes);
    assert.equal(own.writes, quietBaseline[0].writes);
    console.log("THREADED_CROSS_WORLD_VALIDATOR_OK", JSON.stringify({
      days, foreignStatus: foreign.status, ownStatus: own.status, quietWorld: foreign.frame.world, extraWrites: 0,
    }));
    const snapshots = await Promise.all(rooms.map(room => room.call({ op: "snapshot" })));
    assert.equal(snapshots[0].digest, savedOrder.digest);
    assert.equal(snapshots[0].writes, 0);
    console.log("THREADED_LOST_ORDER_OK", JSON.stringify({
      days, committedSeat: owners, reconnectSeat: adjacent.frame.me, retryStatus: retried.status,
      writesAfterSecondRestart: snapshots[0].writes, checkpointUnchanged: true,
    }));
    for (let i = 0; i < quiet.length; i++) {
      assert.equal(snapshots[i + 1].writes, owners);
      assert.equal(snapshots[i + 1].digest, quietBaseline[i].digest);
    }
    const activeWrites = first.writes - baseline[0].writes + savedOrder.writes + snapshots[0].writes;
    assert.equal(activeWrites, 1 + recoveryWrites + 2 * orders + 1);
    assert.equal(idleReads, 150 + quiet.length * (2 * orders + 4));
    console.log("THREADED_REALM_ISOLATION_OK", JSON.stringify({
      threads: rooms.length, ownersPerWorld: owners, acceptedOrders: 2 * orders + 1,
      concurrentRequests: 2 * orders, duplicateOrdersRefused: orders,
      days, quietReads: idleReads, quietWritesAfterSetup: 0, activeWritesAfterSetup: activeWrites,
      activeWorkerReplaced: true, lastSeatAccepted: owners,
    }));
  } finally {
    try {
      await Promise.all(rooms.map(room => room.close()));
    } finally {
      rmSync(directory, { recursive: true, force: true });
    }
  }
}

async function runProgressComparison(days) {
  // Same world ID, clock and members, but independent stores. Revision
  // tokens may differ; compare visible game state and actual upsert counts.
  const daysPerPass = 64; // 16,384 hall-days at 256 halls.
  const passes = Math.ceil(days / daysPerPass);
  const legacy = openWorker(17);
  const compact = openWorker(17);
  try {
    const [legacyStart, compactStart] = await Promise.all([
      legacy.call({ op: "seed", days }),
      compact.call({ op: "seed", days }),
    ]);
    assert.deepEqual(legacyStart.versions, compactStart.versions);
    let compactTag = compactStart.tag;
    let legacyBytes = 0;
    let compactBytes = 0;
    let finalLegacy;
    let finalCompact;
    let finalCompactTag;
    let progressPasses = 0;
    let viewerFallbacks = 0;
    // Only the long case loses one reply and changes the resolved viewer.
    const dropAt = days === 129 ? -10 : 79;
    for (let index = 0; index < passes; index++) {
      const behind = Math.max(0, days - (index + 1) * daysPerPass);
      const viewer = index === dropAt + 1 ? owners - 1 : owners;
      const [full, reduced] = await Promise.all([
        legacy.call({ op: "play", seat: owners, transport: "fetch" }),
        compact.call({ op: "play", seat: viewer, tag: compactTag, progress: true, transport: "fetch" }),
      ]);
      assert.equal(full.status, 200);
      assert.equal(full.frame.day, days - behind);
      assert.equal(full.frame.behind, behind);
      assert.equal(full.writes, owners + index + 1);
      assert.equal(reduced.writes, full.writes);
      legacyBytes += full.bytes;
      compactBytes += reduced.bytes;
      if (behind && (index === dropAt + 1 || index === dropAt + 2)) {
        assert.equal(reduced.status, 200);
        assert.equal(reduced.frame.me, viewer);
        assert.equal(reduced.frame.day, full.frame.day);
        assert.equal(reduced.frame.behind, behind);
        assert.notEqual(reduced.tag, compactTag);
        assert.ok(reduced.tag.endsWith("-" + viewer + '"'));
        compactTag = reduced.tag;
        viewerFallbacks++;
      } else if (behind) {
        assert.equal(reduced.status, 202);
        assert.deepEqual(Object.keys(reduced.frame).sort(), ["behind", "nextTag"]);
        assert.equal(reduced.frame.behind, behind);
        assert.notEqual(reduced.frame.nextTag, compactTag);
        if (index !== dropAt) compactTag = reduced.frame.nextTag;
        progressPasses++;
      } else {
        assert.equal(reduced.status, 200);
        assert.deepEqual(reduced.frame, full.frame);
        finalLegacy = full.frame;
        finalCompact = reduced.frame;
        finalCompactTag = reduced.tag;
      }
    }
    assert.equal(viewerFallbacks, days === 129 ? 0 : 2);
    assert.equal(progressPasses + viewerFallbacks, passes - 1);
    assert.ok(compactBytes < legacyBytes, "progress must send fewer response bytes");
    const next = (room, frame) => room.call({
      op: "play", seat: owners, transport: "fetch", order: { command: "go 120 102", version: frame.version },
    });
    const [legacyOrder, compactOrder] = await Promise.all([next(legacy, finalLegacy), next(compact, finalCompact)]);
    assert.equal(legacyOrder.status, 200);
    assert.equal(compactOrder.status, 200);
    assert.deepEqual(legacyOrder.frame, compactOrder.frame);
    assert.equal(compactOrder.frame.me, owners);
    assert.equal(compactOrder.frame.version, finalCompact.version + finalCompact.capacity);
    assert.equal(legacyOrder.writes, owners + passes + 1);
    assert.equal(compactOrder.writes, legacyOrder.writes);
    // Once caught up, the old validator must not hide a committed order.
    // The fresh validator saves bytes for its own hall but cannot select
    // an adjacent hall by cache key. These reads must not rewrite a world.
    const prior = await compact.call({ op: "play", seat: owners, tag: finalCompactTag, transport: "fetch" });
    assert.equal(prior.status, 200);
    assert.deepEqual(prior.frame, compactOrder.frame);
    assert.notEqual(prior.tag, finalCompactTag);
    assert.equal(prior.tag, compactOrder.tag);
    const repeat = await compact.call({ op: "play", seat: owners, tag: prior.tag, transport: "fetch" });
    assert.equal(repeat.status, 304);
    assert.equal(repeat.bytes, 0);
    const adjacent = await compact.call({ op: "play", seat: owners - 1, tag: prior.tag, transport: "fetch" });
    assert.equal(adjacent.status, 200);
    assert.equal(adjacent.frame.me, owners - 1);
    assert.equal(adjacent.frame.day, prior.frame.day);
    assert.notEqual(adjacent.tag, prior.tag);
    for (const read of [prior, repeat, adjacent]) assert.equal(read.writes, compactOrder.writes);
    console.log("THREADED_CAUGHT_UP_REVALIDATION_OK", JSON.stringify({
      days, oldOwnStatus: prior.status, freshOwnStatus: repeat.status,
      otherHallStatus: adjacent.status, freshOwnBytes: repeat.bytes, extraWrites: 0,
    }));
    console.log("THREADED_PROGRESS_BYTES_OK", JSON.stringify({
      days, owners, transport: "fetch", legacyBytes, compactBytes, savedBytes: legacyBytes - compactBytes,
      progressPasses, viewerFallbacks, fullPassesWithoutProgress: passes, equalFinalView: true,
      acceptedSeat: compactOrder.frame.me, writesAfterSetup: compactOrder.writes - owners,
    }));
  } finally {
    await Promise.all([legacy.close(), compact.close()]);
  }
}

function runWorker() {
  const { world, database } = workerData;
  const mod = new WebAssembly.Module(readFileSync(new URL("../apps/loomdeep/realm/realm.wasm", import.meta.url)));
  const db = new DatabaseSync(database ?? ":memory:");
  let writes = 0;
  const sql = { exec(query, ...args) {
    const rows = db.prepare(query).all(...args);
    if (query.startsWith("INSERT")) writes++;
    return { toArray: () => rows };
  }};
  const host = new Realm(sql, mod, world);
  // Use the real Fetch boundary for the progress experiment without
  // starting a listener or using production bindings. The synthetic session
  // is already resolved, as it would be by the upstream Worker.
  Date.now = () => now;
  const adapterHost = { realm: host };
  const state = { id: "loomdeep-v1-" + world, storage: { sql } };
  const store = {
    idFromName: name => name,
    get(id) {
      assert.equal(id, state.id);
      return {
        fetch: (url, init) => serveRealm(adapterHost, state, store, new Request(url, init), mod),
      };
    },
  };
  async function playThroughFetch(request) {
    const origin = "https://fixture.invalid";
    const url = new URL("/realm?world=" + world, origin);
    if (request.progress) url.searchParams.set("progress", "1");
    const headers = new Headers();
    if (request.tag) headers.set("If-None-Match", request.tag);
    const body = request.order ? JSON.stringify(request.order) : undefined;
    if (body !== undefined) {
      headers.set("origin", origin);
      headers.set("content-type", "application/json");
      headers.set("content-length", String(Buffer.byteLength(body)));
    }
    const response = await routeRealm(new Request(url, {
      method: body === undefined ? "GET" : "POST", headers, body,
    }), store, { id: actor(request.seat), guest: false });
    assert.equal(response.headers.get("Cache-Control"), "private, no-store");
    return response;
  }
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
          const start = now - request.days * period;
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
        case "snapshot":
          result = snapshot();
          break;
        case "play": {
          const response = request.transport === "fetch"
            ? await playThroughFetch(request)
            : host.play(actor(request.seat), request.order ?? null, now, request.tag, request.progress);
          const body = await response.text();
          result = { status: response.status, writes, bytes: Buffer.byteLength(body), tag: response.headers.get("ETag") };
          if (request.drop) {
            const frame = JSON.parse(body);
            assert.equal(frame.day, request.expectedDay);
            assert.equal(frame.behind, request.expectedBehind);
          } else if (body) {
            result.frame = JSON.parse(body);
          }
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

function openWorker(world, database) {
  const worker = new Worker(new URL(import.meta.url), { workerData: { world, database } });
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
