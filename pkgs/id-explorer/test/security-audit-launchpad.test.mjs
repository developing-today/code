import assert from "node:assert/strict";
import test from "node:test";
import { DatabaseSync } from "node:sqlite";
import { contactResponse } from "../src/social.mjs";
import {
  privateStreamInternal,
  privateStreamNotifyInternal,
  privateStreamRevokeInternal,
  servePrivateStream,
  deliverPrivateNotice,
  revokePrivateStream,
} from "../src/private-stream.mjs";
import { PairRelayRoom } from "../src/pair-relay.mjs";
import { Catalog } from "../src/catalog.mjs";
import { searchGraph } from "../src/graph.mjs";
import { wakeBoard, submitWake, initializeWake } from "../src/wake-league.mjs";
import { peopleResponse } from "../src/people.mjs";

function makeStorage() {
  const db = new DatabaseSync(":memory:");
  const exec = (query, ...args) => {
    const bound = args.map((a) => (a instanceof ArrayBuffer ? new Uint8Array(a) : a));
    const stmt = db.prepare(query);
    if (/^\s*(SELECT|PRAGMA|WITH)/i.test(query) || /\bRETURNING\b/i.test(query)) {
      const rows = stmt.all(...bound);
      return { toArray: () => rows };
    }
    stmt.run(...bound);
    return { toArray: () => [] };
  };
  return {
    db,
    sql: { exec },
    transactionSync(fn) {
      db.exec("BEGIN");
      try {
        const out = fn();
        db.exec("COMMIT");
        return out;
      } catch (err) {
        db.exec("ROLLBACK");
        throw err;
      }
    },
  };
}

class FakeSocket {
  constructor({ failSend = false } = {}) {
    this.failSend = failSend;
    this.sent = [];
    this.closed = null;
    this.bufferedAmount = 0;
    this.listeners = new Map();
    this.attachment = null;
  }
  accept() {}
  addEventListener(type, fn) {
    if (!this.listeners.has(type)) this.listeners.set(type, new Set());
    this.listeners.get(type).add(fn);
  }
  removeEventListener(type, fn) {
    this.listeners.get(type)?.delete(fn);
  }
  send(data) {
    if (this.failSend) throw new Error("send failed");
    this.sent.push(data);
  }
  close(code = 1000, reason = "") {
    if (this.closed) return;
    this.closed = { code, reason };
  }
  serializeAttachment(value) {
    this.attachment = value;
  }
  deserializeAttachment() {
    return this.attachment;
  }
}

const alice = "u-" + "a".repeat(64);
const bob = "u-" + "b".repeat(64);
const reply = (body, status = 200) => Response.json(body, { status });
const problem = (error, status = 400) => Response.json({ error }, { status });

test("social.mjs: block never notifies blocked target, blocks harassment, and caps pair messages at 500", () => {
  const storage = makeStorage();
  const notices = [];
  const notify = (actors, event) => notices.push({ actors, event });
  const run = (viewer, data) => contactResponse(storage, viewer, () => true, data, reply, problem, notify);

  // Invite & accept & send 502 messages -> capped at 500
  assert.equal(run(alice, { op: "contacts", action: "invite", subject: bob }).status, 200);
  const pair = storage.sql.exec("SELECT ticket FROM social_pairs").toArray()[0];
  assert.equal(run(bob, { op: "contacts", action: "accept", subject: alice, ticket: pair.ticket }).status, 200);
  for (let i = 0; i < 502; i++) {
    assert.equal(
      run(alice, { op: "contacts", action: "send", subject: bob, ticket: pair.ticket, nonce: crypto.randomUUID(), text: "m" + i }).status,
      200,
    );
  }
  assert.equal(storage.sql.exec("SELECT count(*) AS n FROM social_messages").toArray()[0].n, 500);

  // Alice blocks Bob -> Alice gets block notice, Bob gets only neutral disconnect (never "block")
  notices.length = 0;
  assert.equal(run(alice, { op: "contacts", action: "block", subject: bob }).status, 200);
  assert.ok(notices.every((n) => !(n.actors.includes(bob) && n.event.action === "block")));
  assert.ok(notices.some((n) => n.actors.includes(bob) && n.event.action === "disconnect"));

  // Blocked Bob blocking Alice back emits ZERO notifications to Alice
  notices.length = 0;
  assert.equal(run(bob, { op: "contacts", action: "block", subject: alice }).status, 200);
  assert.ok(notices.every((n) => !n.actors.includes(alice)));
});

test("catalog.mjs: switched peer cannot manage tokens; rollback validates id and owner before history; per-namespace manifest cap", () => {
  const storage = makeStorage();
  const catalog = new Catalog(storage.sql, []);
  const switched = { id: alice, root: bob, switched: true, admin: false, guest: false };
  const direct = { id: alice, root: alice, switched: false, admin: false, guest: false };
  const other = { id: bob, root: bob, switched: false, admin: false, guest: false };

  const tokenHash = "1".repeat(64);
  const prefix = "idp_12345678";
  assert.throws(
    () => catalog.createToken(switched, { tokenHash, prefix, label: "peer-token", scopes: ["publish"] }),
    (err) => err.status === 403,
  );
  assert.throws(() => catalog.listTokens(switched), (err) => err.status === 403);
  assert.throws(() => catalog.revokeToken(switched, prefix), (err) => err.status === 403);

  // Valid token expires after 90 days
  const t0 = 1_700_000_000_000;
  catalog.createToken(direct, { tokenHash, prefix, label: "ci", scopes: ["read"] }, t0);
  assert.ok(catalog.verifyToken(tokenHash, t0 + 89 * 86400_000));
  assert.equal(catalog.verifyToken(tokenHash, t0 + 90 * 86400_000), null);

  // Rollback rejects non-string id with 400
  assert.throws(() => catalog.rollback(direct, { id: {}, seq: 1 }), (err) => err.status === 400);

  // Publish release as alice, verify bob gets 403 (not 404 seq oracle) on nonexistent seq
  const pub = catalog.publish(direct, {
    listing: { namespace: alice, name: "app-one", title: "App", version: "1.0.0", description: "Desc", summary: "Sum", shards: 1 },
    filename: "app.roc",
    sha256: "a".repeat(64),
    bytes: new Uint8Array([1, 2, 3]).buffer,
  });
  assert.throws(() => catalog.rollback(other, { id: pub.id, seq: 999 }), (err) => err.status === 403);

  // Per-namespace manifest byte cap (512 KiB) stops single user from exhausting 4 MiB global budget
  for (let i = 0; i < 8; i++) {
    catalog.publish(direct, {
      listing: {
        namespace: alice,
        name: "big-" + i,
        title: "Big",
        version: "1.0.0",
        description: "d".repeat(60_000),
        summary: "Sum",
        shards: 1,
      },
      filename: "app.roc",
      sha256: "b".repeat(64),
      bytes: new Uint8Array([1]).buffer,
    });
  }
  assert.throws(
    () =>
      catalog.publish(direct, {
        listing: {
          namespace: alice,
          name: "big-overflow",
          title: "Big",
          version: "1.0.0",
          description: "d".repeat(60_000),
          summary: "Sum",
          shards: 1,
        },
        filename: "app.roc",
        sha256: "b".repeat(64),
        bytes: new Uint8Array([1]).buffer,
      }),
    (err) => err.status === 409,
  );
});

test("private-stream.mjs: enforces shard check, closes expired sockets on notify, and revokes matching sessions", async () => {
  const prevPair = globalThis.WebSocketPair;
  const prevResponse = globalThis.Response;
  const accepted = [];
  globalThis.WebSocketPair = class {
    constructor() {
      const server = new FakeSocket();
      const client = new FakeSocket();
      this[0] = client;
      this[1] = server;
    }
  };
  globalThis.Response = class extends prevResponse {
    constructor(body, init) {
      if (init?.status === 101) {
        super(null, { status: 200 });
        Object.defineProperty(this, "status", { value: 101 });
        this.webSocket = init.webSocket;
      } else {
        super(body, init);
      }
    }
  };
  try {
    const store = {
      idFromName: (name) => ({ toString: () => "id:" + name }),
    };
    const state = {
      id: store.idFromName("private-stream:v1:" + alice),
      acceptWebSocket: (ws) => accepted.push(ws),
      getWebSockets: () => accepted.filter((ws) => !ws.closed),
    };
    const sessionA = "a".repeat(64);
    const sessionB = "b".repeat(64);

    // Wrong shard rejected
    const wrong = await servePrivateStream(
      { ...state, id: store.idFromName("private-stream:v1:" + bob) },
      new Request("https://private.internal" + privateStreamInternal, {
        headers: { Upgrade: "websocket", "X-Private-Actor": alice },
      }),
      store,
    );
    assert.equal(wrong.status, 403);

    // Valid upgrade stores sessionHash & expires
    const now = Date.now();
    const resA = await servePrivateStream(
      state,
      new Request("https://private.internal" + privateStreamInternal, {
        headers: {
          Upgrade: "websocket",
          "X-Private-Actor": alice,
          "X-Private-Session": sessionA,
          "X-Private-Expires": String(now + 60_000),
        },
      }),
      store,
    );
    assert.equal(resA.status, 101);
    const resB = await servePrivateStream(
      state,
      new Request("https://private.internal" + privateStreamInternal, {
        headers: {
          Upgrade: "websocket",
          "X-Private-Actor": alice,
          "X-Private-Session": sessionB,
          "X-Private-Expires": String(now + 60_000),
        },
      }),
      store,
    );
    assert.equal(resB.status, 101);

    // Revoking sessionA closes socket A only
    const rev = await revokePrivateStream(
      state,
      new Request("https://private.internal" + privateStreamRevokeInternal, {
        method: "POST",
        headers: { "Content-Type": "application/json", "X-Private-Actor": alice },
        body: JSON.stringify({ sessionHashes: [sessionA] }),
      }),
      store,
    );
    assert.equal(rev.status, 204);
    assert.equal(accepted[0].closed?.code, 1008);
    assert.equal(accepted[1].closed, null);

    // Force-expire socket B and deliver notify -> closed without receiving frame
    accepted[1].attachment.expires = now - 1000;
    const sentBefore = accepted[1].sent.length;
    const notif = await deliverPrivateNotice(
      state,
      new Request("https://private.internal" + privateStreamNotifyInternal, {
        method: "POST",
        headers: { "Content-Type": "application/json", "X-Private-Actor": alice },
        body: JSON.stringify({ type: "ping" }),
      }),
      store,
    );
    assert.equal(notif.status, 204);
    assert.equal(accepted[1].closed?.code, 1008);
    assert.equal(accepted[1].sent.length, sentBefore);
  } finally {
    globalThis.WebSocketPair = prevPair;
    globalThis.Response = prevResponse;
  }
});

test("pair-relay.mjs: add() returns false if send fails on join and onMessage throttles floods", () => {
  const room = new PairRelayRoom("a".repeat(32));
  const ws1 = new FakeSocket();
  const ws2 = new FakeSocket({ failSend: true });
  assert.equal(room.add(ws1), true);
  assert.equal(room.add(ws2), false);
  room.end(1000, "done");

  const room2 = new PairRelayRoom("b".repeat(32));
  const flooder = new FakeSocket();
  assert.equal(room2.add(flooder), true);
  for (let i = 0; i < 41; i++) room2.onMessage(flooder, JSON.stringify({ type: "ping" }));
  assert.equal(flooder.closed?.code, 4008);
});

test("wake-league.mjs: rejects excessive lap numbers and enforces 512-row per-player cap", () => {
  const check = (cond, msg, status = 400) => {
    if (!cond) throw Object.assign(new Error(msg), { status });
  };
  assert.throws(
    () => wakeBoard(new URLSearchParams("game=wake-rush&difficulty=0&stage=1&lap=1000&control=all&sort=best"), check),
  );
  const storage = makeStorage();
  const q = (sql, ...args) => storage.sql.exec(sql, ...args).toArray();
  q("CREATE TABLE league_players(id TEXT PRIMARY KEY, name TEXT, avatar TEXT)");
  q("INSERT INTO league_players VALUES(?,?,?)", alice, "Alice", "");
  initializeWake(q);
  for (let lap = 0; lap < 85; lap++) {
    submitWake(q, alice, { difficulty: 0, stage: 1, lap, control: "all" }, { score: 100, frames: 300, control: "touch" }, check);
  }
  assert.equal(q("SELECT count(*) AS n FROM wake_rankings WHERE id=?", alice)[0].n, 510);
  // One more board (6 rows) passes only if < 512; next distinct board after that fails with 422
  submitWake(q, alice, { difficulty: 0, stage: 1, lap: 85, control: "all" }, { score: 100, frames: 300, control: "touch" }, check);
  assert.throws(
    () => submitWake(q, alice, { difficulty: 0, stage: 1, lap: 86, control: "all" }, { score: 100, frames: 300, control: "touch" }, check),
    (err) => err.status === 422,
  );
});

test("people.mjs: caps private_names at 500 entries per owner", async () => {
  const storage = makeStorage();
  const accounts = { actor: async () => ({ id: alice, guest: false }) };
  // Seed 500 rows directly, verify 501st is rejected with 422
  storage.sql.exec("CREATE TABLE IF NOT EXISTS private_names(owner TEXT, subject TEXT, pet TEXT, PRIMARY KEY(owner,subject))");
  for (let i = 0; i < 500; i++) {
    storage.sql.exec("INSERT INTO private_names VALUES(?,?,?)", alice, "u-" + i.toString(16).padStart(64, "0"), "p");
  }
  const req = new Request("https://example.org/try/community/profiles", {
    method: "POST",
    headers: { origin: "https://example.org", "content-type": "application/json", "content-length": "120" },
    body: JSON.stringify({ op: "pet", owner: alice, subject: bob, pet: "overflow" }),
  });
  const res = await peopleResponse(req, storage, accounts, () => true, null, null);
  assert.equal(res.status, 422);
});

test("graph.mjs: punctuation-only query returns empty result without scanning objects", async () => {
  const db = new DatabaseSync(":memory:");
  let scannedObjects = false;
  const wrap = {
    prepare(sql) {
      if (/FROM\s+objects\b/i.test(sql) && /LIKE/i.test(sql)) scannedObjects = true;
      const make = (args) => ({
        async all() {
          return { results: db.prepare(sql).all(...args) };
        },
        async first() {
          return db.prepare(sql).get(...args) ?? null;
        },
        async run() {
          const info = db.prepare(sql).run(...args);
          return { success: true, meta: { changes: Number(info.changes ?? 0) } };
        },
      });
      return {
        ...make([]),
        bind: (...args) => make(args),
      };
    },
    async exec(sql) {
      db.exec(sql);
    },
    async batch(stmts) {
      const out = [];
      for (const s of stmts) out.push(await s.run());
      return out;
    },
  };
  const out = await searchGraph(wrap, "???***~~~");
  assert.deepEqual(out, { query: "???***~~~", items: [], next: null });
  assert.equal(scannedObjects, false);
});

test("Wave 20: bounded-body, chat-stream per-IP cap, pair-relay/live-room shard checks, reach Lookout slots, and identity caps", async () => {
  const { BoundedBodyError, readBoundedJson } = await import("../src/bounded-body.mjs");
  const { chatInternal, serveChat } = await import("../src/chat-stream.mjs");
  const { pairRelayInternal, servePairRelay } = await import("../src/pair-relay.mjs");
  const { path: livePath, serveLive } = await import("../src/live-room.mjs");
  const { path: reachPath, serveReach } = await import("../src/reach.mjs");
  const { PublisherAccounts } = await import("../src/identity.mjs");

  // Streaming overflow rejected & cancelled
  let cancelled = false;
  let pulled = 0;
  const streamReq = new Request("https://example.org/test", {
    method: "POST",
    body: new ReadableStream({
      pull(ctrl) {
        pulled++;
        ctrl.enqueue(new Uint8Array(60));
        if (pulled >= 5) ctrl.close();
      },
      cancel() {
        cancelled = true;
      },
    }),
    duplex: "half",
  });
  await assert.rejects(() => readBoundedJson(streamReq, 100), (e) => e instanceof BoundedBodyError && e.status === 413);
  assert.equal(cancelled, true);

  // Malformed Content-Length rejected
  await assert.rejects(
    () =>
      readBoundedJson(
        new Request("https://example.org/test", {
          method: "POST",
          headers: { "content-length": "12abc" },
          body: "{}",
        }),
        100,
      ),
    (e) => e instanceof BoundedBodyError && e.status === 413,
  );

  // chat-stream.mjs enforces maxReadersPerBucket (8) -> 429
  const bucket = "a".repeat(24);
  const store = { idFromName: (name) => ({ toString: () => "id:" + name }) };
  const chatState = {
    id: store.idFromName("public-chat:v1:general"),
    getWebSockets: () => Array.from({ length: 8 }, () => ({ deserializeAttachment: () => ({ b: bucket }) })),
  };
  const chatRes = serveChat(
    chatState,
    store,
    new Request("https://chat.internal" + chatInternal + "?room=general", {
      headers: { Upgrade: "websocket", "x-chat-bucket": bucket },
    }),
  );
  assert.equal(chatRes.status, 429);

  // pair-relay.mjs rejects wrong internal origin and wrong shard ID
  const room = "b".repeat(32);
  assert.equal(
    servePairRelay(
      {},
      new Request("https://evil.example" + pairRelayInternal + "?room=" + room, { headers: { Upgrade: "websocket" } }),
    ).status,
    400,
  );
  assert.equal(
    servePairRelay(
      {},
      new Request("https://pair.internal" + pairRelayInternal + "?room=" + room, { headers: { Upgrade: "websocket" } }),
      { id: store.idFromName("pair-relay:v1:" + "c".repeat(32)) },
      store,
    ).status,
    404,
  );

  // live-room.mjs rejects wrong internal origin and wrong shard ID when state/store provided
  assert.equal(
    serveLive(
      {},
      new Request("https://evil.example" + livePath + "?room=" + room, { headers: { Upgrade: "websocket" } }),
      undefined,
      { id: store.idFromName("live:driftline:v1:" + room) },
      store,
    ).status,
    404,
  );
  assert.equal(
    serveLive(
      {},
      new Request("https://live.internal" + livePath + "?room=" + room, { headers: { Upgrade: "websocket" } }),
      undefined,
      { id: store.idFromName("live:driftline:v1:" + "c".repeat(32)) },
      store,
    ).status,
    404,
  );

  // identity.mjs capSessions limits active web_sessions to 16 and auth_buckets caps at 8 per bucket
  const storage = makeStorage();
  const accounts = new PublisherAccounts(storage, "", "");
  const now = Date.now();
  for (let i = 0; i < 20; i++) {
    accounts.capSessions(alice, 16);
    accounts.sql("INSERT INTO web_sessions VALUES(?,?,?)", `h${i}`, alice, now + 1000 + i);
  }
  assert.equal(accounts.sql("SELECT count(*) AS n FROM web_sessions WHERE publisher=?", alice)[0].n, 16);
  for (let i = 0; i < 8; i++) {
    const res = await accounts.handle(
      new Request("https://example.org/try/store/auth", {
        method: "POST",
        headers: { origin: "https://example.org", "content-type": "application/json" },
        body: JSON.stringify({ op: "login" }),
      }),
      () => true,
      "ip-bucket-1",
    );
    assert.equal(res.status, 200);
  }
  const throttled = await accounts.handle(
    new Request("https://example.org/try/store/auth", {
      method: "POST",
      headers: { origin: "https://example.org", "content-type": "application/json" },
      body: JSON.stringify({ op: "login" }),
    }),
    () => true,
    "ip-bucket-1",
  );
  assert.equal(throttled.status, 429);

  // reach.mjs reserves 8 dedicated Lookout slots outside the 256 public cap
  const prevPair = globalThis.WebSocketPair;
  const prevResponse = globalThis.Response;
  globalThis.WebSocketPair = class {
    constructor() {
      this[0] = new FakeSocket();
      this[1] = new FakeSocket();
    }
  };
  globalThis.Response = class extends prevResponse {
    constructor(body, init) {
      if (init?.status === 101) {
        super(null, { status: 200 });
        Object.defineProperty(this, "status", { value: 101 });
        this.webSocket = init.webSocket;
      } else {
        super(body, init);
      }
    }
  };
  try {
    const members = new Map();
    for (let i = 0; i < 256; i++) members.set({}, { isLookout: false });
    const host = { water: { z: 0, members, add: (ws, isLookout) => members.set(ws, { isLookout }) }, env: {} };
    assert.equal(
      serveReach(host, {}, new Request("https://reach.internal" + reachPath + "?z=0", { headers: { Upgrade: "websocket" } })).status,
      503,
    );
    assert.equal(
      serveReach(
        host,
        {},
        new Request("https://reach.internal" + reachPath + "?z=0", {
          headers: { Upgrade: "websocket", "X-Reach-Lookout": "1" },
        }),
      ).status,
      101,
    );
  } finally {
    globalThis.WebSocketPair = prevPair;
    globalThis.Response = prevResponse;
  }
});
