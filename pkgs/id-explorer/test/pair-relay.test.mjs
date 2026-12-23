import assert from "node:assert/strict";
import test from "node:test";
import { setTimeout as pause } from "node:timers/promises";
import { PairRelayRoom, servePairRelay } from "../src/pair-relay.mjs";
import { peerLink, peerMode } from "../player/club/peers.mjs";

function fakeSocket() {
  const listeners = new Map();
  const sent = [];
  let closed = null;
  return {
    bufferedAmount: 0,
    readyState: 1,
    sent,
    get closed() { return closed; },
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, []);
      listeners.get(type).push(fn);
    },
    removeEventListener(type, fn) {
      const list = listeners.get(type);
      if (!list) return;
      const idx = list.indexOf(fn);
      if (idx >= 0) list.splice(idx, 1);
    },
    send(data) { sent.push(data); },
    close(code, reason) {
      if (closed) return;
      closed = { code, reason };
      this.readyState = 3;
    },
    emit(type, event) {
      for (const fn of [...(listeners.get(type) || [])]) fn(event);
    },
  };
}

test("PairRelayRoom assigns two seats, relays data frames, ignores ping, and rejects third peer", () => {
  let emptied = 0;
  const room = new PairRelayRoom("a".repeat(32), () => { emptied++; });
  const s1 = fakeSocket();
  const s2 = fakeSocket();
  const s3 = fakeSocket();

  assert.equal(room.add(s1), true);
  assert.deepEqual(JSON.parse(s1.sent[0]), { type: "seat", seat: 1 });

  assert.equal(room.add(s2), true);
  assert.deepEqual(JSON.parse(s2.sent[0]), { type: "seat", seat: 2 });
  assert.deepEqual(JSON.parse(s1.sent[1]), { type: "open" });
  assert.deepEqual(JSON.parse(s2.sent[1]), { type: "open" });

  assert.equal(room.add(s3), false);

  // Ping is swallowed without echo.
  s1.emit("message", { data: JSON.stringify({ type: "ping" }) });
  assert.equal(s2.sent.length, 2);

  // Valid data frame relays strictly to the peer.
  s1.emit("message", { data: JSON.stringify({ type: "data", line: '{"m":"0"}' }) });
  assert.equal(s1.sent.length, 2);
  assert.deepEqual(JSON.parse(s2.sent[2]), { type: "data", line: '{"m":"0"}' });

  // Peer disconnect notifies survivor with peer_left and calls onEmpty.
  s1.emit("close", {});
  assert.deepEqual(JSON.parse(s2.sent[3]), { type: "peer_left" });
  assert.equal(s2.closed?.code, 1000);
  assert.equal(emptied, 1);
});

test("PairRelayRoom drops malformed, oversized, and slow-receiver sockets", () => {
  const cases = [
    { name: "invalid json", data: "{not-json", code: 4000 },
    { name: "non-object", data: "[]", code: 4000 },
    { name: "oversized line", data: JSON.stringify({ type: "data", line: "x".repeat(16_385) }), code: 4000 },
    { name: "non-string line", data: JSON.stringify({ type: "data", line: 42 }), code: 4000 },
  ];
  for (const tc of cases) {
    let emptied = 0;
    const room = new PairRelayRoom("b".repeat(32), () => { emptied++; });
    const s1 = fakeSocket();
    const s2 = fakeSocket();
    room.add(s1);
    room.add(s2);
    s1.emit("message", { data: tc.data });
    assert.equal(s1.closed?.code, tc.code, tc.name);
    assert.equal(emptied, 1, tc.name);
  }

  // Slow receiver triggers 4009 backpressure drop.
  const room = new PairRelayRoom("c".repeat(32));
  const s1 = fakeSocket();
  const s2 = fakeSocket();
  room.add(s1);
  room.add(s2);
  s2.bufferedAmount = 70_000;
  s1.emit("message", { data: JSON.stringify({ type: "data", line: "{}" }) });
  assert.equal(s2.closed?.code, 4009);
  room.end(1000, "done");
});

test("servePairRelay rejects invalid room keys and wrong-room reuse", () => {
  const owner = { pairRelay: new PairRelayRoom("d".repeat(32)) };
  const bad = servePairRelay(owner, new Request("https://pair.internal/internal/pair-relay?room=bad", {
    headers: { Upgrade: "websocket" },
  }));
  assert.equal(bad.status, 400);
  const wrong = servePairRelay(owner, new Request("https://pair.internal/internal/pair-relay?room=" + "e".repeat(32), {
    headers: { Upgrade: "websocket" },
  }));
  assert.equal(wrong.status, 409);
  owner.pairRelay.end(1000, "done");
});

test("peerLink relay mode negotiates c1 invite, opens, relays, and handles peer_left", async () => {
  const prevWS = globalThis.WebSocket;
  const prevLoc = globalThis.location;
  let createdUrl = "";
  let stub;
  globalThis.location = { protocol: "https:", host: "launchpad.test" };
  globalThis.WebSocket = class StubWS {
    constructor(url) {
      createdUrl = url;
      this.readyState = 1;
      this.sent = [];
      stub = this;
    }
    send(data) { this.sent.push(data); }
    close() { this.readyState = 3; }
  };

  try {
    let inviteCode = "";
    let opened = false;
    const received = [];
    let closedReason = "";
    const link = peerLink({
      game: "connect-four",
      mode: "relay",
      onInvite: (code) => { inviteCode = code; },
      onOpen: () => { opened = true; },
      onMessage: (msg) => { received.push(msg); },
      onClose: (reason) => { closedReason = reason; },
    });

    await pause(10);
    assert.ok(stub, "WebSocket opened");
    assert.match(createdUrl, /^wss:\/\/launchpad\.test\/try\/pair\/ws\?room=[a-f0-9]{32}$/);

    stub.onmessage({ data: JSON.stringify({ type: "seat", seat: 1 }) });
    assert.equal(peerMode(inviteCode), "relay");
    assert.match(inviteCode, /^c1\.connect-four\.[a-f0-9]{32}$/);

    stub.onmessage({ data: JSON.stringify({ type: "open" }) });
    assert.equal(opened, true);

    assert.equal(link.send({ t: "move", k: "3" }), true);
    assert.deepEqual(JSON.parse(stub.sent[0]), { type: "data", line: '{"t":"move","k":"3"}' });

    stub.onmessage({ data: JSON.stringify({ type: "data", line: '{"t":"move","k":"4"}' }) });
    assert.deepEqual(received, [{ t: "move", k: "4" }]);

    stub.onmessage({ data: JSON.stringify({ type: "peer_left" }) });
    await pause(10);
    assert.equal(closedReason, "The other player left.");
  } finally {
    globalThis.WebSocket = prevWS;
    globalThis.location = prevLoc;
  }
});
