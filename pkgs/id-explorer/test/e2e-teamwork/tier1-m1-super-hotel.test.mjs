// Tier 1 — Feature Coverage: Milestone M1 (Super Hotel & Stabilized Core, F1–F5).
// All tests in this file validate M1 features already landed on main (PR #31808)
// and MUST pass 100% immediately.

import test from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";

import { graphResponse, resolveGraphShard } from "../../src/graph.mjs";
import {
  warehouse,
  drawWarehouseItem,
  WAREHOUSE_W,
  WAREHOUSE_H,
  INTERSECTION_DROP_DY,
} from "../../super/tube.mjs";
import { SuperWorld } from "../../super/world.mjs";
import { ADMIN_ZONES, openAdminMenu } from "../../super/admin.mjs";
import { PublisherAccounts, SUPER_ADMIN_OWNER_EMAIL } from "../../src/identity.mjs";
import {
  portraitTraits,
  edition3,
  portraitFor,
  portraitSVG,
  portraitBackSVG,
} from "../../community/portraits.mjs";
import {
  makeD1Adapter,
  makeR2Mock,
  makeSuperWorldCtx,
  makeMockVisitor,
  makeFullCanvasCtx,
  patchGlobal,
  registerCleanup,
} from "./helpers/doubles.mjs";

const ACTOR_A = { id: "u-" + "a".repeat(64), name: "Alice" };
const ACTOR_B = { id: "u-" + "b".repeat(64), name: "Bob" };

function makeShardedGraphEnv() {
  const sqlite0 = new DatabaseSync(":memory:");
  const sqlite1 = new DatabaseSync(":memory:");
  const db0 = makeD1Adapter(sqlite0);
  const db1 = makeD1Adapter(sqlite1);
  const bucket = makeR2Mock();
  const env = {
    GRAPH: db0,
    GRAPH_SHARD_1: db1,
    GRAPH_BLOBS: bucket,
    GRAPH_SHARDS: JSON.stringify({
      shards: [
        { id: "GRAPH", binding: "GRAPH", epoch: 1, state: "active" },
        { id: "GRAPH_SHARD_1", binding: "GRAPH_SHARD_1", epoch: 2, state: "active" },
      ],
      rooms: {
        connections: "GRAPH",
        "custom-room": "GRAPH_SHARD_1",
      },
    }),
  };
  return { env, sqlite0, sqlite1, bucket };
}

function graphReq(qs, { method = "POST", headers = {}, body = null } = {}) {
  const h = new Headers({ origin: "https://id.test", ...headers });
  if (body !== null && !h.has("content-length")) {
    const len = typeof body === "string" ? Buffer.byteLength(body) : body.byteLength;
    h.set("content-length", String(len));
  }
  return new Request(`https://id.test/try/graph/api${qs}`, { method, headers: h, body });
}

function makeTubeHarness() {
  const player = { x: 0, y: 0 };
  const catalog = Array.from({ length: 240 }, (_, i) => ({ title: `Game ${i}`, id: `g${i}` }));
  const messages = [];
  const events = [];
  let online = true;
  let savedData;
  let onClose;
  const ctx = new Proxy({}, { get: () => () => {} });
  const [X, Y, star, copy, go] = Array.from({ length: 5 }, () => ({}));
  const form = { elements: [X, Y, star, copy, go] };
  const slots = {
    div: {},
    canvas: { getContext: () => ctx },
    form,
    aside: { children: [{}, {}] },
    "[type=search]": { value: "" },
    nav: {
      rows: [],
      append(button) { this.rows.push(button); },
      replaceChildren() { this.rows = []; },
    },
  };
  const api = {
    player,
    catalog,
    people: () => [],
    online: () => online,
    local: (_k, f) => savedData ?? f,
    save: (_k, v) => { savedData = v; },
    panel: () => ({ querySelector: s => slots[s.slice(9)] }),
    onClose: fn => { onClose = fn; },
    close: () => onClose?.(),
    say: m => messages.push(m),
    sound: () => {},
    transit: v => events.push(v),
    launch: g => messages.push(g.id),
  };
  const floor = warehouse(api);
  const station = kind => floor.objects(player.x, player.y).find(v => v.kind === kind);
  const press = kind => floor.act(station(kind));
  const submit = (x, y) => { X.value = x; Y.value = y; form.onsubmit({ preventDefault() {} }); };
  const advance = (n, dir = {}) => { for (let i = 0; i < n; i++) floor.step(1 / 60, dir); };
  return { floor, player, events, messages, press, submit, advance, api, disconnect: () => { online = false; } };
}

function makeAdminNode(tag, text = "") {
  return {
    tagName: tag.toUpperCase(),
    textContent: text,
    className: "",
    value: "",
    type: "",
    selected: false,
    placeholder: "",
    maxLength: 0,
    children: [],
    attrs: {},
    onclick: null,
    append(...items) { this.children.push(...items); },
    replaceChildren(...items) { this.children = [...items]; },
    setAttribute(k, v) { this.attrs[k] = v; },
  };
}

function findButtons(node, out = []) {
  if (!node || typeof node !== "object") return out;
  if (node.tagName === "BUTTON") out.push(node);
  for (const ch of node.children ?? []) findButtons(ch, out);
  return out;
}

// --- F1: src/graph.mjs sharded upload lifecycle ---

test("T1-F1-1: graph.mjs sharded upload init -> part -> status -> complete + blob download on custom shard GRAPH_SHARD_1", async () => {
  const { env } = makeShardedGraphEnv();
  const shard = resolveGraphShard(env, "custom-room", { write: true });
  assert.equal(shard.binding, "GRAPH_SHARD_1");

  const payload = new Uint8Array(1500);
  for (let i = 0; i < payload.length; i++) payload[i] = (i * 31) & 0xff;
  const part0 = payload.subarray(0, 1024);
  const part1 = payload.subarray(1024);

  const initBody = JSON.stringify({ room: "custom-room", totalSize: payload.byteLength, chunkBytes: 1024, label: "e2e.bin" });
  const initRes = await graphResponse(
    graphReq("?upload=init&room=custom-room", { headers: { "content-type": "application/json" }, body: initBody }),
    env, ACTOR_A, () => true,
  );
  assert.equal(initRes.status, 200);
  const { uploadId, room } = await initRes.json();
  assert.equal(room, "custom-room");
  assert.ok(uploadId && uploadId.length >= 8);

  const p0Res = await graphResponse(
    graphReq(`?upload=part&id=${uploadId}&part=0&room=custom-room`, { body: part0 }),
    env, ACTOR_A, () => true,
  );
  assert.equal(p0Res.status, 200);

  const statusRes = await graphResponse(
    graphReq(`?upload=status&id=${uploadId}&room=custom-room`, { method: "GET" }),
    env, ACTOR_A, () => true,
  );
  assert.equal(statusRes.status, 200);
  const statusJson = await statusRes.json();
  assert.equal(statusJson.uploadedBytes, 1024);

  const p1Res = await graphResponse(
    graphReq(`?upload=part&id=${uploadId}&part=1&room=custom-room`, { body: part1 }),
    env, ACTOR_A, () => true,
  );
  assert.equal(p1Res.status, 200);

  const compRes = await graphResponse(
    graphReq(`?upload=complete&id=${uploadId}&room=custom-room`),
    env, ACTOR_A, () => true,
  );
  assert.equal(compRes.status, 200);
  const compJson = await compRes.json();
  assert.ok(compJson.id || compJson.resultId, "complete must return created blob id");
  const blobId = compJson.id ?? compJson.resultId;

  const dlRes = await graphResponse(
    graphReq(`?blob=${encodeURIComponent(blobId)}`, { method: "GET" }),
    env, ACTOR_A, () => true,
  );
  assert.equal(dlRes.status, 200);
  const downloaded = new Uint8Array(await dlRes.arrayBuffer());
  assert.deepEqual(downloaded, payload, "downloaded blob bytes must match uploaded chunks on custom shard");
});

test("T1-F1-2: graph.mjs sharded upload init -> part -> abort cleans up session on custom shard", async () => {
  const { env, bucket } = makeShardedGraphEnv();
  const initBody = JSON.stringify({ room: "custom-room", totalSize: 2048, chunkBytes: 1024, label: "abort.bin" });
  const initRes = await graphResponse(
    graphReq("?upload=init&room=custom-room", { headers: { "content-type": "application/json" }, body: initBody }),
    env, ACTOR_A, () => true,
  );
  assert.equal(initRes.status, 200);
  const { uploadId } = await initRes.json();

  const partBytes = new Uint8Array(1024).fill(0x5a);
  const partRes = await graphResponse(
    graphReq(`?upload=part&id=${uploadId}&part=0&room=custom-room`, { body: partBytes }),
    env, ACTOR_A, () => true,
  );
  assert.equal(partRes.status, 200);
  assert.ok(bucket.store.size >= 1, "chunk should exist in R2 before abort");

  const abortRes = await graphResponse(
    graphReq(`?upload=abort&id=${uploadId}&room=custom-room`),
    env, ACTOR_A, () => true,
  );
  assert.equal(abortRes.status, 200);
  const abortJson = await abortRes.json();
  assert.equal(abortJson.status, "aborted");

  // Attempting to complete an aborted/cleaned session must fail with 404 or 409
  const afterRes = await graphResponse(
    graphReq(`?upload=complete&id=${uploadId}&room=custom-room`),
    env, ACTOR_A, () => true,
  );
  assert.ok([404, 409].includes(afterRes.status), `aborted upload complete must fail with 404/409, got ${afterRes.status}`);
});

// --- F2: super/tube.mjs warehouse().abort ---

test("T1-F2: super/tube.mjs warehouse().abort cleanly stops single-leg and multi-leg rides without resetting teleported coords or emitting cancel", t => {
  patchGlobal(t, "document", { createElement: () => ({}) });
  const h = makeTubeHarness();
  registerCleanup(t, () => h.api.close());

  assert.equal(typeof h.floor.abort, "function", "warehouse() must export abort()");

  // Single-leg ride: (0,0) -> (1,0)
  h.press("tube"); h.press("tube"); h.press("tube");
  h.submit(1, 0);
  assert.equal(h.floor.riding(), true);
  h.advance(60);
  assert.deepEqual(h.events.map(e => e.phase), ["start"]);

  // Admin teleport moves player mid-ride and invokes abort()
  h.player.x = -764; h.player.y = 1200;
  h.floor.abort();
  assert.equal(h.floor.riding(), false);
  assert.deepEqual(h.player, { x: -764, y: 1200 });
  h.advance(180);
  assert.equal(h.floor.riding(), false);
  assert.deepEqual(h.player, { x: -764, y: 1200 }, "subsequent step() must not overwrite teleported coordinates");
  assert.deepEqual(h.events.map(e => e.phase), ["start"], "abort() must not emit cancel or finish transit");

  // Multi-leg iris-to-iris stopover ride aborted mid-leg 1 must never execute queued leg 2
  h.player.x = WAREHOUSE_W; h.player.y = 0;
  h.press("iris");
  h.submit("6.2", "5.17");
  assert.equal(h.floor.riding(), true);
  h.advance(30);
  const countBeforeAbort = h.events.length;
  h.player.x = -550; h.player.y = 2950;
  h.floor.abort();
  assert.equal(h.floor.riding(), false);
  h.advance(420);
  assert.equal(h.floor.riding(), false);
  assert.deepEqual(h.player, { x: -550, y: 2950 });
  assert.equal(h.events.length, countBeforeAbort);
});

// --- F3: super/tube.mjs drop shaft headerTop 0px alignment ---

test("T1-F3: super/tube.mjs drop shaft headerTop achieves 0px world-space alignment with drawOverhead across tiles and standalone drawWarehouseItem", () => {
  const h = makeTubeHarness();

  for (const [tx, ty] of [[0, 0], [1, 0], [2, 1], [4, 4]]) {
    const X = tx * WAREHOUSE_W;
    const Y = -ty * WAREHOUSE_H;
    const drop = h.floor.objects(X, Y).find(o => o.kind === "drop" && o.station?.x === tx && o.station?.y === ty);
    assert.ok(drop, `expected drop fixture at tile (${tx},${ty})`);

    const dropRec = makeFullCanvasCtx();
    h.floor.paint(dropRec.c, drop, { time: 0 });
    const centerArc = dropRec.arcs.find(a => a.r === 62);
    const riser = dropRec.fillRects.find(r => r.w === 62);
    assert.ok(centerArc && riser, "drop shaft must render r=62 elbow arc and w=62 riser");

    const overheadRec = makeFullCanvasCtx();
    h.floor.drawOverhead(overheadRec.c, X, Y - 310, WAREHOUSE_W, 600);
    const headerSeg = overheadRec.segments.find(s => s.y1 === Y - 310 && s.y2 === Y - 310);
    assert.ok(headerSeg, `drawOverhead must stroke ceiling header at y=${Y - 310}`);

    assert.equal(centerArc.wy - centerArc.r, headerSeg.y1, "elbow arc top must meet overhead header with 0px offset");
    assert.equal(riser.wy, Y - 248, "riser top must start at Y - 248");
    assert.equal(riser.wy + riser.h, drop.y, "riser bottom must meet drop.y");
  }

  // Standalone drawWarehouseItem without o.station
  const standaloneRec = makeFullCanvasCtx();
  const Y = -2 * WAREHOUSE_H;
  const standaloneDrop = { kind: "drop", x: 176, y: Y + INTERSECTION_DROP_DY };
  drawWarehouseItem(standaloneRec.c, standaloneDrop, { time: 0 });
  const centerArc = standaloneRec.arcs.find(a => a.r === 62);
  assert.ok(centerArc, "standalone drawWarehouseItem must draw elbow arc");
  assert.equal(centerArc.wy - centerArc.r, Y - 310, "standalone drop without station must still align at Y - 310");
});

// --- F4: super/world.mjs atomic rotate-arcade + record transactionSync ---

test("T1-F4-1: SuperWorld rotate-arcade commits lineup and audit event atomically and persists across DO restart", async () => {
  const { ctx, db } = makeSuperWorldCtx();
  const world = new SuperWorld(ctx, {});
  const adminWs = makeMockVisitor(ACTOR_A.id, { rootAdmin: true });
  const guestWs = makeMockVisitor(ACTOR_B.id);
  ctx.acceptWebSocket(adminWs);
  ctx.acceptWebSocket(guestWs);

  await world.webSocketMessage(adminWs, JSON.stringify({ type: "hi", key: "a".repeat(36), name: "Admin" }));
  await world.webSocketMessage(guestWs, JSON.stringify({ type: "hi", key: "b".repeat(36), name: "Guest" }));
  guestWs.packets.length = 0;

  // Seed a recent arcade play event so rotateArcade produces a real lineup
  world.record(ACTOR_A.id, "pose", { player: { game: "bricks" } });

  await world.webSocketMessage(adminWs, JSON.stringify({ type: "admin", request: 1, op: "rotate-arcade" }));
  const reply = adminWs.packets.find(p => p.type === "admin" && p.request === 1);
  assert.ok(reply && reply.ok, `rotate-arcade should succeed, got ${JSON.stringify(reply)}`);
  const editPkt = guestWs.packets.find(p => p.type === "edit" && p.key?.includes("Lineup"));
  assert.ok(editPkt, "connected peers must receive lineup edit broadcast");

  const events = db.prepare("SELECT * FROM events WHERE kind = 'admin-edit'").all();
  assert.ok(events.length >= 1, "rotate-arcade must record admin-edit audit event in SQLite");

  // Reload fresh SuperWorld against same durable SQLite storage
  const restarted = new SuperWorld(ctx, {});
  assert.deepEqual(restarted.state[editPkt.key], world.state[editPkt.key], "rotated lineup must persist across DO restart");
});

test("T1-F4-2: SuperWorld rotate-arcade rolls back fixtures, state, and broadcasts when event recording fails inside transactionSync", async () => {
  const { ctx, db, setExecHook } = makeSuperWorldCtx();
  const world = new SuperWorld(ctx, {});
  const adminWs = makeMockVisitor(ACTOR_A.id, { rootAdmin: true });
  const guestWs = makeMockVisitor(ACTOR_B.id);
  ctx.acceptWebSocket(adminWs);
  ctx.acceptWebSocket(guestWs);

  await world.webSocketMessage(adminWs, JSON.stringify({ type: "hi", key: "a".repeat(36), name: "Admin" }));
  await world.webSocketMessage(guestWs, JSON.stringify({ type: "hi", key: "b".repeat(36), name: "Guest" }));
  world.record(ACTOR_A.id, "pose", { player: { game: "bricks" } });
  const fixturesBefore = db.prepare("SELECT key, rev, value FROM fixtures ORDER BY key").all();
  const stateBefore = structuredClone(world.state);
  guestWs.packets.length = 0;

  // Inject failure specifically when INSERT INTO events runs inside transactionSync
  setExecHook(q => {
    if (/INSERT\s+INTO\s+events/i.test(q)) throw new Error("Simulated SQLite disk full on events");
  });
  await assert.rejects(
    () => world.webSocketMessage(adminWs, JSON.stringify({ type: "admin", request: 2, op: "rotate-arcade" })),
    /Simulated SQLite disk full/,
  );
  setExecHook(null);

  const fixturesAfter = db.prepare("SELECT key, rev, value FROM fixtures ORDER BY key").all();
  assert.deepEqual(fixturesAfter, fixturesBefore, "fixtures table must roll back completely on events failure");
  assert.deepEqual(world.state, stateBefore, "in-memory world.state must not mutate when transactionSync fails");
  assert.equal(guestWs.packets.filter(p => p.type === "edit").length, 0, "no edit packet may broadcast on rolled-back rotate-arcade");
});

// --- F5: Admin menu serialization, root admin group, bidirectional link check, portraits ---

test("T1-F5-1: super/admin.mjs openAdminMenu enforces FIFO request serialization (maxInFlight === 1), non-admin denial, and valid ADMIN_ZONES", async t => {
  patchGlobal(t, "document", { createElement: tag => makeAdminNode(tag) });

  for (const z of ["Reception", "Atrium", "Arcade", "Bar", "Hall", "Den", "Backroom", "Warehouse"]) {
    assert.ok(Number.isFinite(ADMIN_ZONES[z]?.x) && Number.isFinite(ADMIN_ZONES[z]?.y), `ADMIN_ZONES.${z} must have finite coords`);
  }

  // Non-admin blocked
  const denied = makeAdminNode("div");
  openAdminMenu({
    panel: () => denied,
    admin: { isAdmin: () => false, isOwner: () => false, request: async () => ({ ok: true }) },
    read: (_k, f) => f,
  });
  assert.match(JSON.stringify(denied), /restricted/i);

  // Admin FIFO serialization
  let inFlight = 0;
  let maxInFlight = 0;
  const order = [];
  const resolvers = [];
  const panel = makeAdminNode("div");
  openAdminMenu({
    panel: () => panel,
    player: { id: ACTOR_A.id, x: 0, y: 0 },
    people: () => [],
    room: () => "Reception",
    read: (_k, f) => f,
    onClose: () => {},
    admin: {
      isAdmin: () => true,
      isOwner: () => true,
      request(cmd) {
        inFlight++;
        if (inFlight > maxInFlight) maxInFlight = inFlight;
        order.push(cmd.op);
        return new Promise(resolve => {
          resolvers.push(() => {
            inFlight--;
            resolve(cmd.op === "group-list" ? { ok: true, members: [] } : { ok: true });
          });
        });
      },
    },
  });

  const btns = findButtons(panel);
  const arcadeBtn = btns.find(b => b.textContent === "Arcade");
  const rotateBtn = btns.find(b => /Rotate Arcade/i.test(b.textContent));
  assert.ok(arcadeBtn && rotateBtn, "admin menu must render Arcade teleport and Rotate Arcade buttons");

  // Trigger multiple actions concurrently while initial group-list is queued
  arcadeBtn.onclick();
  rotateBtn.onclick();
  await new Promise(r => setImmediate(r));

  // Drain queued requests one by one
  let guard = 0;
  while (resolvers.length > 0 && guard++ < 20) {
    assert.equal(inFlight, 1, "at most 1 admin request may be in-flight at any moment");
    const next = resolvers.shift();
    next();
    await new Promise(r => setImmediate(r));
  }
  assert.equal(maxInFlight, 1, "maxInFlight across concurrent button clicks must be strictly 1");
  assert.ok(order.includes("teleport") && order.includes("rotate-arcade"));
});

test("T1-F5-2: PublisherAccounts.isSuperRootAdmin requires verified owner email or bidirectional same_person link, and SuperWorld protects root admin removal", async () => {
  assert.equal(SUPER_ADMIN_OWNER_EMAIL, "drewrypope@gmail.com");

  const sqlite = new DatabaseSync(":memory:");
  const storage = {
    sql: {
      exec(q, ...args) {
        const rows = sqlite.prepare(q).all(...args);
        rows.toArray = () => rows;
        return rows;
      },
    },
    transactionSync(fn) {
      sqlite.exec("BEGIN");
      try { const r = fn(); sqlite.exec("COMMIT"); return r; }
      catch (e) { sqlite.exec("ROLLBACK"); throw e; }
    },
  };
  const accounts = new PublisherAccounts(storage, null, null);
  const rootId = ACTOR_A.id;
  const linkedId = ACTOR_B.id;
  const oneWayId = "u-" + "c".repeat(64);
  const now = Date.now();

  sqlite.prepare("INSERT INTO google_emails(publisher,email,verified,updated_at) VALUES (?,?,?,?)")
    .run(rootId, SUPER_ADMIN_OWNER_EMAIL, 1, now);

  // Bidirectional same_person link between rootId and linkedId
  sqlite.prepare("INSERT INTO id_links(owner,peer) VALUES (?,?),(?,?)").run(rootId, linkedId, linkedId, rootId);
  sqlite.prepare("INSERT OR REPLACE INTO id_link_meta(owner,peer,relation,note,created_at,updated_at) VALUES (?,?,?,?,?,?)")
    .run(rootId, linkedId, "same_person", "", now, now);
  sqlite.prepare("INSERT OR REPLACE INTO id_link_meta(owner,peer,relation,note,created_at,updated_at) VALUES (?,?,?,?,?,?)")
    .run(linkedId, rootId, "same_person", "", now, now);

  // Asymmetric link: oneWayId claims same_person with rootId, but rootId marks oneWayId as 'related'
  sqlite.prepare("INSERT INTO id_links(owner,peer) VALUES (?,?),(?,?)").run(rootId, oneWayId, oneWayId, rootId);
  sqlite.prepare("INSERT OR REPLACE INTO id_link_meta(owner,peer,relation,note,created_at,updated_at) VALUES (?,?,?,?,?,?)")
    .run(oneWayId, rootId, "same_person", "", now, now);
  sqlite.prepare("INSERT OR REPLACE INTO id_link_meta(owner,peer,relation,note,created_at,updated_at) VALUES (?,?,?,?,?,?)")
    .run(rootId, oneWayId, "related", "", now, now);

  assert.equal(accounts.isSuperRootAdmin(rootId), true, "verified owner email must be root admin");
  assert.equal(accounts.isSuperRootAdmin(linkedId), true, "bidirectional same_person peer must inherit root admin");
  assert.equal(accounts.isSuperRootAdmin(oneWayId), false, "asymmetric link must NOT grant root admin");

  // SuperWorld admins group root protection (hotel IDs use u-<32 hex>)
  const { ctx } = makeSuperWorldCtx();
  const world = new SuperWorld(ctx, {});
  const hotelRootId = "u-" + "a".repeat(32);
  const rootWs = makeMockVisitor(hotelRootId, { rootAdmin: true });
  ctx.acceptWebSocket(rootWs);
  await world.webSocketMessage(rootWs, JSON.stringify({ type: "hi", key: "a".repeat(36), name: "Root" }));
  await world.webSocketMessage(rootWs, JSON.stringify({ type: "admin", request: 10, op: "group-remove", actor: hotelRootId }));
  const removeReply = rootWs.packets.find(p => p.type === "admin" && p.request === 10);
  assert.ok(removeReply && !removeReply.ok, "removing root admin must be rejected");
  assert.match(String(removeReply?.error || ""), /root admin/i);
});

test("T1-F5-3: community/portraits.mjs exhaustive 36 species x 16 hats portraitBackSVG and portraitSVG Flower crest", () => {
  assert.equal(portraitTraits.base.length, 36, "expected 36 portrait species");
  assert.equal(portraitTraits.hat.length, 16, "expected 16 portrait hats");
  assert.ok(edition3.crest.includes("Flower"), "edition3 must include Flower crest");

  const allowedTagRe = /<\/?([a-zA-Z0-9:-]+)/g;
  const allowedTags = new Set(["svg", "g", "path", "ellipse"]);

  for (const base of portraitTraits.base) {
    for (const hat of portraitTraits.hat) {
      const traits = { ...portraitFor("e2e-portrait"), base, hat };
      const back = portraitBackSVG("e2e-portrait", traits);
      assert.ok(back.startsWith("<svg") && back.endsWith("</svg>"), `invalid back SVG for ${base}/${hat}`);
      assert.ok(!back.includes("undefined") && !back.includes("NaN"), `corrupt output in back SVG for ${base}/${hat}`);
      for (const m of back.matchAll(allowedTagRe)) {
        assert.ok(allowedTags.has(m[1]), `disallowed tag <${m[1]}> in back SVG`);
      }
    }
  }

  const flowerSvg = portraitSVG("e2e-flower", { ...portraitFor("e2e-flower"), frame: edition3.frame[1], crest: "Flower" });
  assert.ok(flowerSvg.includes('cx="-4"'), "Flower crest must render local cx=\"-4\" petal dot");
  assert.ok(!flowerSvg.includes("undefined") && !flowerSvg.includes("NaN"));
});
