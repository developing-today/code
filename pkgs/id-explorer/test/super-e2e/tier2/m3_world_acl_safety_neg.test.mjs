import {
  acquireTarget,
  httpFetch,
  openWebSocket,
  signInLaunchpad,
} from "../harness/clients.mjs";
import { defineSuperCase, onSuiteCleanup } from "../harness/oracles.mjs";

const SPAWN = { x: -550, y: 2950 };
const SPEED = 400; // px/s

let sharedTarget = null;
const cachedActors = new Map();

async function getTarget() {
  if (!sharedTarget) {
    sharedTarget = await acquireTarget();
  }
  return sharedTarget;
}

onSuiteCleanup(async () => {
  if (sharedTarget) {
    await sharedTarget.dispose();
    sharedTarget = null;
  }
  cachedActors.clear();
});

async function getActor(target, label) {
  const key = `${target.origin}:${label}`;
  if (!cachedActors.has(key)) {
    cachedActors.set(key, await signInLaunchpad(target));
  }
  return cachedActors.get(key);
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function joinOfficial(target, opts = {}) {
  const key = opts.key ?? crypto.randomUUID();
  const ws = await openWebSocket(target, "/api/super/world", {
    cookie: opts.actor?.cookie,
    origin: opts.origin ?? target.origin,
  });
  ws.sendJson({
    type: "hi",
    key,
    name: opts.name ?? "Tester",
    ...(opts.expected !== undefined ? { expected: opts.expected } : {}),
  });
  const welcome = await ws.nextJson("welcome");
  await ws.nextJson((m) => m.type === "ack" && m.n === welcome.n);
  return { ws, key, welcome, id: welcome.player.id, n: welcome.n, pos: { x: welcome.player.x, y: welcome.player.y } };
}

async function discoverSuperId(target, actor) {
  const session = await joinOfficial(target, { actor, name: "IdProbe" });
  const id = session.id;
  session.ws.close(1000, "probe done");
  await session.ws.waitForClose();
  return id;
}

async function openPlaceWs(target, ownerSuperId, actor, extraHi = {}) {
  const ws = await openWebSocket(target, `/api/super/world?place=${ownerSuperId}`, {
    cookie: actor.cookie,
  });
  const expected = extraHi.expected !== undefined ? extraHi.expected : (await discoverSuperIdCached(target, actor));
  ws.sendJson({
    type: "hi",
    key: crypto.randomUUID(),
    name: extraHi.name ?? "PlaceUser",
    place: extraHi.place !== undefined ? extraHi.place : ownerSuperId,
    expected,
    reasons: 1,
    ...(extraHi.invite !== undefined ? { invite: extraHi.invite } : {}),
    ...(extraHi.password !== undefined ? { password: extraHi.password } : {}),
  });
  return ws;
}

const superIdCache = new Map();
async function discoverSuperIdCached(target, actor) {
  const k = `${target.origin}:${actor.actorId}`;
  if (!superIdCache.has(k)) {
    superIdCache.set(k, await discoverSuperId(target, actor));
  }
  return superIdCache.get(k);
}

async function placeAdmin(ws, reqId, op, rev, extra = {}) {
  ws.sendJson({ type: "place", request: reqId, op, rev, ...extra });
  return ws.nextJson((m) => m.type === "place" && m.request === reqId);
}

async function walkTo(client, waypoints) {
  let cur = { ...client.pos };
  let n = client.n;
  const points = [];
  let totalDist = 0;

  for (const target of waypoints) {
    const dx = target.x - cur.x;
    const dy = target.y - cur.y;
    const dist = Math.hypot(dx, dy);
    if (dist === 0) continue;
    const segs = Math.ceil(dist / 360);
    for (let i = 1; i <= segs; i++) {
      const nx = Math.round(cur.x + (dx * i) / segs);
      const ny = Math.round(cur.y + (dy * i) / segs);
      const stepDist = Math.hypot(nx - (points.at(-1)?.x ?? cur.x), ny - (points.at(-1)?.y ?? cur.y));
      const ms = Math.min(1000, Math.max(16, Math.ceil((stepDist / SPEED) * 1000) + 12));
      n += 1;
      points.push({ x: nx, y: ny, n, ms });
      totalDist += stepDist;
    }
    cur = { x: target.x, y: target.y };
  }
  if (!points.length) return;
  const requiredMs = Math.ceil((totalDist / SPEED) * 1000) + 120;
  // Server grants 500ms initial credit on join; sleep the remainder conservatively so clock allows the whole trace.
  const waitMs = Math.max(150, requiredMs - 300);
  await sleep(waitMs);
  client.ws.sendJson({ type: "pose", points });
  const targetN = n;
  const reply = await client.ws.nextJson((m) => (m.type === "ack" && m.n === targetN) || m.type === "recover", 8000);
  if (reply.type !== "ack") {
    throw new Error(`walkTo rejected with ${reply.type} at (${reply.x},${reply.y}) n=${reply.n} (wanted n=${targetN})`);
  }
  client.pos = { x: reply.x, y: reply.y };
  client.n = reply.n;
}

// ============================================================================
// 1. WebSocket Handshake, Framing & Rate-Limit Negatives
// ============================================================================

defineSuperCase(
  {
    id: "T2-M3-WS-01",
    feature: "A2-15",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-WS-BINARY"],
    title: "Non-upgrade GET and POST to /api/super/world return 426 WebSocket required",
  },
  async (ctx) => {
    const target = await getTarget();
    const getRes = await httpFetch(target, "/api/super/world", { method: "GET" });
    const postRes = await httpFetch(target, "/api/super/world", { method: "POST" });
    ctx.assert.equal(getRes.status, 426);
    ctx.assert.equal(postRes.status, 426);
  },
);

defineSuperCase(
  {
    id: "T2-M3-WS-02",
    feature: "A1-10",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "WebSocket upgrade with wrong or missing Origin returns 403",
  },
  async (ctx) => {
    const target = await getTarget();
    const wrong = await httpFetch(target, "/api/super/world", {
      method: "GET",
      headers: { Upgrade: "websocket", Origin: "https://evil.example" },
    });
    const missing = await httpFetch(target, "/api/super/world", {
      method: "GET",
      headers: { Upgrade: "websocket" },
    });
    ctx.assert.equal(wrong.status, 403);
    ctx.assert.equal(missing.status, 403);
    ctx.assertOracle("ORA-ACCESS-ACL", {
      authorized: false,
      admitted: wrong.status === 101 || wrong.status === 200,
      status: wrong.status,
    });
  },
);

defineSuperCase(
  {
    id: "T2-M3-WS-03",
    feature: "A1-10",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "WebSocket upgrade with ?invite= in query string is rejected with 400",
  },
  async (ctx) => {
    const target = await getTarget();
    const res = await httpFetch(target, "/api/super/world?invite=deadbeef", {
      method: "GET",
      headers: { Upgrade: "websocket", Origin: target.origin },
    });
    ctx.assert.equal(res.status, 400);
  },
);

defineSuperCase(
  {
    id: "T2-M3-WS-04",
    feature: "A2-15",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-WS-BINARY"],
    title: "Pre-hello malformed JSON closes WebSocket with 1007",
  },
  async (ctx) => {
    const target = await getTarget();
    const ws = await openWebSocket(target, "/api/super/world");
    ws.sendRaw("{not valid json");
    const closed = await ws.waitForClose();
    ctx.assert.equal(closed.code, 1007);
    ctx.assertOracle("ORA-WS-BINARY", { malformedFrame: true, closedCode: closed.code });
  },
);

defineSuperCase(
  {
    id: "T2-M3-WS-05",
    feature: "A2-15",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-WS-BINARY"],
    title: "Pre-hello non-hi message (ping) closes WebSocket with 1008",
  },
  async (ctx) => {
    const target = await getTarget();
    const ws = await openWebSocket(target, "/api/super/world");
    ws.sendJson({ type: "ping" });
    const closed = await ws.waitForClose();
    ctx.assert.equal(closed.code, 1008);
    ctx.assertOracle("ORA-WS-BINARY", { malformedFrame: true, closedCode: closed.code });
  },
);

defineSuperCase(
  {
    id: "T2-M3-WS-06",
    feature: "A2-15",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-WS-BINARY"],
    title: "Invalid hi key format closes WebSocket with 1008",
  },
  async (ctx) => {
    const target = await getTarget();
    const ws = await openWebSocket(target, "/api/super/world");
    ws.sendJson({ type: "hi", key: "bad-key" });
    const closed = await ws.waitForClose();
    ctx.assert.equal(closed.code, 1008);
    ctx.assertOracle("ORA-WS-BINARY", { malformedFrame: true, closedCode: closed.code });
  },
);

defineSuperCase(
  {
    id: "T2-M3-WS-07",
    feature: "A4-W01",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-WS-BINARY"],
    title: "Duplicate session (same guest key) closes previous socket with 4001",
  },
  async (ctx) => {
    const target = await getTarget();
    const key = crypto.randomUUID();
    const first = await joinOfficial(target, { key, name: "DupOne" });
    const second = await joinOfficial(target, { key, name: "DupTwo" });
    try {
      const closed = await first.ws.waitForClose();
      ctx.assert.equal(closed.code, 4001);
      ctx.assert.equal(second.id, first.id);
    } finally {
      second.ws.close(1000, "done");
      await second.ws.waitForClose();
    }
  },
);

defineSuperCase(
  {
    id: "T2-M3-WS-08",
    feature: "A1-10",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-WS-BINARY"],
    title: "hi with mismatched expected actor ID closes WebSocket with 4002",
  },
  async (ctx) => {
    const target = await getTarget();
    const ws = await openWebSocket(target, "/api/super/world");
    ws.sendJson({
      type: "hi",
      key: crypto.randomUUID(),
      expected: `u-${"f".repeat(32)}`,
    });
    const closed = await ws.waitForClose();
    ctx.assert.equal(closed.code, 4002);
  },
);

defineSuperCase(
  {
    id: "T2-M3-WS-09",
    feature: "A1-10",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-WS-BINARY"],
    title: "Official room hi carrying place or invite closes WebSocket with 4004",
  },
  async (ctx) => {
    const target = await getTarget();
    const ws = await openWebSocket(target, "/api/super/world");
    ws.sendJson({
      type: "hi",
      key: crypto.randomUUID(),
      invite: "a".repeat(64),
    });
    const closed = await ws.waitForClose();
    ctx.assert.equal(closed.code, 4004);
  },
);

defineSuperCase(
  {
    id: "T2-M3-WS-10",
    feature: "A2-15",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-WS-BINARY"],
    title: "Oversized WS frame (> 24576 B) closes socket with 1009",
  },
  async (ctx) => {
    const target = await getTarget();
    const client = await joinOfficial(target, { name: "BigFrame" });
    client.ws.sendRaw(JSON.stringify({ type: "chat", text: "x".repeat(25000) }));
    const closed = await client.ws.waitForClose();
    ctx.assert.equal(closed.code, 1009);
    ctx.assertOracle("ORA-WS-BINARY", { oversized: true, closedCode: closed.code });
  },
);

defineSuperCase(
  {
    id: "T2-M3-WS-11",
    feature: "A2-15",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-WS-BINARY"],
    title: "Token-bucket exhaustion closes abusive socket with 1008 while sibling stays alive",
  },
  async (ctx) => {
    const target = await getTarget();
    const abuser = await joinOfficial(target, { name: "Abuser" });
    const sibling = await joinOfficial(target, { name: "Sibling" });
    try {
      for (let i = 0; i < 42; i++) {
        abuser.ws.sendJson({ type: "ping" });
      }
      const closed = await abuser.ws.waitForClose();
      ctx.assert.equal(closed.code, 1008);
      sibling.ws.sendJson({ type: "ping" });
      const pong = await sibling.ws.nextJson("pong");
      ctx.assert.equal(pong.type, "pong");
      ctx.assertOracle("ORA-WS-BINARY", {
        slowConsumer: true,
        closedCode: closed.code,
        siblingAlive: pong.type === "pong",
      });
    } finally {
      sibling.ws.close(1000, "done");
      await sibling.ws.waitForClose();
    }
  },
);

defineSuperCase(
  {
    id: "T2-M3-WS-12",
    feature: "A2-15",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-WS-BINARY"],
    title: "Invalid subscribe interest is rejected cleanly without dropping connection",
  },
  async (ctx) => {
    const target = await getTarget();
    const client = await joinOfficial(target, { name: "SubNeg" });
    try {
      client.ws.sendJson({ type: "subscribe", interest: { rooms: ["LockedRoom"] } });
      const reply = await client.ws.nextJson("subscribed");
      ctx.assert.equal(reply.error, "Invalid interest");
    } finally {
      client.ws.close(1000, "done");
      await client.ws.waitForClose();
    }
  },
);

defineSuperCase(
  {
    id: "T2-M3-WS-13",
    feature: "A2-15",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-WS-BINARY"],
    title: "Edit targeting Object.prototype key (toString) closes WebSocket with 1008",
  },
  async (ctx) => {
    const target = await getTarget();
    const client = await joinOfficial(target, { name: "ProtoKey" });
    client.ws.sendJson({ type: "edit", key: "toString", rev: 0, value: true });
    const closed = await client.ws.waitForClose();
    ctx.assert.equal(closed.code, 1008);
    ctx.assertOracle("ORA-WS-BINARY", { malformedFrame: true, closedCode: closed.code });
  },
);

// ============================================================================
// 2. Named Place ACL Negatives
// ============================================================================

defineSuperCase(
  {
    id: "T2-M3-ACL-01",
    feature: "A4-W02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Named place rejects unauthenticated upgrade and malformed owner ID with 403",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "acl-bad");
    const unauth = await httpFetch(target, `/api/super/world?place=u-${"1".repeat(32)}`, {
      method: "GET",
      headers: { Upgrade: "websocket", Origin: target.origin },
    });
    const badOwner = await httpFetch(target, "/api/super/world?place=not-an-owner", {
      method: "GET",
      headers: { Upgrade: "websocket", Origin: target.origin, cookie: actor.cookie },
    });
    ctx.assert.equal(unauth.status, 403);
    ctx.assert.equal(badOwner.status, 403);
    ctx.assertOracle("ORA-ACCESS-ACL", {
      authorized: false,
      admitted: unauth.status === 101 || unauth.status === 200,
      status: unauth.status,
    });
  },
);

defineSuperCase(
  {
    id: "T2-M3-ACL-02",
    feature: "A4-W02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Private named place denies unlisted user with denied frame and close 4004",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await getActor(target, "acl-owner-priv");
    const guest = await getActor(target, "acl-guest-priv");
    const ownerId = await discoverSuperIdCached(target, owner);

    const ownerWs = await openPlaceWs(target, ownerId, owner);
    const welcome = await ownerWs.nextJson("welcome");
    ctx.assert.equal(welcome.place.owner, ownerId);

    const guestWs = await openPlaceWs(target, ownerId, guest);
    try {
      const denied = await guestWs.nextJson("denied");
      const closed = await guestWs.waitForClose();
      ctx.assert.equal(denied.reason, "not_listed");
      ctx.assert.equal(closed.code, 4004);
      ctx.assertOracle("ORA-ACCESS-ACL", {
        authorized: false,
        admitted: closed.code !== 4004,
      });
    } finally {
      ownerWs.close(1000, "done");
      await ownerWs.waitForClose();
    }
  },
);

defineSuperCase(
  {
    id: "T2-M3-ACL-03",
    feature: "A4-W02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Password-protected place denies missing/wrong password with 4004 + denied and admits correct password",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await getActor(target, "acl-owner-pw");
    const visitor = await getActor(target, "acl-visitor-pw");
    const ownerId = await discoverSuperIdCached(target, owner);

    const ownerWs = await openPlaceWs(target, ownerId, owner);
    let rev = (await ownerWs.nextJson("welcome")).place.rev;
    const cfg = await placeAdmin(ownerWs, 1, "configure", rev, {
      name: "PW Lounge",
      public: true,
      allow: [],
      block: [],
    });
    rev = cfg.place.rev;
    const pwRes = await placeAdmin(ownerWs, 2, "setPassword", rev, { password: "secret-pass" });
    ctx.assert.equal(pwRes.place.passwordProtected, true);

    const noPwWs = await openPlaceWs(target, ownerId, visitor);
    const d1 = await noPwWs.nextJson("denied");
    const c1 = await noPwWs.waitForClose();
    ctx.assert.equal(d1.reason, "password_required");
    ctx.assert.equal(c1.code, 4004);

    const badPwWs = await openPlaceWs(target, ownerId, visitor, { password: "wrong-password" });
    const d2 = await badPwWs.nextJson("denied");
    const c2 = await badPwWs.waitForClose();
    ctx.assert.equal(d2.reason, "password_invalid");
    ctx.assert.equal(c2.code, 4004);

    const goodPwWs = await openPlaceWs(target, ownerId, visitor, { password: "secret-pass" });
    const ok = await goodPwWs.nextJson("welcome");
    ctx.assert.equal(ok.place.owner, ownerId);

    goodPwWs.close(1000, "done");
    ownerWs.close(1000, "done");
    await Promise.all([goodPwWs.waitForClose(), ownerWs.waitForClose()]);
  },
);

defineSuperCase(
  {
    id: "T2-M3-ACL-04",
    feature: "A4-W02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Valid invite admits visitor, and revoke evicts active invitee (4004) and rejects reuse",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await getActor(target, "acl-owner-inv");
    const visitor = await getActor(target, "acl-visitor-inv");
    const ownerId = await discoverSuperIdCached(target, owner);

    const ownerWs = await openPlaceWs(target, ownerId, owner);
    let rev = (await ownerWs.nextJson("welcome")).place.rev;
    const rot = await placeAdmin(ownerWs, 1, "rotate", rev);
    rev = rot.place.rev;
    ctx.assert.match(rot.invite, /^[a-f0-9]{64}$/);

    const invWs = await openPlaceWs(target, ownerId, visitor, { invite: rot.invite });
    await invWs.nextJson("welcome");

    const revk = await placeAdmin(ownerWs, 2, "revoke", rev);
    ctx.assert.equal(revk.place.invited, false);
    const evicted = await invWs.waitForClose();
    ctx.assert.equal(evicted.code, 4004);

    const retryWs = await openPlaceWs(target, ownerId, visitor, { invite: rot.invite });
    const denied = await retryWs.nextJson("denied");
    const c2 = await retryWs.waitForClose();
    ctx.assert.equal(denied.reason, "not_listed");
    ctx.assert.equal(c2.code, 4004);

    ownerWs.close(1000, "done");
    await ownerWs.waitForClose();
  },
);

defineSuperCase(
  {
    id: "T2-M3-ACL-05",
    feature: "A4-W02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Invite rotate invalidates old invite while accepting new invite",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await getActor(target, "acl-owner-rot");
    const visitor = await getActor(target, "acl-visitor-rot");
    const ownerId = await discoverSuperIdCached(target, owner);

    const ownerWs = await openPlaceWs(target, ownerId, owner);
    let rev = (await ownerWs.nextJson("welcome")).place.rev;
    const first = await placeAdmin(ownerWs, 1, "rotate", rev);
    rev = first.place.rev;
    const second = await placeAdmin(ownerWs, 2, "rotate", rev);
    ctx.assert.notEqual(second.invite, first.invite);

    const oldWs = await openPlaceWs(target, ownerId, visitor, { invite: first.invite });
    const denied = await oldWs.nextJson("denied");
    ctx.assert.equal(denied.reason, "not_listed");
    ctx.assert.equal((await oldWs.waitForClose()).code, 4004);

    const newWs = await openPlaceWs(target, ownerId, visitor, { invite: second.invite });
    const ok = await newWs.nextJson("welcome");
    ctx.assert.equal(ok.place.owner, ownerId);

    newWs.close(1000, "done");
    ownerWs.close(1000, "done");
    await Promise.all([newWs.waitForClose(), ownerWs.waitForClose()]);
  },
);

defineSuperCase(
  {
    id: "T2-M3-ACL-06",
    feature: "A4-W02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Blocked user is denied even when place is public and visitor holds a valid invite (blockOverridesAllow)",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await getActor(target, "acl-owner-blk");
    const visitor = await getActor(target, "acl-visitor-blk");
    const ownerId = await discoverSuperIdCached(target, owner);
    const visitorId = await discoverSuperIdCached(target, visitor);

    const ownerWs = await openPlaceWs(target, ownerId, owner);
    let rev = (await ownerWs.nextJson("welcome")).place.rev;
    const rot = await placeAdmin(ownerWs, 1, "rotate", rev);
    rev = rot.place.rev;
    await placeAdmin(ownerWs, 2, "configure", rev, {
      name: "Public But Blocked",
      public: true,
      allow: [],
      block: [visitorId],
    });

    const blkWs = await openPlaceWs(target, ownerId, visitor, { invite: rot.invite });
    const denied = await blkWs.nextJson("denied");
    const closed = await blkWs.waitForClose();
    ctx.assert.equal(denied.reason, "blocked");
    ctx.assert.equal(closed.code, 4004);

    ownerWs.close(1000, "done");
    await ownerWs.waitForClose();
    ctx.assertOracle("ORA-ACCESS-ACL", {
      blockOverridesAllow: true,
      admitted: closed.code !== 4004,
    });
  },
);

defineSuperCase(
  {
    id: "T2-M3-ACL-07",
    feature: "A4-W02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Place configure rejects overlapping allow and block lists",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await getActor(target, "acl-owner-ovlp");
    const visitor = await getActor(target, "acl-visitor-ovlp");
    const ownerId = await discoverSuperIdCached(target, owner);
    const visitorId = await discoverSuperIdCached(target, visitor);

    const ownerWs = await openPlaceWs(target, ownerId, owner);
    const rev = (await ownerWs.nextJson("welcome")).place.rev;
    const res = await placeAdmin(ownerWs, 1, "configure", rev, {
      name: "Overlap",
      public: false,
      allow: [visitorId],
      block: [visitorId],
    });
    ctx.assert.equal(res.error, "Invalid settings.");
    ownerWs.close(1000, "done");
    await ownerWs.waitForClose();
  },
);

defineSuperCase(
  {
    id: "T2-M3-ACL-08",
    feature: "A4-W02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Non-owner sending place admin ops (configure, rotate, revoke, setPassword) is rejected with Owner only.",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await getActor(target, "acl-owner-non");
    const visitor = await getActor(target, "acl-visitor-non");
    const ownerId = await discoverSuperIdCached(target, owner);

    const ownerWs = await openPlaceWs(target, ownerId, owner);
    const rev = (await ownerWs.nextJson("welcome")).place.rev;
    await placeAdmin(ownerWs, 1, "configure", rev, { name: "OpenRoom", public: true, allow: [], block: [] });

    const visWs = await openPlaceWs(target, ownerId, visitor);
    await visWs.nextJson("welcome");

    let req = 10;
    for (const [op, extra] of [
      ["configure", { name: "Hijack", public: false, allow: [], block: [] }],
      ["rotate", {}],
      ["revoke", {}],
      ["setPassword", { password: "hijack-password" }],
    ]) {
      const r = await placeAdmin(visWs, req++, op, rev + 1, extra);
      ctx.assert.equal(r.error, "Owner only.", `non-owner op ${op} should fail`);
    }

    visWs.close(1000, "done");
    ownerWs.close(1000, "done");
    await Promise.all([visWs.waitForClose(), ownerWs.waitForClose()]);
  },
);

defineSuperCase(
  {
    id: "T2-M3-ACL-09",
    feature: "A4-B02",
    tier: 2,
    milestone: "m3",
    edgeCases: ["EC-09"],
    oracle: ["ORA-ACCESS-ACL"],
    title: "Place configure rejects requiredAchievements containing /pool/i",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await getActor(target, "acl-owner-pool");
    const ownerId = await discoverSuperIdCached(target, owner);
    const ownerWs = await openPlaceWs(target, ownerId, owner);
    const rev = (await ownerWs.nextJson("welcome")).place.rev;
    const res = await placeAdmin(ownerWs, 1, "configure", rev, {
      name: "No Pool Gate",
      public: false,
      allow: [],
      block: [],
      requiredAchievements: ["super_pool_master"],
    });
    ctx.assert.equal(res.error, "Invalid settings.");
    ownerWs.close(1000, "done");
    await ownerWs.waitForClose();
  },
);

defineSuperCase(
  {
    id: "T2-M3-ACL-10",
    feature: "A4-W02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Place setPassword rejects short (<4) and control-character passwords",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await getActor(target, "acl-owner-shortpw");
    const ownerId = await discoverSuperIdCached(target, owner);
    const ownerWs = await openPlaceWs(target, ownerId, owner);
    const rev = (await ownerWs.nextJson("welcome")).place.rev;
    const r1 = await placeAdmin(ownerWs, 1, "setPassword", rev, { password: "abc" });
    const r2 = await placeAdmin(ownerWs, 2, "setPassword", rev, { password: "good\x00bad" });
    ctx.assert.match(r1.error, /4 to 128/);
    ctx.assert.match(r2.error, /4 to 128/);
    ownerWs.close(1000, "done");
    await ownerWs.waitForClose();
  },
);

defineSuperCase(
  {
    id: "T2-M3-ACL-11",
    feature: "A4-W02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Named place hi with mismatched place or missing expected closes with 4004",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await getActor(target, "acl-owner-mishi");
    const ownerId = await discoverSuperIdCached(target, owner);
    const ws = await openWebSocket(target, `/api/super/world?place=${ownerId}`, { cookie: owner.cookie });
    ws.sendJson({ type: "hi", key: crypto.randomUUID(), place: ownerId });
    const closed = await ws.waitForClose();
    ctx.assert.equal(closed.code, 4004);
  },
);

// ============================================================================
// 3. Chat & Safety Negatives
// ============================================================================

defineSuperCase(
  {
    id: "T2-M3-SAF-01",
    feature: "A4-A02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT"],
    title: "Chat message longer than 240 chars is truncated to <= 240 chars",
  },
  async (ctx) => {
    const target = await getTarget();
    const client = await joinOfficial(target, { name: "LongChat" });
    try {
      client.ws.sendJson({ type: "chat", text: "A".repeat(400) });
      const msg = await client.ws.nextJson("chat");
      ctx.assert.equal(msg.text.length, 240);
      ctx.assertOracle("ORA-AVATAR-CHAT", { sanitizedText: msg.text });
    } finally {
      client.ws.close(1000, "done");
      await client.ws.waitForClose();
    }
  },
);

defineSuperCase(
  {
    id: "T2-M3-SAF-02",
    feature: "A4-A02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT"],
    title: "Chat containing BiDi overrides and C0/control chars is sanitized via ORA-AVATAR-CHAT",
  },
  async (ctx) => {
    const target = await getTarget();
    const client = await joinOfficial(target, { name: "BidiChat" });
    try {
      client.ws.sendJson({ type: "chat", text: "Hello\u202e\x07\x1b World\u2066!" });
      const msg = await client.ws.nextJson("chat");
      ctx.assert.equal(msg.text, "Hello World!");
      ctx.assertOracle("ORA-AVATAR-CHAT", { sanitizedText: msg.text });
    } finally {
      client.ws.close(1000, "done");
      await client.ws.waitForClose();
    }
  },
);

defineSuperCase(
  {
    id: "T2-M3-SAF-03",
    feature: "A4-A02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT"],
    title: "Chat containing <script>alert(1)</script> is dropped when pure and stripped when mixed",
  },
  async (ctx) => {
    const target = await getTarget();
    const client = await joinOfficial(target, { name: "XssScript" });
    try {
      const sentinel = "sentinel-saf03-clean";
      client.ws.sendJson({ type: "chat", text: "<script>alert(1)</script>" });
      client.ws.sendJson({ type: "chat", text: sentinel });
      const first = await client.ws.nextJson("chat");
      ctx.assert.equal(first.text, sentinel, "Pure <script> XSS payload must be dropped before sentinel");

      await sleep(1000);
      client.ws.sendJson({ type: "chat", text: "hi <script>alert(1)</script> bye" });
      const mixed = await client.ws.nextJson("chat");
      ctx.assert.match(mixed.text, /\bhi\b.*\bbye\b/);
      ctx.assert.doesNotMatch(mixed.text, /<script|alert\(|onerror/i);
      ctx.assertOracle("ORA-AVATAR-CHAT", { sanitizedText: mixed.text }, "Server broadcast unstripped <script> XSS");
    } finally {
      client.ws.close(1000, "done");
      await client.ws.waitForClose();
    }
  },
);

defineSuperCase(
  {
    id: "T2-M3-SAF-04",
    feature: "A4-A02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT"],
    title: "Chat containing <img onerror> is dropped when pure and stripped when mixed",
  },
  async (ctx) => {
    const target = await getTarget();
    const client = await joinOfficial(target, { name: "XssImg" });
    try {
      const sentinel = "sentinel-saf04-clean";
      client.ws.sendJson({ type: "chat", text: "<img src=x onerror=alert(1)>" });
      client.ws.sendJson({ type: "chat", text: sentinel });
      const first = await client.ws.nextJson("chat");
      ctx.assert.equal(first.text, sentinel, "Pure <img onerror> XSS payload must be dropped before sentinel");

      await sleep(1000);
      client.ws.sendJson({ type: "chat", text: "hi <img src=x onerror=alert(1)> bye" });
      const mixed = await client.ws.nextJson("chat");
      ctx.assert.match(mixed.text, /\bhi\b.*\bbye\b/);
      ctx.assert.doesNotMatch(mixed.text, /<img|onerror|alert\(/i);
      ctx.assertOracle("ORA-AVATAR-CHAT", { sanitizedText: mixed.text }, "Server broadcast unstripped <img onerror> XSS");
    } finally {
      client.ws.close(1000, "done");
      await client.ws.waitForClose();
    }
  },
);

defineSuperCase(
  {
    id: "T2-M3-SAF-05",
    feature: "A4-A02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT"],
    title: "Chat containing HTML-entity encoded XSS is dropped when pure and stripped when mixed",
  },
  async (ctx) => {
    const target = await getTarget();
    const client = await joinOfficial(target, { name: "XssEnt" });
    try {
      const sentinel = "sentinel-saf05-clean";
      client.ws.sendJson({ type: "chat", text: "&#x3c;script&#x3e;alert(1)&#x3c;/script&#x3e;" });
      client.ws.sendJson({ type: "chat", text: sentinel });
      const first = await client.ws.nextJson("chat");
      ctx.assert.equal(first.text, sentinel, "Pure entity-encoded XSS payload must be dropped before sentinel");

      await sleep(1000);
      client.ws.sendJson({ type: "chat", text: "hi &#x3c;script&#x3e;alert(1)&#x3c;/script&#x3e; bye" });
      const mixed = await client.ws.nextJson("chat");
      ctx.assert.match(mixed.text, /\bhi\b.*\bbye\b/);
      ctx.assert.doesNotMatch(mixed.text, /&#x3c;|<script|alert\(|onerror/i);
      ctx.assertOracle("ORA-AVATAR-CHAT", { sanitizedText: mixed.text }, "Server broadcast unstripped entity-encoded XSS");
    } finally {
      client.ws.close(1000, "done");
      await client.ws.waitForClose();
    }
  },
);

defineSuperCase(
  {
    id: "T2-M3-SAF-06",
    feature: "A4-A02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT"],
    title: "Duplicate rapid chat is throttled with safety notice and empty chat is ignored",
  },
  async (ctx) => {
    const target = await getTarget();
    const client = await joinOfficial(target, { name: "SpamChat" });
    try {
      client.ws.sendJson({ type: "chat", text: "   \x00  " });
      client.ws.sendJson({ type: "chat", text: "hello room" });
      const first = await client.ws.nextJson("chat");
      ctx.assert.equal(first.text, "hello room");
      client.ws.sendJson({ type: "chat", text: "hello room" });
      const notice = await client.ws.nextJson("safety");
      ctx.assert.match(notice.notice, /paused/i);
      ctx.assertOracle("ORA-AVATAR-CHAT", { sanitizedText: first.text });
    } finally {
      client.ws.close(1000, "done");
      await client.ws.waitForClose();
    }
  },
);

defineSuperCase(
  {
    id: "T2-M3-SAF-07",
    feature: "A4-A05",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT"],
    title: "Forged achievement-display is rejected for signed-in users and guests",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "saf-ach");
    const signed = await joinOfficial(target, { actor, name: "Forger" });
    const guest = await joinOfficial(target, { name: "GuestForger" });
    try {
      signed.ws.sendJson({
        type: "achievement-display",
        achievementId: "arcade_champion",
        proof: { verified: true, hmac: "f".repeat(64) },
      });
      const sReply = await signed.ws.nextJson("achievement-display");
      ctx.assert.equal(sReply.error, "Achievement not earned.");

      guest.ws.sendJson({ type: "achievement-display", achievementId: "arcade_champion" });
      const gReply = await guest.ws.nextJson("achievement-display");
      ctx.assert.equal(gReply.error, "Sign in to display achievements.");
      ctx.assertOracle("ORA-AVATAR-CHAT", {
        forgedAchievement: true,
        accepted: sReply.error !== "Achievement not earned." || gReply.error !== "Sign in to display achievements.",
      });
    } finally {
      signed.ws.close(1000, "done");
      guest.ws.close(1000, "done");
      await Promise.all([signed.ws.waitForClose(), guest.ws.waitForClose()]);
    }
  },
);

defineSuperCase(
  {
    id: "T2-M3-SAF-08",
    feature: "A4-B02",
    tier: 2,
    milestone: "m3",
    edgeCases: ["EC-09"],
    oracle: ["ORA-RANK-TRUST"],
    title: "achievement-display matching /pool/i is strictly rejected",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "saf-pool");
    const client = await joinOfficial(target, { actor, name: "PoolAch" });
    try {
      for (const badId of ["pool_shark", "super_backroom_pool", "POOL_WINNER"]) {
        client.ws.sendJson({ type: "achievement-display", achievementId: badId });
        const reply = await client.ws.nextJson("achievement-display");
        ctx.assert.equal(reply.error, "Achievement unavailable.");
        ctx.assertOracle("ORA-RANK-TRUST", {
          appId: "super-backroom-pool",
          tampered: true,
          rejected: reply.error === "Achievement unavailable.",
        });
      }
    } finally {
      client.ws.close(1000, "done");
      await client.ws.waitForClose();
    }
  },
);

defineSuperCase(
  {
    id: "T2-M3-SAF-09",
    feature: "A4-W05",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Safety negatives reject self-block, guest report, invalid report reason, and absent user block without receipt",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "saf-neg");
    const signed = await joinOfficial(target, { actor, name: "SafetyUser" });
    const guest = await joinOfficial(target, { name: "SafetyGuest" });
    try {
      signed.ws.sendJson({ type: "safety", request: 1, op: "block", peer: signed.id });
      ctx.assert.equal((await signed.ws.nextJson((m) => m.type === "safety" && m.request === 1)).error, "Invalid safety request.");

      guest.ws.sendJson({ type: "safety", request: 1, op: "report", seq: 1, proof: crypto.randomUUID(), reason: "Spam or scam" });
      ctx.assert.match((await guest.ws.nextJson((m) => m.type === "safety" && m.request === 1)).error, /Sign in/);

      signed.ws.sendJson({ type: "safety", request: 2, op: "report", seq: 1, proof: crypto.randomUUID(), reason: "NotAReason" });
      ctx.assert.equal((await signed.ws.nextJson((m) => m.type === "safety" && m.request === 2)).error, "Invalid safety request.");

      signed.ws.sendJson({ type: "safety", request: 3, op: "block", peer: `u-${"9".repeat(32)}` });
      ctx.assert.match((await signed.ws.nextJson((m) => m.type === "safety" && m.request === 3)).error, /absent/i);
    } finally {
      signed.ws.close(1000, "done");
      guest.ws.close(1000, "done");
      await Promise.all([signed.ws.waitForClose(), guest.ws.waitForClose()]);
    }
  },
);

// ============================================================================
// 4. MBT-02 Occupancy Gate State Machine (Arcade & Den shutters)
// ============================================================================

defineSuperCase(
  {
    id: "T2-M3-MBT-01",
    feature: "A4-C04",
    tier: 2,
    milestone: "m3",
    edgeCases: ["EC-12"],
    mbtId: "MBT-02",
    oracle: ["ORA-WORLD-AUTH"],
    title: "MBT-02: Arcade shutter enforces proximity, stale rev rejection, and Space occupied boundary",
  },
  async (ctx) => {
    const target = await getTarget();
    const op = await joinOfficial(target, { name: "ArcadeOp" });
    const blocker = await joinOfficial(target, { name: "ArcadeBlocker" });
    try {
      const curRev = op.welcome.state.arcade?.rev ?? 0;
      // 1. Far away (Reception spawn)
      op.ws.sendJson({ type: "edit", key: "arcade", rev: curRev, value: true });
      const farErr = await op.ws.nextJson((m) => m.type === "edit" && m.key === "arcade");
      ctx.assert.equal(farErr.error, "Move closer to the control");

      // 2. Stale rev
      op.ws.sendJson({ type: "edit", key: "arcade", rev: curRev + 99, value: true });
      const staleErr = await op.ws.nextJson((m) => m.type === "edit" && m.key === "arcade");
      ctx.assert.equal(staleErr.error, "Changed by another player");
      ctx.assertOracle("ORA-WORLD-AUTH", {
        staleRev: true,
        rejected: staleErr.error === "Changed by another player",
        conflictError: staleErr.error,
      });

      // 3. Walk both in parallel: op -> button (-304, 1910), blocker -> threshold (-355, 1856) (outside inRoom, gap < 12)
      await Promise.all([
        walkTo(op, [{ x: -550, y: 3200 }, { x: 920, y: 3200 }, { x: 920, y: 2240 }, { x: -304, y: 2240 }, { x: -304, y: 1910 }]),
        walkTo(blocker, [{ x: -550, y: 3200 }, { x: 920, y: 3200 }, { x: 920, y: 2240 }, { x: -355, y: 2240 }, { x: -355, y: 1856 }]),
      ]);

      op.ws.sendJson({ type: "edit", key: "arcade", rev: curRev, value: true });
      const occErr = await op.ws.nextJson((m) => m.type === "edit" && m.key === "arcade");
      ctx.assert.equal(occErr.error, "Space occupied");
    } finally {
      op.ws.close(1000, "done");
      blocker.ws.close(1000, "done");
      await Promise.all([op.ws.waitForClose(), blocker.ws.waitForClose()]);
    }
  },
);

defineSuperCase(
  {
    id: "T2-M3-MBT-02",
    feature: "A4-C04",
    tier: 2,
    milestone: "m3",
    edgeCases: ["EC-12"],
    mbtId: "MBT-02",
    oracle: ["ORA-WORLD-AUTH"],
    title: "MBT-02: Arcade shutter blocks closing with 1 and 2 occupants and succeeds when empty (0 occupants)",
  },
  async (ctx) => {
    const target = await getTarget();
    const op = await joinOfficial(target, { name: "ArcadeCtrl" });
    const p1 = await joinOfficial(target, { name: "ArcVis1" });
    const p2 = await joinOfficial(target, { name: "ArcVis2" });
    let closedP1 = false;
    let closedP2 = false;
    try {
      let rev = op.welcome.state.arcade?.rev ?? 0;
      // Ensure open initially if needed, walking all 3 concurrently.
      await Promise.all([
        walkTo(op, [{ x: -550, y: 3200 }, { x: 920, y: 3200 }, { x: 920, y: 2240 }, { x: -304, y: 2240 }, { x: -304, y: 1910 }]),
        walkTo(p1, [{ x: -550, y: 3200 }, { x: 920, y: 3200 }, { x: 920, y: 2240 }, { x: -764, y: 2240 }, { x: -764, y: 1700 }]),
        walkTo(p2, [{ x: -550, y: 3200 }, { x: 920, y: 3200 }, { x: 920, y: 2240 }, { x: -700, y: 2240 }, { x: -700, y: 1700 }]),
      ]);

      // 2 occupants inside
      op.ws.sendJson({ type: "edit", key: "arcade", rev, value: true });
      const err2 = await op.ws.nextJson((m) => m.type === "edit" && m.key === "arcade");
      ctx.assert.equal(err2.error, "Room in use");

      // Drop to 1 occupant
      p2.ws.close(1000, "exit");
      await p2.ws.waitForClose();
      closedP2 = true;
      await sleep(80);
      op.ws.sendJson({ type: "edit", key: "arcade", rev, value: true });
      const err1 = await op.ws.nextJson((m) => m.type === "edit" && m.key === "arcade");
      ctx.assert.equal(err1.error, "Room in use");

      // Drop to 0 occupants
      p1.ws.close(1000, "exit");
      await p1.ws.waitForClose();
      closedP1 = true;
      await sleep(80);
      op.ws.sendJson({ type: "edit", key: "arcade", rev, value: true });
      const closedReply = await op.ws.nextJson((m) => m.type === "edit" && m.key === "arcade");
      ctx.assert.equal(closedReply.error, undefined);
      ctx.assert.equal(closedReply.value, true);
      rev = closedReply.rev;
      ctx.assertOracle("ORA-WORLD-AUTH", {
        roomOccupants: 0,
        gateClosed: closedReply.value === true,
      });

      // Re-open so shared target stays clean
      op.ws.sendJson({ type: "edit", key: "arcade", rev, value: false });
      const openReply = await op.ws.nextJson((m) => m.type === "edit" && m.key === "arcade");
      ctx.assert.equal(openReply.value, false);
    } finally {
      op.ws.close(1000, "done");
      if (!closedP1) p1.ws.close(1000, "done");
      if (!closedP2) p2.ws.close(1000, "done");
      await Promise.all([
        op.ws.waitForClose(),
        closedP1 ? Promise.resolve() : p1.ws.waitForClose(),
        closedP2 ? Promise.resolve() : p2.ws.waitForClose(),
      ]);
    }
  },
);

defineSuperCase(
  {
    id: "T2-M3-MBT-03",
    feature: "A4-W06",
    tier: 2,
    milestone: "m3",
    mbtId: "MBT-02",
    oracle: ["ORA-WORLD-AUTH"],
    title: "MBT-02: Den shutter enforces proximity, stale rev, Space occupied, and 0/1/2 occupant gate rules",
  },
  async (ctx) => {
    const target = await getTarget();
    const op = await joinOfficial(target, { name: "DenCtrl" });
    const blocker = await joinOfficial(target, { name: "DenBlocker" });
    const v1 = await joinOfficial(target, { name: "DenVis1" });
    const v2 = await joinOfficial(target, { name: "DenVis2" });
    let closedV1 = false;
    let closedV2 = false;
    let closedBlk = false;
    try {
      let rev = op.welcome.state.den?.rev ?? 0;
      op.ws.sendJson({ type: "edit", key: "den", rev, value: true });
      const farErr = await op.ws.nextJson((m) => m.type === "edit" && m.key === "den");
      ctx.assert.equal(farErr.error, "Move closer to the control");

      op.ws.sendJson({ type: "edit", key: "den", rev: rev + 50, value: true });
      const staleErr = await op.ws.nextJson((m) => m.type === "edit" && m.key === "den");
      ctx.assert.equal(staleErr.error, "Changed by another player");
      ctx.assertOracle("ORA-WORLD-AUTH", {
        staleRev: true,
        rejected: staleErr.error === "Changed by another player",
        conflictError: staleErr.error,
      });

      // Walk all 4 in parallel from Reception east around the closed y=2640 wall (x>840) and through the open Den shutter.
      await Promise.all([
        walkTo(op, [{ x: -550, y: 3200 }, { x: 920, y: 3200 }, { x: 920, y: 2600 }, { x: 1990, y: 1380 }]),
        walkTo(blocker, [{ x: -550, y: 3200 }, { x: 920, y: 3200 }, { x: 920, y: 2600 }, { x: 2040, y: 1380 }, { x: 2040, y: 1318 }]),
        walkTo(v1, [{ x: -550, y: 3200 }, { x: 920, y: 3200 }, { x: 920, y: 2600 }, { x: 2150, y: 1400 }, { x: 2150, y: 1200 }]),
        walkTo(v2, [{ x: -550, y: 3200 }, { x: 920, y: 3200 }, { x: 920, y: 2600 }, { x: 2250, y: 1400 }, { x: 2250, y: 1200 }]),
      ]);

      // 2 occupants inside
      op.ws.sendJson({ type: "edit", key: "den", rev, value: true });
      const err2 = await op.ws.nextJson((m) => m.type === "edit" && m.key === "den");
      ctx.assert.equal(err2.error, "Room in use");

      // 1 occupant inside
      v2.ws.close(1000, "exit");
      await v2.ws.waitForClose();
      closedV2 = true;
      await sleep(80);
      op.ws.sendJson({ type: "edit", key: "den", rev, value: true });
      const err1 = await op.ws.nextJson((m) => m.type === "edit" && m.key === "den");
      ctx.assert.equal(err1.error, "Room in use");

      // 0 inside, blocker standing on shutter threshold
      v1.ws.close(1000, "exit");
      await v1.ws.waitForClose();
      closedV1 = true;
      await sleep(80);
      op.ws.sendJson({ type: "edit", key: "den", rev, value: true });
      const occErr = await op.ws.nextJson((m) => m.type === "edit" && m.key === "den");
      ctx.assert.equal(occErr.error, "Space occupied");

      // Blocker exits -> closing succeeds
      blocker.ws.close(1000, "exit");
      await blocker.ws.waitForClose();
      closedBlk = true;
      await sleep(80);
      op.ws.sendJson({ type: "edit", key: "den", rev, value: true });
      const closedReply = await op.ws.nextJson((m) => m.type === "edit" && m.key === "den");
      ctx.assert.equal(closedReply.error, undefined);
      ctx.assert.equal(closedReply.value, true);
      rev = closedReply.rev;
      ctx.assertOracle("ORA-WORLD-AUTH", {
        roomOccupants: 0,
        gateClosed: closedReply.value === true,
      });

      op.ws.sendJson({ type: "edit", key: "den", rev, value: false });
      const openReply = await op.ws.nextJson((m) => m.type === "edit" && m.key === "den");
      ctx.assert.equal(openReply.value, false);
    } finally {
      op.ws.close(1000, "done");
      if (!closedBlk) blocker.ws.close(1000, "done");
      if (!closedV1) v1.ws.close(1000, "done");
      if (!closedV2) v2.ws.close(1000, "done");
      await Promise.all([
        op.ws.waitForClose(),
        closedBlk ? Promise.resolve() : blocker.ws.waitForClose(),
        closedV1 ? Promise.resolve() : v1.ws.waitForClose(),
        closedV2 ? Promise.resolve() : v2.ws.waitForClose(),
      ]);
    }
  },
);
