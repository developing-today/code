// Run with node --test test/live-room.test.mjs. LIVE_WASM adds the release
// guest test to the routing, admission and protocol tests that need no build.
// Set LIVE_APP_ID to the expected slug for a generated room.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { LiveRoom, path, routeLive, serveLive } from "../src/live-room.mjs";

const key = "1234567890abcdef".repeat(2);
const other = "f".repeat(32);
const input = (n, mask = 0) => ({ v: 1, t: "input", mask, n, again: false });
const request = (query, origin = "https://id.test", upgrade = "websocket", method = "GET") =>
  new Request("https://id.test" + path + "?" + query, {
    method, headers: { Origin: origin, Upgrade: upgrade, Cookie: "private=1", Authorization: "private" },
  });
const clock = t => t.mock.timers.enable({ apis: ["Date", "setInterval"], now: 100_000 });

class Socket extends EventTarget {
  sent = [];
  bufferedAmount = 0;
  accepted = false;
  accept() { this.accepted = true; }
  send(text) { this.sent.push(JSON.parse(text)); }
  close(code) { this.code = code; }
  raw(data) { this.dispatchEvent(new MessageEvent("message", { data })); }
  receive(packet) { this.raw(JSON.stringify(packet)); }
}

// Only host events can advance this model. Its record exposes the exact
// command so that tests can verify seat order independently of the physics.
class Guest {
  tick = 0;
  update(pid, text) {
    assert.equal(pid, 0);
    const [verb, a, b, count] = text.split(" ");
    assert.equal(verb, "frame");
    this.masks = [+a, +b];
    this.tick += +count;
  }
  records() {
    return { tick: this.tick, phase: this.tick ? "running" : "ready", masks: this.masks };
  }
}

function fixture(t) {
  clock(t);
  const game = new Guest();
  const room = new LiveRoom(key, game);
  t.after(() => room.end(1000, "Finished"));
  function join() {
    const socket = new Socket();
    assert.ok(room.add(socket));
    return socket;
  }
  return { room, game, join };
}

test("only same-origin WebSocket upgrades with a single 128-bit key can reach the correct shard", () => {
  const store = {
    idFromName: value => value,
    get: id => ({ fetch: (url, init) => ({ id, url, init }) }),
  };
  // Oracle: invalid requests fail before routing, and two different keys
  // always select different object names. No identity headers leave ingress.
  for (const query of ["", "room=x", "room=" + key.toUpperCase(), "room=" + key.slice(1),
    "room=" + key + "0", "room=" + key + "&room=" + key, "room=" + key + "&seat=1"]) {
    assert.equal(routeLive(request(query), store).status, 400);
  }
  const query = "room=" + key;
  assert.equal(routeLive(request(query, "https://elsewhere.test"), store).status, 403);
  assert.equal(routeLive(request(query, undefined, "h2c"), store).status, 426);
  assert.equal(routeLive(request(query, undefined, undefined, "POST"), store).status, 405);
  assert.deepEqual(routeLive(request(query), store), {
    id: "live:driftline:v1:" + key, url: "https://live.internal" + path + "?" + query,
    init: { headers: { Upgrade: "websocket" } },
  });
  assert.notEqual(routeLive(request(query), store).id, routeLive(request("room=" + other), store).id);
  assert.equal(routeLive(request(query), store, "fast-lane").id, "live:fast-lane:v1:" + key);
  assert.equal(routeLive(request(query), store, "other:app").status, 400);
  assert.equal(serveLive({}, request(query), undefined).status, 503);
});

test("two seats share one ticking model and have no control over the clock or the other pilot", t => {
  const { room, game, join } = fixture(t);
  const a = join();
  assert.deepEqual(a.sent[0], { v: 1, t: "seat", seat: 1 });
  assert.equal(a.sent[1].t, "frame");
  t.mock.timers.tick(1000);
  assert.equal(game.tick, 0, "the course waits for the other pilot");
  const b = join();
  assert.deepEqual(b.sent[0], { v: 1, t: "seat", seat: 2 });
  assert.equal(room.add(new Socket()), false);
  assert.equal(serveLive({ liveRoom: room }, request("room=" + key)).status, 409);
  assert.equal(serveLive({ liveRoom: room }, request("room=" + other)).status, 409);
  a.receive(input(1, 2));
  b.receive(input(1, 1));
  a.receive(input(1, 8));
  assert.equal(game.tick, 0, "no ticks on message receipt");
  // Oracle: 80 ms of wall time advances two 40 ms ticks. Replaying input
  // sequence 1 cannot override the original seat's control mask.
  t.mock.timers.tick(40);
  t.mock.timers.tick(40);
  assert.equal(game.tick, 2);
  assert.deepEqual(game.masks, [2, 1]);
  assert.equal(a.sent.at(-1).state.tick, 2);
  assert.deepEqual(a.sent.at(-1), b.sent.at(-1));
  a.dispatchEvent(new Event("close"));
  assert.equal(room.members.size, 1);
  const next = join();
  assert.equal(next.sent[0].seat, 1);
  next.receive(input(1, 8));
  t.mock.timers.tick(40);
  assert.deepEqual(game.masks, [8, 1]);
  assert.equal(game.tick, 3, "seat replacement does not reset a run");
  next.dispatchEvent(new Event("error"));
  b.dispatchEvent(new Event("close"));
  assert.equal(room.timer, null);
  t.mock.timers.tick(2000);
  assert.equal(game.tick, 3, "no background work after the last socket closes");
});

test("invalid, high-rate, replaying and blocked clients lose only their own seat", t => {
  const { room, join } = fixture(t);
  const survivor = join();
  for (const text of ["{", new ArrayBuffer(8), " ".repeat(129), "null",
    JSON.stringify({ v: 1, t: "frame", state: { score: 10000 } }),
    JSON.stringify(input(1, 32)), JSON.stringify(input(65536))]) {
    const bad = join();
    bad.raw(text);
    assert.equal(bad.code, 4000);
  }
  const spam = join();
  for (let n = 1; n <= 17; n++) spam.receive(input(n));
  assert.equal(spam.code, 4007);
  const slow = join();
  slow.bufferedAmount = 70_000;
  t.mock.timers.tick(1000);
  assert.equal(slow.code, 4009);
  const replay = join();
  replay.receive(input(10));
  for (let seconds = 1; seconds <= 15; seconds++) {
    replay.receive(input(10));
    survivor.receive(input(seconds));
    t.mock.timers.tick(1000);
  }
  // Oracle: a repeated sequence cannot refresh a lease. An advancing
  // sequence in the very same room stays connected throughout.
  assert.equal(replay.code, 4001);
  assert.ok(room.members.has(survivor));
  room.pulse(room.opened + 30 * 60_000);
  assert.equal(survivor.code, 4002);
  assert.equal(room.timer, null);
});

function replaceGlobal(t, name, value) {
  const original = Object.getOwnPropertyDescriptor(globalThis, name);
  Object.defineProperty(globalThis, name, { configurable: true, value });
  t.after(() => {
    if (original) Object.defineProperty(globalThis, name, original);
    else delete globalThis[name];
  });
}

test("release Wasm moves two pilots, isolates simultaneous rooms and resets empty rooms",
  { skip: !process.env.LIVE_WASM }, t => {
    clock(t);
    // Node's built-in Response disallows status 101. Only the platform
    // handshake and sockets are faked. Runtime, guest and timers use the
    // production adapter, with the wall clock advanced by this test.
    replaceGlobal(t, "WebSocketPair", class {
      constructor() {
        this.server = new Socket();
        return [{ server: this.server }, this.server];
      }
    });
    replaceGlobal(t, "Response", class {
      constructor(_, init) { Object.assign(this, init); }
    });
    const wasm = new WebAssembly.Module(readFileSync(process.env.LIVE_WASM));
    const owner = {}, second = {};
    const join = (host, code) => {
      const response = serveLive(host, request("room=" + code), wasm);
      assert.equal(response.status, 101);
      assert.ok(response.webSocket.server.accepted);
      return response.webSocket.server;
    };
    const a = join(owner, key), b = join(owner, key), solo = join(second, other);
    assert.equal(a.sent.at(-1).state.app_id, process.env.LIVE_APP_ID ?? "driftline");
    const starting = a.sent.at(-1).state.pilots;
    a.receive(input(1, 2));
    b.receive(input(1, 1));
    for (let i = 0; i < 4; i++) t.mock.timers.tick(40);
    // Oracle: both clients observe exactly the same state after four ticks,
    // opposite inputs move in opposite directions and another room waits.
    assert.deepEqual(a.sent.at(-1), b.sent.at(-1));
    const { tick, pilots } = a.sent.at(-1).state;
    assert.equal(tick, 4);
    assert.ok(pilots[0].x > starting[0].x && pilots[1].x < starting[1].x);
    assert.equal(solo.sent.at(-1).state.tick, 0);
    a.dispatchEvent(new Event("close"));
    b.dispatchEvent(new Event("close"));
    assert.equal(owner.liveRoom, null);
    const fresh = join(owner, key);
    assert.equal(fresh.sent.at(-1).state.tick, 0);
    fresh.dispatchEvent(new Event("close"));
    solo.dispatchEvent(new Event("close"));
  });
