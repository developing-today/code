import {
  acquireTarget,
  httpFetch,
  openBrowserSession,
  openWebSocket,
  signInLaunchpad,
} from "../harness/clients.mjs";
import { defineSuperCase, onSuiteCleanup } from "../harness/oracles.mjs";

const SPAWN = Object.freeze({ x: -550, y: 2950 });
const DESK_NEAR = Object.freeze({ x: -550, y: 2910 });
const REC_CARDS_NEAR = Object.freeze({ x: -980, y: 3120 });
const ARCADE_BTN_NEAR = Object.freeze({ x: -304, y: 1930 });
const ARCADE_INSIDE = Object.freeze({ x: -780, y: 1500 });
const DEN_BTN_NEAR = Object.freeze({ x: 884, y: 1380 });
const DEN_INSIDE = Object.freeze({ x: 2430, y: 1000 });
const HALL_BOOTH6_NEAR = Object.freeze({ x: 1180, y: 3060 });

const PATHS = Object.freeze({
  desk: [SPAWN, DESK_NEAR],
  recCards: [SPAWN, { x: -550, y: 3120 }, REC_CARDS_NEAR],
  arcadeBtn: [
    SPAWN,
    { x: -550, y: 3200 },
    { x: 920, y: 3200 },
    { x: 920, y: 2240 },
    { x: -304, y: 2240 },
    ARCADE_BTN_NEAR,
  ],
  arcadeInside: [
    SPAWN,
    { x: -550, y: 3200 },
    { x: 920, y: 3200 },
    { x: 920, y: 2240 },
    { x: -790, y: 2240 },
    { x: -780, y: 1840 },
    ARCADE_INSIDE,
  ],
  hallBooth6: [
    SPAWN,
    { x: -550, y: 3120 },
    { x: -550, y: 3200 },
    { x: 1050, y: 3200 },
    HALL_BOOTH6_NEAR,
  ],
  denBtn: [
    SPAWN,
    { x: -550, y: 3120 },
    { x: -550, y: 3200 },
    { x: 960, y: 3200 },
    { x: 960, y: 1400 },
    DEN_BTN_NEAR,
  ],
  denInside: [
    SPAWN,
    { x: -550, y: 3120 },
    { x: -550, y: 3200 },
    { x: 1050, y: 3200 },
    { x: 1950, y: 3200 },
    { x: 1950, y: 1400 },
    { x: 2430, y: 1400 },
    DEN_INSIDE,
  ],
});

const GESTURES = Object.freeze([
  "wave",
  "dance",
  "dance_rave",
  "cheer",
  "tip_hat",
  "shrug",
  "sleep",
]);

const STICKERS = Object.freeze(["♥", "★", "☕", "♫", "⚽", "🥂", "✦"]);

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

let sharedTargetPromise = null;
let sharedBrowserPromise = null;
let suiteActorsPromise = null;

function getTarget() {
  if (!sharedTargetPromise) {
    sharedTargetPromise = acquireTarget();
  }
  return sharedTargetPromise;
}

async function getBrowser() {
  if (!sharedBrowserPromise) {
    const target = await getTarget();
    sharedBrowserPromise = openBrowserSession(target, {
      viewport: { width: 1280, height: 800 },
    });
  }
  return sharedBrowserPromise;
}

async function withPage(opts, fn) {
  const target = await getTarget();
  const rootBrowser = await getBrowser();
  const context = await rootBrowser.browser.newContext({
    ignoreHTTPSErrors: true,
    serviceWorkers: "block",
    viewport: opts.viewport ?? { width: 1280, height: 800 },
    isMobile: opts.isMobile ?? false,
    hasTouch: opts.hasTouch ?? false,
    reducedMotion: opts.reducedMotion ?? "no-preference",
  });
  if (opts.cookie) {
    const eq = opts.cookie.indexOf("=");
    await context.addCookies([
      {
        name: opts.cookie.slice(0, eq),
        value: opts.cookie.slice(eq + 1),
        url: target.origin + "/",
        secure: target.origin.startsWith("https://"),
        httpOnly: true,
        sameSite: "Strict",
      },
    ]);
  }
  const page = await context.newPage();
  page.setDefaultTimeout(opts.defaultTimeoutMs ?? 15000);
  const pageErrors = [];
  const consoleErrors = [];
  const failedAssets = [];
  page.on("pageerror", (err) => pageErrors.push(err.message));
  page.on("console", (msg) => {
    if (msg.type() === "error") consoleErrors.push(msg.text());
  });
  page.on("response", (res) => {
    if (res.status() >= 400) {
      failedAssets.push({
        url: res.url(),
        status: res.status(),
        resourceType: res.request().resourceType(),
      });
    }
  });
  try {
    return await fn({ target, context, page, pageErrors, consoleErrors, failedAssets });
  } finally {
    await context.close();
  }
}

function buildTrace(waypoints, startN) {
  const points = [];
  let n = startN;
  let totalDist = 0;
  for (let i = 1; i < waypoints.length; i++) {
    const a = waypoints[i - 1];
    const b = waypoints[i];
    const dist = Math.hypot(b.x - a.x, b.y - a.y);
    if (dist < 1e-6) continue;
    const chunks = Math.max(1, Math.ceil(dist / 300));
    for (let c = 1; c <= chunks; c++) {
      const segDist = dist / chunks;
      totalDist += segDist;
      n += 1;
      points.push({
        x: Math.round((a.x + ((b.x - a.x) * c) / chunks) * 100) / 100,
        y: Math.round((a.y + ((b.y - a.y) * c) / chunks) * 100) / 100,
        n,
        ms: Math.max(20, Math.ceil(segDist / 0.39) + 15),
      });
    }
  }
  return { points, totalDist, endN: n };
}

async function joinWorld(target, opts = {}) {
  const path = opts.place ? `/api/super/world?place=${encodeURIComponent(opts.place)}` : "/api/super/world";
  const ws = await openWebSocket(target, path, opts.cookie ? { cookie: opts.cookie } : {});
  const hi = {
    type: "hi",
    key: opts.key ?? crypto.randomUUID(),
    name: opts.name ?? "Visitor",
    color: opts.color ?? "#74f3c5",
    ...(opts.expected ? { expected: opts.expected } : {}),
    ...(opts.place ? { place: opts.place } : {}),
    ...(opts.invite !== undefined ? { invite: opts.invite } : {}),
    ...(opts.password !== undefined ? { password: opts.password } : {}),
    ...(opts.reasons ? { reasons: 1 } : {}),
    ...(opts.avatar !== undefined ? { avatar: opts.avatar } : {}),
    ...(opts.hue !== undefined ? { hue: opts.hue } : {}),
    ...(opts.palette !== undefined ? { palette: opts.palette } : {}),
    ...(opts.scaleClass !== undefined ? { scaleClass: opts.scaleClass } : {}),
    ...(opts.batch ? { batch: 1 } : {}),
    ...(opts.syncState ? { syncState: 1 } : {}),
    ...(opts.interest !== undefined ? { interest: opts.interest } : {}),
    ...(opts.role !== undefined ? { role: opts.role } : {}),
    ...(opts.badge !== undefined ? { badge: opts.badge } : {}),
  };
  ws.sendJson(hi);
  if (opts.expectDenied) {
    const denied = await ws.nextJson((m) => m.type === "denied", 6000);
    const closed = await ws.waitForClose(5000);
    return { ws, denied, closed };
  }
  const welcome = await ws.nextJson("welcome", 8000);
  return {
    ws,
    welcome,
    id: welcome.player.id,
    n: welcome.n,
    pos: { x: welcome.player.x, y: welcome.player.y },
    lastWalkAt: Date.now(),
  };
}

async function createSignedInActor(target, name = "Tester") {
  const auth = await signInLaunchpad(target);
  const conn = await joinWorld(target, { cookie: auth.cookie, name });
  return { auth, actorId: conn.id, conn };
}

async function walkConnection(conn, waypoints) {
  const startPos = conn.pos;
  const fullWaypoints =
    Math.hypot(waypoints[0].x - startPos.x, waypoints[0].y - startPos.y) < 1
      ? waypoints
      : [startPos, ...waypoints];
  const { points, totalDist } = buildTrace(fullWaypoints, conn.n);
  if (!points.length) return conn.pos;
  const elapsedSince = Date.now() - (conn.lastWalkAt ?? 0);
  const neededMs = Math.ceil(totalDist / 0.39) + 60;
  const waitMs = Math.max(0, neededMs - elapsedSince);
  if (waitMs > 0) await sleep(waitMs);
  conn.ws.sendJson({ type: "pose", name: conn.welcome.player.name, color: conn.welcome.player.color, points });
  const targetN = points.at(-1).n;
  const reply = await conn.ws.nextJson((m) => (m.type === "ack" && m.n === targetN) || m.type === "recover", 8000);
  conn.lastWalkAt = Date.now();
  if (reply.type === "recover") {
    conn.n = reply.n;
    conn.pos = { x: reply.x, y: reply.y };
    throw new Error(`walkConnection rejected with recover at (${reply.x},${reply.y}) n=${reply.n}`);
  }
  conn.n = reply.n;
  conn.pos = { x: reply.x, y: reply.y };
  return conn.pos;
}

let keepAliveTimer = null;

async function getParkedActors() {
  if (!suiteActorsPromise) {
    suiteActorsPromise = (async () => {
      const target = await getTarget();
      const [arcadeBtnAuth, denBtnAuth, booth6Auth, cardsAuth] = await Promise.all([
        signInLaunchpad(target),
        signInLaunchpad(target),
        signInLaunchpad(target),
        signInLaunchpad(target),
      ]);
      const [arcadeBtn, denBtn, booth6, cards] = await Promise.all([
        joinWorld(target, { cookie: arcadeBtnAuth.cookie, name: "ArcadeGate" }),
        joinWorld(target, { cookie: denBtnAuth.cookie, name: "DenGate" }),
        joinWorld(target, { cookie: booth6Auth.cookie, name: "HallHost" }),
        joinWorld(target, { cookie: cardsAuth.cookie, name: "CardHost" }),
      ]);
      await Promise.all([
        walkConnection(arcadeBtn, PATHS.arcadeBtn),
        walkConnection(denBtn, PATHS.denBtn),
        walkConnection(booth6, PATHS.hallBooth6),
        walkConnection(cards, PATHS.recCards),
      ]);
      const actors = {
        arcadeBtn: { auth: arcadeBtnAuth, id: arcadeBtn.id, conn: arcadeBtn },
        denBtn: { auth: denBtnAuth, id: denBtn.id, conn: denBtn },
        booth6: { auth: booth6Auth, id: booth6.id, conn: booth6 },
        cards: { auth: cardsAuth, id: cards.id, conn: cards },
      };
      keepAliveTimer = setInterval(() => {
        for (const entry of Object.values(actors)) {
          if (entry.conn?.ws?.ws?.readyState === 1) {
            entry.conn.ws.sendJson({ type: "ping" });
          }
        }
      }, 25000);
      return actors;
    })();
  }
  return suiteActorsPromise;
}

async function sendPlaceOp(conn, reqId, rev, op, extra = {}) {
  conn.ws.sendJson({ type: "place", request: reqId, rev, op, ...extra });
  return conn.ws.nextJson((m) => m.type === "place" && m.request === reqId, 6000);
}

async function sendFriendsOp(conn, reqId, op, extra = {}) {
  conn.ws.sendJson({ type: "friends", request: reqId, op, ...extra });
  return conn.ws.nextJson((m) => m.type === "friends" && m.request === reqId, 6000);
}

async function sendPostcardOp(conn, reqId, op, extra = {}) {
  conn.ws.sendJson({ type: "postcard", request: reqId, op, ...extra });
  return conn.ws.nextJson((m) => m.type === "postcard" && m.request === reqId, 6000);
}

async function sendSafetyOp(conn, reqId, op, extra = {}) {
  conn.ws.sendJson({ type: "safety", request: reqId, op, ...extra });
  return conn.ws.nextJson((m) => m.type === "safety" && m.request === reqId, 6000);
}

onSuiteCleanup(async () => {
  if (keepAliveTimer) {
    clearInterval(keepAliveTimer);
    keepAliveTimer = null;
  }
  if (suiteActorsPromise) {
    try {
      const actors = await suiteActorsPromise;
      for (const entry of Object.values(actors)) {
        entry.conn?.ws?.close(1000, "suite cleanup");
      }
    } catch (err) {
      console.error("suite actor cleanup error:", err);
    }
    suiteActorsPromise = null;
  }
  if (sharedBrowserPromise) {
    try {
      const b = await sharedBrowserPromise;
      await b.close();
    } catch (err) {
      console.error("browser cleanup error:", err);
    }
    sharedBrowserPromise = null;
  }
  if (sharedTargetPromise) {
    try {
      const t = await sharedTargetPromise;
      await t.dispose();
    } catch (err) {
      console.error("target cleanup error:", err);
    }
    sharedTargetPromise = null;
  }
});

// ---------------- A4-W01: Official singleton official-v1 ----------------

defineSuperCase(
  {
    id: "W01-01",
    feature: "A4-W01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "HTTP upgrade guards on /api/super/world reject non-WS, wrong origin, and ?invite=",
  },
  async (ctx) => {
    const target = await getTarget();
    const plain = await httpFetch(target, "/api/super/world", { method: "GET" });
    ctx.assert.equal(plain.status, 426);
    ctx.assert.match(await plain.text(), /WebSocket required/);

    const badOrigin = await httpFetch(target, "/api/super/world", {
      method: "GET",
      headers: { Upgrade: "websocket", Origin: "https://evil.example" },
    });
    ctx.assert.equal(badOrigin.status, 403);
    ctx.assert.match(await badOrigin.text(), /Wrong origin/);

    const inviteQuery = await httpFetch(target, "/api/super/world?invite=deadbeef", {
      method: "GET",
      headers: { Upgrade: "websocket", Origin: target.origin },
    });
    ctx.assert.equal(inviteQuery.status, 400);
    ctx.assert.match(await inviteQuery.text(), /private hello/i);

    ctx.assertOracle(
      "ORA-ACCESS-ACL",
      { authorized: false, status: badOrigin.status },
      "Cross-origin WS upgrade must be denied with 403",
    );
  },
);

defineSuperCase(
  {
    id: "W01-02",
    feature: "A4-W01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH", "ORA-ACCESS-ACL"],
    title: "Guest joins official-v1 singleton and receives welcome snapshot at Reception spawn",
  },
  async (ctx) => {
    const target = await getTarget();
    const guest = await joinWorld(target, { name: "GuestOne" });
    try {
      ctx.assert.match(guest.id, /^g-[a-f0-9]{32}$/);
      ctx.assert.equal(guest.welcome.player.x, SPAWN.x);
      ctx.assert.equal(guest.welcome.player.y, SPAWN.y);
      ctx.assert.equal(guest.welcome.n, 0);
      ctx.assert.equal(guest.welcome.place, undefined);
      ctx.assert.equal(typeof guest.welcome.state, "object");
      ctx.assert.equal(Array.isArray(guest.welcome.people), true);
      ctx.assert.equal(Array.isArray(guest.welcome.blocks), true);

      const guest2 = await joinWorld(target, { name: "GuestTwo" });
      try {
        ctx.assertOracle(
          "ORA-WORLD-AUTH",
          {
            clientStates: [
              { place: guest.welcome.place ?? null, spawnX: guest.welcome.player.x, spawnY: guest.welcome.player.y },
              { place: guest2.welcome.place ?? null, spawnX: guest2.welcome.player.x, spawnY: guest2.welcome.player.y },
            ],
          },
          "Both guests should join official singleton at identical spawn",
        );
        ctx.assertOracle(
          "ORA-ACCESS-ACL",
          { npcs: guest2.welcome.people.filter((p) => !/^[ug]-[a-f0-9]{32}$/.test(p.id)) },
          "No NPCs allowed in official-v1 welcome roster",
        );
      } finally {
        guest2.ws.close();
      }
    } finally {
      guest.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W01-03",
    feature: "A4-W01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Signed-in Launchpad identity maps stably across reconnect and replaces duplicate window (4001)",
  },
  async (ctx) => {
    const target = await getTarget();
    const auth = await signInLaunchpad(target);
    const w1 = await joinWorld(target, { cookie: auth.cookie, name: "FirstWin" });
    ctx.assert.match(w1.id, /^u-[a-f0-9]{32}$/);
    const w2 = await joinWorld(target, { cookie: auth.cookie, name: "SecondWin" });
    try {
      const closed = await w1.ws.waitForClose(5000);
      ctx.assert.equal(closed.code, 4001);
      ctx.assert.equal(w2.id, w1.id);
      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        {
          reconnected: true,
          expectedState: { id: w1.id, x: w1.pos.x, y: w1.pos.y },
          restoredState: { id: w2.id, x: w2.pos.x, y: w2.pos.y },
        },
        "Reconnecting same Launchpad account preserves actor ID and position",
      );
    } finally {
      w2.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W01-04",
    feature: "A4-W01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Shared fixture edit persists across disconnect and reconnect with converging peer state",
  },
  async (ctx) => {
    const target = await getTarget();
    const { cards } = await getParkedActors();
    const observer = await joinWorld(target, { name: "CardObs" });
    try {
      const deck = Array.from({ length: 52 }, (_, i) => (i * 7 + 3) % 52);
      const rev = observer.welcome.state.cards?.rev ?? 0;
      cards.conn.ws.sendJson({ type: "edit", key: "cards", rev, value: { index: 4, deck } });
      const obsEdit = await observer.ws.nextJson((m) => m.type === "edit" && m.key === "cards" && !m.error, 6000);
      ctx.assert.equal(obsEdit.rev, rev + 1);
      ctx.assert.equal(obsEdit.value.index, 4);

      observer.ws.close();
      await observer.ws.waitForClose(4000);

      const rejoined = await joinWorld(target, { name: "CardObs2" });
      try {
        ctx.assert.equal(rejoined.welcome.state.cards.rev, rev + 1);
        ctx.assert.deepEqual(rejoined.welcome.state.cards.value, { index: 4, deck });
        ctx.assertOracle(
          "ORA-WORLD-AUTH",
          {
            reconnected: true,
            expectedState: { rev: rev + 1, value: { index: 4, deck } },
            restoredState: rejoined.welcome.state.cards,
          },
          "Shared cards fixture state must survive reconnect verbatim",
        );
      } finally {
        rejoined.ws.close();
      }
    } finally {
      observer.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W01-05",
    feature: "A4-W01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Stale-revision fixture edit is rejected without overwriting authoritative state",
  },
  async (ctx) => {
    const target = await getTarget();
    const { cards } = await getParkedActors();
    const cur = await joinWorld(target, { name: "RevCheck" });
    try {
      const deck = Array.from({ length: 52 }, (_, i) => i);
      const currentRev = cur.welcome.state.cards?.rev ?? 0;
      if (currentRev === 0) {
        cards.conn.ws.sendJson({ type: "edit", key: "cards", rev: 0, value: { index: 1, deck } });
        await cur.ws.nextJson((m) => m.type === "edit" && m.key === "cards" && !m.error, 6000);
      }
      const before = cur.welcome.state.cards?.rev ?? 1;
      cards.conn.ws.sendJson({ type: "edit", key: "cards", rev: before - 1, value: { index: 9, deck } });
      const err = await cards.conn.ws.nextJson((m) => m.type === "edit" && m.key === "cards" && Boolean(m.error), 6000);
      ctx.assert.equal(err.error, "Changed by another player");
      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        { staleRev: true, rejected: Boolean(err.error), conflictError: err.error },
        "Stale revision edit must return conflict error",
      );
    } finally {
      cur.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W01-06",
    feature: "A4-W01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Anchor coordinates and monotonic chat seq persist across disconnect and reconnect",
  },
  async (ctx) => {
    const target = await getTarget();
    const { auth, actorId, conn } = await createSignedInActor(target, "AnchorUser");
    await walkConnection(conn, [SPAWN, { x: -550, y: 3120 }]);
    const msg1 = `anchor-one-${crypto.randomUUID().slice(0, 8)}`;
    conn.ws.sendJson({ type: "chat", text: msg1 });
    const echo1 = await conn.ws.nextJson((m) => m.type === "chat" && m.text === msg1, 6000);
    const savedPos = { ...conn.pos };
    const savedN = conn.n;
    conn.ws.close();
    await conn.ws.waitForClose(4000);

    const reconn = await joinWorld(target, { cookie: auth.cookie, name: "AnchorUser" });
    try {
      ctx.assert.equal(reconn.id, actorId);
      ctx.assert.equal(reconn.pos.x, savedPos.x);
      ctx.assert.equal(reconn.pos.y, savedPos.y);
      ctx.assert.equal(reconn.n, savedN);
      await sleep(950);
      const msg2 = `anchor-two-${crypto.randomUUID().slice(0, 8)}`;
      reconn.ws.sendJson({ type: "chat", text: msg2 });
      const echo2 = await reconn.ws.nextJson((m) => m.type === "chat" && m.text === msg2, 6000);
      ctx.assert.equal(echo2.seq > echo1.seq, true);
      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        {
          reconnected: true,
          expectedState: { x: savedPos.x, y: savedPos.y, n: savedN },
          restoredState: { x: reconn.pos.x, y: reconn.pos.y, n: reconn.n },
        },
        "Player anchor must persist across reconnect",
      );
    } finally {
      reconn.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W01-07",
    feature: "A4-W01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT"],
    title: "Client-forged role, badge, and syncState fields are stripped on hi and pose",
  },
  async (ctx) => {
    const target = await getTarget();
    const peer = await joinWorld(target, { name: "RoleObs" });
    const forger = await joinWorld(target, {
      name: "Forger",
      role: "admin",
      badge: { id: "arcade_champion", verified: true, title: "Fake" },
    });
    try {
      const joined = await peer.ws.nextJson((m) => m.type === "pose" && m.player.id === forger.id, 6000);
      ctx.assert.equal(joined.player.role, undefined);
      ctx.assert.equal(joined.player.badge, undefined);
      ctx.assert.equal(joined.player.syncState, undefined);
      ctx.assert.equal(forger.welcome.player.role, undefined);
      ctx.assert.equal(forger.welcome.player.badge, undefined);

      forger.ws.sendJson({
        type: "pose",
        name: "Forger",
        role: "bartender",
        badge: { id: "arcade_champion", verified: true },
        syncState: "offline-authored*",
        points: [],
      });
      const updated = await peer.ws.nextJson((m) => m.type === "pose" && m.player.id === forger.id, 6000);
      ctx.assert.equal(updated.player.role, undefined);
      ctx.assert.equal(updated.player.badge, undefined);
      ctx.assert.equal(updated.player.syncState, undefined);
      ctx.assertOracle(
        "ORA-AVATAR-CHAT",
        { forgedAchievement: true, accepted: updated.player.badge !== undefined },
        "Forged badge must never be accepted into presence",
      );
    } finally {
      forger.ws.close();
      peer.ws.close();
    }
  },
);

// ---------------- A4-W02: Custom places ----------------

defineSuperCase(
  {
    id: "W02-01",
    feature: "A4-W02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Custom ?place= upgrade rejects guests, invalid owner IDs, and duplicate place params",
  },
  async (ctx) => {
    const target = await getTarget();
    const fakeOwner = "u-" + "a".repeat(32);
    const guestRes = await httpFetch(target, `/api/super/world?place=${fakeOwner}`, {
      headers: { Upgrade: "websocket", Origin: target.origin },
    });
    ctx.assert.equal(guestRes.status, 403);

    const auth = await signInLaunchpad(target);
    const badRes = await httpFetch(target, "/api/super/world?place=not-a-valid-owner", {
      headers: { Upgrade: "websocket", Origin: target.origin, Cookie: auth.cookie },
    });
    ctx.assert.equal(badRes.status, 403);

    const dupRes = await httpFetch(target, `/api/super/world?place=${fakeOwner}&place=${fakeOwner}`, {
      headers: { Upgrade: "websocket", Origin: target.origin, Cookie: auth.cookie },
    });
    ctx.assert.equal(dupRes.status, 403);

    ctx.assertOracle(
      "ORA-ACCESS-ACL",
      { authorized: false, status: guestRes.status },
      "Unauthenticated ?place= upgrade must return 403",
    );
  },
);

defineSuperCase(
  {
    id: "W02-02",
    feature: "A4-W02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH", "ORA-ACCESS-ACL"],
    title: "Owner creates named custom place and configures public/allow/block lists",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await createSignedInActor(target, "PlaceOwner");
    const friend = await createSignedInActor(target, "AllowedPeer");
    const blocked = await createSignedInActor(target, "BlockedPeer");
    owner.conn.ws.close();
    friend.conn.ws.close();
    blocked.conn.ws.close();

    const roomOwner = await joinWorld(target, {
      cookie: owner.auth.cookie,
      place: owner.actorId,
      expected: owner.actorId,
      name: "PlaceOwner",
    });
    try {
      ctx.assert.equal(roomOwner.welcome.place.owner, owner.actorId);
      ctx.assert.equal(roomOwner.welcome.place.public, false);
      const res = await sendPlaceOp(roomOwner, 1, roomOwner.welcome.place.rev, "configure", {
        name: "Twilight Lounge",
        public: false,
        allow: [friend.actorId],
        block: [blocked.actorId],
      });
      ctx.assert.equal(res.error, undefined);
      ctx.assert.equal(res.place.name, "Twilight Lounge");
      ctx.assert.deepEqual(res.place.allow, [friend.actorId]);
      ctx.assert.deepEqual(res.place.block, [blocked.actorId]);
      ctx.assert.equal(res.place.rev, 1);

      const initialNpcs = roomOwner.welcome.people.filter((p) => !/^[ug]-[a-f0-9]{32}$/.test(p.id));
      roomOwner.ws.close();
      await roomOwner.ws.waitForClose(4000);
      const ownerRejoin = await joinWorld(target, {
        cookie: owner.auth.cookie,
        place: owner.actorId,
        expected: owner.actorId,
        name: "PlaceOwner",
      });
      try {
        ctx.assertOracle(
          "ORA-WORLD-AUTH",
          {
            reconnected: true,
            expectedState: {
              name: res.place.name,
              rev: res.place.rev,
              allow: res.place.allow,
              block: res.place.block,
            },
            restoredState: {
              name: ownerRejoin.welcome.place.name,
              rev: ownerRejoin.welcome.place.rev,
              allow: ownerRejoin.welcome.place.allow,
              block: ownerRejoin.welcome.place.block,
            },
          },
          "Owner configure must advance rev and persist policy across reconnect",
        );
        ctx.assertOracle(
          "ORA-ACCESS-ACL",
          { npcs: [...initialNpcs, ...ownerRejoin.welcome.people.filter((p) => !/^[ug]-[a-f0-9]{32}$/.test(p.id))] },
          "Newly created custom place must contain zero NPCs",
        );
      } finally {
        ownerRejoin.ws.close();
      }
    } finally {
      roomOwner.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W02-03",
    feature: "A4-W02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Unlisted user denied not_listed; allowlisted peer enters without seeing owner-private lists",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await createSignedInActor(target, "AclOwner");
    const allowee = await createSignedInActor(target, "AclAllow");
    const stranger = await createSignedInActor(target, "AclStranger");
    owner.conn.ws.close();
    allowee.conn.ws.close();
    stranger.conn.ws.close();

    const roomOwner = await joinWorld(target, {
      cookie: owner.auth.cookie,
      place: owner.actorId,
      expected: owner.actorId,
      name: "AclOwner",
    });
    try {
      const cfg = await sendPlaceOp(roomOwner, 1, 0, "configure", {
        name: "Private Study",
        public: false,
        allow: [allowee.actorId],
        block: [],
      });
      ctx.assert.equal(cfg.place.rev, 1);

      const deniedRes = await joinWorld(target, {
        cookie: stranger.auth.cookie,
        place: owner.actorId,
        expected: stranger.actorId,
        reasons: true,
        expectDenied: true,
      });
      ctx.assert.equal(deniedRes.denied.reason, "not_listed");
      ctx.assert.equal(deniedRes.closed.code, 4004);

      const member = await joinWorld(target, {
        cookie: allowee.auth.cookie,
        place: owner.actorId,
        expected: allowee.actorId,
        name: "AclAllow",
      });
      try {
        ctx.assert.equal(member.welcome.place.name, "Private Study");
        ctx.assert.equal(member.welcome.place.allow, undefined);
        ctx.assert.equal(member.welcome.place.block, undefined);
        ctx.assert.equal(member.welcome.place.invited, undefined);
      } finally {
        member.ws.close();
      }
      ctx.assertOracle(
        "ORA-ACCESS-ACL",
        { authorized: false, admitted: deniedRes.ws.frames.some((f) => f.json?.type === "welcome") },
        "Unlisted visitor must be explicitly denied",
      );
    } finally {
      roomOwner.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W02-04",
    feature: "A4-W02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL", "ORA-WORLD-AUTH"],
    title: "Non-owner place mutations rejected with Owner only; stale rev rejected",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await createSignedInActor(target, "AuthOwner");
    const guest = await createSignedInActor(target, "AuthGuest");
    owner.conn.ws.close();
    guest.conn.ws.close();

    const roomOwner = await joinWorld(target, {
      cookie: owner.auth.cookie,
      place: owner.actorId,
      expected: owner.actorId,
      name: "AuthOwner",
    });
    try {
      await sendPlaceOp(roomOwner, 1, 0, "configure", {
        name: "Open Parlor",
        public: true,
        allow: [],
        block: [],
      });
      const member = await joinWorld(target, {
        cookie: guest.auth.cookie,
        place: owner.actorId,
        expected: guest.actorId,
        name: "AuthGuest",
      });
      try {
        const forgedCfg = await sendPlaceOp(member, 1, 1, "configure", {
          name: "Hijacked",
          public: false,
          allow: [],
          block: [],
        });
        ctx.assert.equal(forgedCfg.error, "Owner only.");
        const forgedRot = await sendPlaceOp(member, 2, 1, "rotate");
        ctx.assert.equal(forgedRot.error, "Owner only.");

        const stale = await sendPlaceOp(roomOwner, 2, 0, "rotate");
        ctx.assert.equal(stale.error, "Settings changed. Check the current settings.");

        ctx.assertOracle(
          "ORA-ACCESS-ACL",
          { authorized: false, admitted: forgedCfg.error === undefined || forgedRot.error === undefined },
          "Non-owner cannot mutate place settings",
        );
        ctx.assertOracle(
          "ORA-WORLD-AUTH",
          { staleRev: true, rejected: Boolean(stale.error), conflictError: stale.error },
          "Stale place rev must be rejected",
        );
      } finally {
        member.ws.close();
      }
    } finally {
      roomOwner.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W02-05",
    feature: "A4-W02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "setPassword enforces password_required/password_invalid; clearPassword evicts stale pwEpoch",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await createSignedInActor(target, "PwOwner");
    const visitor = await createSignedInActor(target, "PwVisitor");
    owner.conn.ws.close();
    visitor.conn.ws.close();

    const roomOwner = await joinWorld(target, {
      cookie: owner.auth.cookie,
      place: owner.actorId,
      expected: owner.actorId,
    });
    try {
      const cfg = await sendPlaceOp(roomOwner, 1, 0, "configure", {
        name: "Cipher Room",
        public: true,
        allow: [],
        block: [],
      });
      const setPw = await sendPlaceOp(roomOwner, 2, cfg.place.rev, "setPassword", {
        password: "secret-passphrase",
      });
      ctx.assert.equal(setPw.place.passwordProtected, true);

      const missingPw = await joinWorld(target, {
        cookie: visitor.auth.cookie,
        place: owner.actorId,
        expected: visitor.actorId,
        reasons: true,
        expectDenied: true,
      });
      ctx.assert.equal(missingPw.denied.reason, "password_required");

      const wrongPw = await joinWorld(target, {
        cookie: visitor.auth.cookie,
        place: owner.actorId,
        expected: visitor.actorId,
        password: "wrong-password",
        reasons: true,
        expectDenied: true,
      });
      ctx.assert.equal(wrongPw.denied.reason, "password_invalid");

      const okVisitor = await joinWorld(target, {
        cookie: visitor.auth.cookie,
        place: owner.actorId,
        expected: visitor.actorId,
        password: "secret-passphrase",
      });
      const cleared = await sendPlaceOp(roomOwner, 3, setPw.place.rev, "clearPassword");
      ctx.assert.equal(cleared.place.passwordProtected, undefined);
      const evicted = await okVisitor.ws.waitForClose(5000);
      ctx.assert.equal(evicted.code, 4004);
      ctx.assert.equal(evicted.reason, "password_changed");

      const rejoined = await joinWorld(target, {
        cookie: visitor.auth.cookie,
        place: owner.actorId,
        expected: visitor.actorId,
      });
      rejoined.ws.close();

      ctx.assertOracle(
        "ORA-ACCESS-ACL",
        {
          authorized: false,
          admitted:
            missingPw.ws.frames.some((f) => f.json?.type === "welcome") ||
            wrongPw.ws.frames.some((f) => f.json?.type === "welcome"),
        },
        "Missing or wrong password must be explicitly denied",
      );
    } finally {
      roomOwner.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W02-06",
    feature: "A4-W02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "rotate issues private hello invite; revoke invalidates invite and evicts invitee",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await createSignedInActor(target, "InvOwner");
    const invitee = await createSignedInActor(target, "InvGuest");
    owner.conn.ws.close();
    invitee.conn.ws.close();

    const roomOwner = await joinWorld(target, {
      cookie: owner.auth.cookie,
      place: owner.actorId,
      expected: owner.actorId,
    });
    try {
      const rot = await sendPlaceOp(roomOwner, 1, 0, "rotate");
      ctx.assert.match(rot.invite, /^[a-f0-9]{64}$/);
      ctx.assert.equal(rot.place.invited, true);

      const joined = await joinWorld(target, {
        cookie: invitee.auth.cookie,
        place: owner.actorId,
        expected: invitee.actorId,
        invite: rot.invite,
      });
      ctx.assert.equal(joined.welcome.place.owner, owner.actorId);

      const revRes = await sendPlaceOp(roomOwner, 2, rot.place.rev, "revoke");
      ctx.assert.equal(revRes.place.invited, false);
      const evicted = await joined.ws.waitForClose(5000);
      ctx.assert.equal(evicted.code, 4004);

      const retry = await joinWorld(target, {
        cookie: invitee.auth.cookie,
        place: owner.actorId,
        expected: invitee.actorId,
        invite: rot.invite,
        reasons: true,
        expectDenied: true,
      });
      ctx.assert.equal(retry.denied.reason, "not_listed");
      ctx.assertOracle(
        "ORA-ACCESS-ACL",
        { authorized: false, admitted: retry.ws.frames.some((f) => f.json?.type === "welcome") },
        "Revoked invite must not admit visitor",
      );
    } finally {
      roomOwner.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W02-07",
    feature: "A4-W02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "block overrides both allow list and valid private invite",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await createSignedInActor(target, "BlkOwner");
    const targetUser = await createSignedInActor(target, "BlkTarget");
    owner.conn.ws.close();
    targetUser.conn.ws.close();

    const roomOwner = await joinWorld(target, {
      cookie: owner.auth.cookie,
      place: owner.actorId,
      expected: owner.actorId,
    });
    try {
      const clash = await sendPlaceOp(roomOwner, 1, 0, "configure", {
        name: "Conflict",
        public: true,
        allow: [targetUser.actorId],
        block: [targetUser.actorId],
      });
      ctx.assert.equal(clash.error, "Invalid settings.");

      const cfg = await sendPlaceOp(roomOwner, 2, 0, "configure", {
        name: "Guarded",
        public: true,
        allow: [],
        block: [targetUser.actorId],
      });
      const rot = await sendPlaceOp(roomOwner, 3, cfg.place.rev, "rotate");
      const denied = await joinWorld(target, {
        cookie: targetUser.auth.cookie,
        place: owner.actorId,
        expected: targetUser.actorId,
        invite: rot.invite,
        reasons: true,
        expectDenied: true,
      });
      ctx.assert.equal(denied.denied.reason, "blocked");
      ctx.assertOracle(
        "ORA-ACCESS-ACL",
        { blockOverridesAllow: true, admitted: denied.ws.frames.some((f) => f.json?.type === "welcome") },
        "Blocked user must be denied even with public room and valid invite",
      );
    } finally {
      roomOwner.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W02-08",
    feature: "A4-W02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "deactivate closes room (place_inactive) and restore reopens access",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await createSignedInActor(target, "DeactOwner");
    const peer = await createSignedInActor(target, "DeactPeer");
    owner.conn.ws.close();
    peer.conn.ws.close();

    const roomOwner = await joinWorld(target, {
      cookie: owner.auth.cookie,
      place: owner.actorId,
      expected: owner.actorId,
    });
    try {
      const cfg = await sendPlaceOp(roomOwner, 1, 0, "configure", {
        name: "Temp Closed",
        public: true,
        allow: [],
        block: [],
      });
      const visitor = await joinWorld(target, {
        cookie: peer.auth.cookie,
        place: owner.actorId,
        expected: peer.actorId,
      });
      const deact = await sendPlaceOp(roomOwner, 2, cfg.place.rev, "deactivate");
      ctx.assert.equal(deact.place.status, "inactive");
      const evicted = await visitor.ws.waitForClose(5000);
      ctx.assert.equal(evicted.reason, "place_inactive");

      const denied = await joinWorld(target, {
        cookie: peer.auth.cookie,
        place: owner.actorId,
        expected: peer.actorId,
        reasons: true,
        expectDenied: true,
      });
      ctx.assert.equal(denied.denied.reason, "place_inactive");

      const rest = await sendPlaceOp(roomOwner, 3, deact.place.rev, "restore");
      ctx.assert.equal(rest.place.status, undefined);
      ctx.assert.equal(rest.place.public, false);
      const privateAfterRestore = await joinWorld(target, {
        cookie: peer.auth.cookie,
        place: owner.actorId,
        expected: peer.actorId,
        reasons: true,
        expectDenied: true,
      });
      ctx.assert.equal(privateAfterRestore.denied.reason, "not_listed");
      await sendPlaceOp(roomOwner, 4, rest.place.rev, "configure", {
        name: "Temp Closed",
        public: true,
        allow: [],
        block: [],
      });
      const back = await joinWorld(target, {
        cookie: peer.auth.cookie,
        place: owner.actorId,
        expected: peer.actorId,
      });
      back.ws.close();
      ctx.assertOracle(
        "ORA-ACCESS-ACL",
        { authorized: false, admitted: denied.ws.frames.some((f) => f.json?.type === "welcome") },
        "Deactivated room must deny non-owner re-entry",
      );
    } finally {
      roomOwner.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W02-09",
    feature: "A4-W02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "delete tombstones room (evicts visitor, blocks HTTP route) and restore recovers it",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await createSignedInActor(target, "DelOwner");
    const peer = await createSignedInActor(target, "DelPeer");
    owner.conn.ws.close();
    peer.conn.ws.close();

    const roomOwner = await joinWorld(target, {
      cookie: owner.auth.cookie,
      place: owner.actorId,
      expected: owner.actorId,
    });
    try {
      const cfg = await sendPlaceOp(roomOwner, 1, 0, "configure", {
        name: "Doomed Room",
        public: true,
        allow: [],
        block: [],
      });
      const visitor = await joinWorld(target, {
        cookie: peer.auth.cookie,
        place: owner.actorId,
        expected: peer.actorId,
      });
      const del = await sendPlaceOp(roomOwner, 2, cfg.place.rev, "delete");
      ctx.assert.equal(del.place.status, "deleted");
      ctx.assert.equal(del.place.public, false);
      const evicted = await visitor.ws.waitForClose(5000);
      ctx.assert.equal(evicted.reason, "place_deleted");

      const blockedHttp = await httpFetch(target, `/api/super/world?place=${owner.actorId}`, {
        headers: { Upgrade: "websocket", Origin: target.origin, Cookie: peer.auth.cookie },
      });
      ctx.assert.equal(blockedHttp.status, 403);

      const rest = await sendPlaceOp(roomOwner, 3, del.place.rev, "restore");
      ctx.assert.equal(rest.place.status, undefined);
      ctx.assert.equal(rest.place.rev, del.place.rev + 1);
      ctx.assertOracle(
        "ORA-ACCESS-ACL",
        { authorized: false, status: blockedHttp.status },
        "Deleted room must reject visitor HTTP upgrade with 403",
      );
    } finally {
      roomOwner.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W02-10",
    feature: "A4-W02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "minCoins and requiredTitles gates deny visitors without server-granted entitlements",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await createSignedInActor(target, "GateOwner");
    const peer = await createSignedInActor(target, "GatePeer");
    owner.conn.ws.close();
    peer.conn.ws.close();

    const roomOwner = await joinWorld(target, {
      cookie: owner.auth.cookie,
      place: owner.actorId,
      expected: owner.actorId,
    });
    try {
      const coinCfg = await sendPlaceOp(roomOwner, 1, 0, "configure", {
        name: "Coin Club",
        public: true,
        allow: [],
        block: [],
        minCoins: 50,
      });
      ctx.assert.equal(coinCfg.place.minCoins, 50);
      const coinDenied = await joinWorld(target, {
        cookie: peer.auth.cookie,
        place: owner.actorId,
        expected: peer.actorId,
        reasons: true,
        expectDenied: true,
      });
      ctx.assert.equal(coinDenied.denied.reason, "coins_required");

      const titleCfg = await sendPlaceOp(roomOwner, 2, coinCfg.place.rev, "configure", {
        name: "Title Club",
        public: true,
        allow: [],
        block: [],
        minCoins: 0,
        requiredTitles: ["Founding Member"],
      });
      ctx.assert.deepEqual(titleCfg.place.requiredTitles, ["Founding Member"]);
      const titleDenied = await joinWorld(target, {
        cookie: peer.auth.cookie,
        place: owner.actorId,
        expected: peer.actorId,
        reasons: true,
        expectDenied: true,
      });
      ctx.assert.equal(titleDenied.denied.reason, "title_required");

      ctx.assertOracle(
        "ORA-ACCESS-ACL",
        {
          authorized: false,
          admitted:
            coinDenied.ws.frames.some((f) => f.json?.type === "welcome") ||
            titleDenied.ws.frames.some((f) => f.json?.type === "welcome"),
        },
        "Coin and title gates must deny unentitled peers",
      );
    } finally {
      roomOwner.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W02-11",
    feature: "A4-W02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "requiredAchievements gate denies peer before earning reception_greeter, admits after",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await createSignedInActor(target, "AchGateOwner");
    const peer = await createSignedInActor(target, "AchGatePeer");
    owner.conn.ws.close();

    const roomOwner = await joinWorld(target, {
      cookie: owner.auth.cookie,
      place: owner.actorId,
      expected: owner.actorId,
    });
    try {
      const cfg = await sendPlaceOp(roomOwner, 1, 0, "configure", {
        name: "Greeters Hall",
        public: true,
        allow: [],
        block: [],
        requiredAchievements: ["reception_greeter"],
      });
      ctx.assert.deepEqual(cfg.place.requiredAchievements, ["reception_greeter"]);

      const denied = await joinWorld(target, {
        cookie: peer.auth.cookie,
        place: owner.actorId,
        expected: peer.actorId,
        reasons: true,
        expectDenied: true,
      });
      ctx.assert.equal(denied.denied.reason, "achievement_required");

      // Earn reception_greeter genuinely by chatting in Reception on official-v1.
      const greetText = `hello-greeter-${crypto.randomUUID().slice(0, 8)}`;
      peer.conn.ws.sendJson({ type: "chat", text: greetText });
      await peer.conn.ws.nextJson((m) => m.type === "chat" && m.text === greetText, 6000);
      peer.conn.ws.close();

      const admitted = await joinWorld(target, {
        cookie: peer.auth.cookie,
        place: owner.actorId,
        expected: peer.actorId,
      });
      try {
        ctx.assert.equal(admitted.welcome.place.name, "Greeters Hall");
      } finally {
        admitted.ws.close();
      }
      ctx.assertOracle(
        "ORA-ACCESS-ACL",
        { authorized: false, admitted: denied.ws.frames.some((f) => f.json?.type === "welcome") },
        "Visitor lacking required achievement must be denied before earning it",
      );
    } finally {
      peer.conn.ws.close();
      roomOwner.ws.close();
    }
  },
);

// ---------------- A4-W03: Friends & petnames ----------------

defineSuperCase(
  {
    id: "W03-01",
    feature: "A4-W03",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "friends request/accept/list require signed-in account and establish mutual friendship",
  },
  async (ctx) => {
    const target = await getTarget();
    const guest = await joinWorld(target, { name: "GuestFriend" });
    const a = await createSignedInActor(target, "FriendA");
    const b = await createSignedInActor(target, "FriendB");
    try {
      const guestErr = await sendFriendsOp(guest, 1, "list");
      ctx.assert.equal(guestErr.error, "Sign in to manage friends.");

      const req = await sendFriendsOp(a.conn, 1, "request", { peer: b.actorId });
      ctx.assert.equal(req.state, "requested");
      const listA1 = await sendFriendsOp(a.conn, 2, "list");
      ctx.assert.equal(listA1.items.some((it) => it.peer === b.actorId && it.state === "requested"), true);

      const acc = await sendFriendsOp(b.conn, 1, "accept", { peer: a.actorId });
      ctx.assert.equal(acc.state, "accepted");
      const listA2 = await sendFriendsOp(a.conn, 3, "list");
      ctx.assert.equal(listA2.items.some((it) => it.peer === b.actorId && it.state === "accepted"), true);
      const listB2 = await sendFriendsOp(b.conn, 2, "list");
      ctx.assert.equal(listB2.items.some((it) => it.peer === a.actorId && it.state === "accepted"), true);

      ctx.assertOracle(
        "ORA-ACCESS-ACL",
        { authorized: false, admitted: guestErr.error === undefined },
        "Guest must be denied friends management",
      );
    } finally {
      guest.ws.close();
      a.conn.ws.close();
      b.conn.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W03-02",
    feature: "A4-W03",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Petnames stay owner-private across set/list/export/import JSONL round-trip",
  },
  async (ctx) => {
    const target = await getTarget();
    const a = await createSignedInActor(target, "PetA");
    const b = await createSignedInActor(target, "PetB");
    try {
      const secretPet = "NightOwl42";
      const setRes = await sendFriendsOp(a.conn, 1, "set_petname", { peer: b.actorId, pet: secretPet });
      ctx.assert.equal(setRes.pet, secretPet);
      const listA = await sendFriendsOp(a.conn, 2, "list_petnames");
      ctx.assert.equal(listA.items.some((x) => x.peer === b.actorId && x.pet === secretPet), true);
      const listB = await sendFriendsOp(b.conn, 1, "list_petnames");
      ctx.assert.equal(listB.items.length, 0);

      const exported = await sendFriendsOp(a.conn, 3, "export_petnames");
      ctx.assert.equal(exported.count, 1);
      ctx.assert.match(exported.jsonl, /NightOwl42/);

      const clearRes = await sendFriendsOp(a.conn, 4, "set_petname", { peer: b.actorId, pet: "" });
      ctx.assert.equal(clearRes.pet, "");
      const impBad = await sendFriendsOp(b.conn, 2, "import_petnames", { jsonl: exported.jsonl });
      ctx.assert.equal(impBad.error, "Owner mismatch.");
      const impOk = await sendFriendsOp(a.conn, 5, "import_petnames", { jsonl: exported.jsonl });
      ctx.assert.equal(impOk.imported, 1);

      ctx.assertOracle(
        "ORA-ACCESS-ACL",
        { privateDrafts: [secretPet], exportedLogs: listB },
        "Owner-private petnames must never leak to peer list",
      );
    } finally {
      a.conn.ws.close();
      b.conn.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W03-03",
    feature: "A4-W03",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "groupId='friends' place gates on live mutual friendship and evicts immediately on revoke",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await createSignedInActor(target, "GrpOwner");
    const pal = await createSignedInActor(target, "GrpPal");
    const stranger = await createSignedInActor(target, "GrpStranger");
    stranger.conn.ws.close();

    const roomOwner = await joinWorld(target, {
      cookie: owner.auth.cookie,
      place: owner.actorId,
      expected: owner.actorId,
    });
    try {
      const cfg = await sendPlaceOp(roomOwner, 1, 0, "configure", {
        name: "Friends Loft",
        public: false,
        allow: [],
        block: [],
        groupId: "friends",
      });
      ctx.assert.equal(cfg.place.groupId, "friends");

      const denied = await joinWorld(target, {
        cookie: stranger.auth.cookie,
        place: owner.actorId,
        expected: stranger.actorId,
        reasons: true,
        expectDenied: true,
      });
      ctx.assert.equal(denied.denied.reason, "group_required");

      await sendFriendsOp(owner.conn, 1, "request", { peer: pal.actorId });
      await sendFriendsOp(pal.conn, 1, "accept", { peer: owner.actorId });

      const palRoom = await joinWorld(target, {
        cookie: pal.auth.cookie,
        place: owner.actorId,
        expected: pal.actorId,
      });
      ctx.assert.equal(palRoom.welcome.place.name, "Friends Loft");

      await sendFriendsOp(owner.conn, 2, "revoke", { peer: pal.actorId });
      // Trigger a place re-evaluation while friend edge is gone.
      await sendPlaceOp(roomOwner, 2, cfg.place.rev, "configure", {
        name: "Friends Loft v2",
        public: false,
        allow: [],
        block: [],
        groupId: "friends",
      });
      const evicted = await palRoom.ws.waitForClose(5000);
      ctx.assert.equal(evicted.code, 4004);

      ctx.assertOracle(
        "ORA-ACCESS-ACL",
        { authorized: false, admitted: denied.ws.frames.some((f) => f.json?.type === "welcome") },
        "Non-friend must be denied groupId=friends place",
      );
    } finally {
      owner.conn.ws.close();
      pal.conn.ws.close();
      roomOwner.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W03-04",
    feature: "A4-W03",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "friends rejects self-friend, invalid petname chars, and malformed JSONL atomically",
  },
  async (ctx) => {
    const target = await getTarget();
    const a = await createSignedInActor(target, "ValFriend");
    const b = await createSignedInActor(target, "ValPeer");
    try {
      const selfReq = await sendFriendsOp(a.conn, 1, "request", { peer: a.actorId });
      ctx.assert.equal(selfReq.error, "Invalid friend ID.");
      const badPet = await sendFriendsOp(a.conn, 2, "set_petname", { peer: b.actorId, pet: "bad\u202ename" });
      ctx.assert.equal(badPet.error, "Invalid petname.");
      const badJsonl = await sendFriendsOp(a.conn, 3, "import_petnames", {
        jsonl: `${JSON.stringify({ owner: a.actorId, peer: b.actorId, pet: "GoodOne" })}\n{broken`,
      });
      ctx.assert.equal(badJsonl.error, "Malformed JSONL line.");
      const check = await sendFriendsOp(a.conn, 4, "list_petnames");
      ctx.assert.equal(check.items.length, 0);
      ctx.assertOracle(
        "ORA-ACCESS-ACL",
        {
          authorized: false,
          admitted: selfReq.error === undefined || badPet.error === undefined || badJsonl.error === undefined,
        },
        "Invalid friends requests must fail without mutating state",
      );
    } finally {
      a.conn.ws.close();
      b.conn.ws.close();
    }
  },
);

// ---------------- A4-W04: Convergence, interest AOI, batching ----------------

defineSuperCase(
  {
    id: "W04-01",
    feature: "A4-W04",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Two live WS clients converge on validated movement; speed-hack triggers recover",
  },
  async (ctx) => {
    const target = await getTarget();
    const a = await joinWorld(target, { name: "MoverA" });
    const b = await joinWorld(target, { name: "MoverB" });
    try {
      const dest = { x: -550, y: 3060 };
      const { points } = buildTrace([a.pos, dest], a.n);
      a.ws.sendJson({ type: "pose", name: "MoverA", face: -1, moving: true, points });
      const ack = await a.ws.nextJson((m) => m.type === "ack" && m.n === points.at(-1).n, 6000);
      const seen = await b.ws.nextJson((m) => m.type === "pose" && m.player.id === a.id && m.player.y === dest.y, 6000);
      ctx.assert.equal(seen.player.face, -1);
      ctx.assert.equal(seen.player.moving, true);
      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        {
          clientStates: [
            { x: ack.x, y: ack.y },
            { x: seen.player.x, y: seen.player.y },
          ],
        },
        "Peer B must converge to server-acknowledged pose of A",
      );

      a.ws.sendJson({
        type: "pose",
        name: "MoverA",
        points: [{ x: 2500, y: 5000, n: ack.n + 1, ms: 50 }],
      });
      const rec = await a.ws.nextJson("recover", 6000);
      ctx.assert.equal(rec.x, ack.x);
      ctx.assert.equal(rec.y, ack.y);
      ctx.assert.equal(rec.n, ack.n);
    } finally {
      a.ws.close();
      b.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W04-02",
    feature: "A4-W04",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "hi.batch=1 and hi.syncState=1 negotiate poses batch envelope and live syncState",
  },
  async (ctx) => {
    const target = await getTarget();
    const watchers = await Promise.all([
      joinWorld(target, { name: "BatchObs", batch: true, syncState: true }),
      joinWorld(target, { name: "BatchM1" }),
      joinWorld(target, { name: "BatchM2" }),
      joinWorld(target, { name: "BatchM3" }),
      joinWorld(target, { name: "BatchM4" }),
    ]);
    const [obs, ...movers] = watchers;
    try {
      ctx.assert.equal(obs.welcome.player.syncState, "live");
      await Promise.all(
        movers.map((m, idx) =>
          m.ws.sendJson({
            type: "pose",
            name: m.welcome.player.name,
            points: [{ x: m.pos.x + (idx + 1) * 10, y: m.pos.y, n: m.n + 1, ms: 100 }],
          }),
        ),
      );
      const batchFrame = await obs.ws.nextJson("poses", 6000);
      ctx.assert.equal(Array.isArray(batchFrame.players), true);
      ctx.assert.equal(batchFrame.players.length >= 1, true);
      ctx.assert.equal(batchFrame.players[0].syncState, "live");
      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        { clientStates: [{ syncState: obs.welcome.player.syncState }, { syncState: batchFrame.players[0].syncState }] },
        "syncState negotiation must agree between welcome and poses frames",
      );
    } finally {
      for (const w of watchers) w.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W04-03",
    feature: "A4-W04",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "subscribe rooms filter isolates Arcade from Reception; invalid interest rejected; null clears",
  },
  async (ctx) => {
    const target = await getTarget();
    const obs = await joinWorld(target, { name: "SubRooms" });
    const rec = await joinWorld(target, { name: "SubRecSpeaker" });
    try {
      obs.ws.sendJson({ type: "subscribe", interest: { rooms: ["FakeRoom"] } });
      const bad = await obs.ws.nextJson("subscribed", 6000);
      ctx.assert.equal(bad.error, "Invalid interest");

      obs.ws.sendJson({ type: "subscribe", interest: { rooms: ["Arcade"] } });
      const subOk = await obs.ws.nextJson("subscribed", 6000);
      ctx.assert.deepEqual(subOk.interest.rooms, ["Arcade"]);

      const filteredMsg = `filtered-rec-${crypto.randomUUID().slice(0, 8)}`;
      rec.ws.sendJson({ type: "chat", text: filteredMsg });
      await rec.ws.nextJson((m) => m.type === "chat" && m.text === filteredMsg, 6000);

      // Flush through ping and confirm Reception chat did NOT arrive while subscribed to Arcade.
      obs.ws.sendJson({ type: "ping" });
      await obs.ws.nextJson("pong", 6000);
      const leaked = obs.ws.frames.some((f) => f.json?.type === "chat" && f.json?.text === filteredMsg);
      ctx.assert.equal(leaked, false);

      obs.ws.sendJson({ type: "subscribe", interest: null });
      const cleared = await obs.ws.nextJson("subscribed", 6000);
      ctx.assert.equal(cleared.interest, null);

      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        {
          clientStates: [
            { leaked: false, interest: subOk.interest },
            { leaked, interest: { rooms: ["Arcade"] } },
          ],
        },
        "Room interest filter must block cross-room chat delivery",
      );
    } finally {
      obs.ws.close();
      rec.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W04-04",
    feature: "A4-W04",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "subscribe AOI circle and topics=['edit'] filter out chat while delivering matching edits",
  },
  async (ctx) => {
    const target = await getTarget();
    const { cards } = await getParkedActors();
    const obs = await joinWorld(target, { name: "SubEditObs" });
    try {
      obs.ws.sendJson({
        type: "subscribe",
        interest: { topics: ["edit"], aoi: { x: -1130, y: 3120, r: 400 } },
      });
      const sub = await obs.ws.nextJson("subscribed", 6000);
      ctx.assert.deepEqual(sub.interest.topics, ["edit"]);

      const chatMsg = `topic-hidden-${crypto.randomUUID().slice(0, 8)}`;
      cards.conn.ws.sendJson({ type: "chat", text: chatMsg });
      await cards.conn.ws.nextJson((m) => m.type === "chat" && m.text === chatMsg, 6000);

      const deck = Array.from({ length: 52 }, (_, i) => i);
      const rev = obs.welcome.state.cards?.rev ?? 0;
      cards.conn.ws.sendJson({ type: "edit", key: "cards", rev, value: { index: 7, deck } });
      const edit = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "cards" && !m.error, 6000);
      ctx.assert.equal(edit.value.index, 7);
      const leakedChat = obs.ws.frames.some((f) => f.json?.type === "chat" && f.json?.text === chatMsg);
      ctx.assert.equal(leakedChat, false);

      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        {
          clientStates: [
            { leakedChat, editIndex: edit.value.index },
            { leakedChat: false, editIndex: 7 },
          ],
        },
        "AOI + topics=['edit'] must drop chat and deliver matching fixture edit",
      );
    } finally {
      obs.ws.close();
    }
  },
);

// ---------------- A4-W05: Safety, postcards, privacy, rate ----------------

defineSuperCase(
  {
    id: "W05-01",
    feature: "A4-W05",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "safety block stops chat bidirectionally, persists across reconnect, and unblock restores it",
  },
  async (ctx) => {
    const target = await getTarget();
    const a = await createSignedInActor(target, "SafeA");
    const b = await createSignedInActor(target, "SafeB");
    try {
      const blk = await sendSafetyOp(a.conn, 1, "block", { peer: b.actorId });
      ctx.assert.equal(blk.blocks.some((r) => r.peer === b.actorId), true);

      const blockedMsg = `should-hide-${crypto.randomUUID().slice(0, 8)}`;
      b.conn.ws.sendJson({ type: "chat", text: blockedMsg });
      await b.conn.ws.nextJson((m) => m.type === "chat" && m.text === blockedMsg, 6000);
      a.conn.ws.sendJson({ type: "ping" });
      await a.conn.ws.nextJson("pong", 6000);
      ctx.assert.equal(a.conn.ws.frames.some((f) => f.json?.type === "chat" && f.json?.text === blockedMsg), false);

      // Persist across reconnect
      a.conn.ws.close();
      await a.conn.ws.waitForClose(4000);
      const a2 = await joinWorld(target, { cookie: a.auth.cookie, name: "SafeA" });
      try {
        ctx.assert.equal(a2.welcome.blocks.some((r) => r.peer === b.actorId), true);
        const unblk = await sendSafetyOp(a2, 1, "unblock", { peer: b.actorId });
        ctx.assert.equal(unblk.blocks.some((r) => r.peer === b.actorId), false);
        await sleep(950);
        const restoredMsg = `now-visible-${crypto.randomUUID().slice(0, 8)}`;
        b.conn.ws.sendJson({ type: "chat", text: restoredMsg });
        const heard = await a2.ws.nextJson((m) => m.type === "chat" && m.text === restoredMsg, 6000);
        ctx.assert.equal(heard.text, restoredMsg);

        ctx.assertOracle(
          "ORA-ACCESS-ACL",
          {
            blockOverridesAllow: true,
            admitted: a.conn.ws.frames.some((f) => f.json?.type === "chat" && f.json?.text === blockedMsg),
          },
          "Blocked peer chat must stay suppressed until unblocked",
        );
      } finally {
        a2.ws.close();
      }
    } finally {
      a.conn.ws.close();
      b.conn.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W05-02",
    feature: "A4-W05",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "safety report requires signed-in user, stores proof, blocks duplicate and forged/rate-abused reports",
  },
  async (ctx) => {
    const target = await getTarget();
    const guest = await joinWorld(target, { name: "GuestRep" });
    const reporter = await createSignedInActor(target, "Reporter");
    const sender = await createSignedInActor(target, "Sender");
    try {
      const m1 = `rep-msg1-${crypto.randomUUID().slice(0, 8)}`;
      sender.conn.ws.sendJson({ type: "chat", text: m1 });
      const echo = await sender.conn.ws.nextJson((m) => m.type === "chat" && m.text === m1, 6000);

      const guestErr = await sendSafetyOp(guest, 1, "report", { seq: echo.seq, proof: echo.proof, reason: "Spam or scam" });
      ctx.assert.equal(guestErr.error, "Sign in to report a message.");

      const badProof = await sendSafetyOp(reporter.conn, 1, "report", {
        seq: echo.seq,
        proof: "0".repeat(36),
        reason: "Spam or scam",
      });
      ctx.assert.equal(badProof.error, "Message unavailable or expired.");

      const filed = await sendSafetyOp(reporter.conn, 2, "report", {
        seq: echo.seq,
        proof: echo.proof,
        reason: "Spam or scam",
      });
      ctx.assert.equal(filed.filed, true);

      const dup = await sendSafetyOp(reporter.conn, 3, "report", {
        seq: echo.seq,
        proof: echo.proof,
        reason: "Spam or scam",
      });
      ctx.assert.equal(dup.error, "Already reported.");

      await sleep(950);
      const m2 = `rep-msg2-${crypto.randomUUID().slice(0, 8)}`;
      sender.conn.ws.sendJson({ type: "chat", text: m2 });
      const echo2 = await sender.conn.ws.nextJson((m) => m.type === "chat" && m.text === m2, 6000);
      const rateHit = await sendSafetyOp(reporter.conn, 4, "report", {
        seq: echo2.seq,
        proof: echo2.proof,
        reason: "Other",
      });
      ctx.assert.equal(rateHit.error, "Report limit reached. Try again later.");

      ctx.assertOracle(
        "ORA-ACCESS-ACL",
        {
          authorized: false,
          admitted:
            Boolean(guestErr.filed) ||
            Boolean(badProof.filed) ||
            Boolean(dup.filed) ||
            Boolean(rateHit.filed),
        },
        "Guest and duplicate/forged reports must be denied",
      );
    } finally {
      guest.ws.close();
      reporter.conn.ws.close();
      sender.conn.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W05-03",
    feature: "A4-W05",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT"],
    title: "Chat rate limiter emits safety notice on duplicate/rapid spam",
  },
  async (ctx) => {
    const target = await getTarget();
    const spammer = await joinWorld(target, { name: "SpamCheck" });
    try {
      const msg = `rate-notice-${crypto.randomUUID().slice(0, 8)}`;
      spammer.ws.sendJson({ type: "chat", text: msg });
      await spammer.ws.nextJson((m) => m.type === "chat" && m.text === msg, 6000);
      spammer.ws.sendJson({ type: "chat", text: msg });
      const notice = await spammer.ws.nextJson((m) => m.type === "safety" && Boolean(m.notice), 6000);
      ctx.assert.equal(notice.notice, "Chat paused · wait or change the message");
      ctx.assertOracle(
        "ORA-AVATAR-CHAT",
        { sanitizedText: notice.notice },
        "Safety notice must be clean sanitized text",
      );
    } finally {
      spammer.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W05-04",
    feature: "A4-W05",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "postcard mutual allow/send/idempotent nonce/list/delete keeps mail private from third parties",
  },
  async (ctx) => {
    const target = await getTarget();
    const a = await createSignedInActor(target, "MailA");
    const b = await createSignedInActor(target, "MailB");
    const bystander = await joinWorld(target, { name: "MailObserver" });
    try {
      await sendPostcardOp(a.conn, 1, "allow", { peer: b.actorId });
      const oneSided = await sendPostcardOp(a.conn, 2, "send", { peer: b.actorId, body: "One-sided secret" });
      ctx.assert.match(oneSided.error, /Delivery unavailable/);

      await sendPostcardOp(b.conn, 1, "allow", { peer: a.actorId });
      const privateBody = `PRIVATE-CARD-${crypto.randomUUID().slice(0, 8)}`;
      const nonce = `nonce-${crypto.randomUUID().slice(0, 16)}`;
      const sent = await sendPostcardOp(a.conn, 3, "send", {
        peer: b.actorId,
        body: privateBody,
        clientNonce: nonce,
      });
      ctx.assert.equal(typeof sent.receiptId, "string");

      const replay = await sendPostcardOp(a.conn, 4, "send", {
        peer: b.actorId,
        body: privateBody,
        clientNonce: nonce,
      });
      ctx.assert.equal(replay.duplicate, true);
      ctx.assert.equal(replay.receiptId, sent.receiptId);

      const inboxB = await sendPostcardOp(b.conn, 2, "list");
      const card = inboxB.cards.find((c) => c.id === sent.receiptId);
      ctx.assert.equal(card?.body, privateBody);

      const afterDel = await sendPostcardOp(b.conn, 3, "delete", { id: card.id });
      ctx.assert.equal(afterDel.cards.some((c) => c.id === card.id), false);

      bystander.ws.sendJson({ type: "ping" });
      await bystander.ws.nextJson("pong", 6000);
      ctx.assertOracle(
        "ORA-ACCESS-ACL",
        { privateDrafts: [privateBody, "One-sided secret"], exportedLogs: bystander.ws.frames },
        "Postcard bodies must never leak to third-party sockets",
      );
    } finally {
      a.conn.ws.close();
      b.conn.ws.close();
      bystander.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W05-05",
    feature: "A4-W05",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "postcard enforces desk proximity, 10s send cooldown, block override, and link removal",
  },
  async (ctx) => {
    const target = await getTarget();
    const { cards } = await getParkedActors();
    const farErr = await sendPostcardOp(cards.conn, 1, "list");
    ctx.assert.equal(farErr.error, "Visit the reception desk.");

    const a = await createSignedInActor(target, "MailCoolA");
    const b = await createSignedInActor(target, "MailCoolB");
    try {
      await sendPostcardOp(a.conn, 1, "allow", { peer: b.actorId });
      await sendPostcardOp(b.conn, 1, "allow", { peer: a.actorId });
      await sendPostcardOp(a.conn, 2, "send", { peer: b.actorId, body: "First card ok" });
      const coolErr = await sendPostcardOp(a.conn, 3, "send", { peer: b.actorId, body: "Too soon" });
      ctx.assert.equal(coolErr.error, "Wait ten seconds between postcards.");

      await sendPostcardOp(b.conn, 2, "block", { peer: a.actorId });
      const blockedAllow = await sendPostcardOp(b.conn, 3, "allow", { peer: a.actorId });
      ctx.assert.equal(blockedAllow.error, "Unblock this person before allowing mail.");
      const removed = await sendPostcardOp(b.conn, 4, "remove", { peer: a.actorId });
      ctx.assert.equal(removed.links.some((l) => l.peer === a.actorId), false);

      ctx.assertOracle(
        "ORA-ACCESS-ACL",
        { blockOverridesAllow: true, admitted: blockedAllow.error === undefined },
        "Postcard block must override allow",
      );
    } finally {
      a.conn.ws.close();
      b.conn.ws.close();
    }
  },
);

// ---------------- A4-W06: Arcade & Den shutters ----------------

defineSuperCase(
  {
    id: "W06-01",
    feature: "A4-W06",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "arcade shutter refuses close when occupied ('Room in use') and closes cleanly when empty",
  },
  async (ctx) => {
    const target = await getTarget();
    const { arcadeBtn } = await getParkedActors();
    const occupant = await joinWorld(target, { name: "ArcadeOcc" });
    try {
      await walkConnection(occupant, PATHS.arcadeInside);
      arcadeBtn.conn.ws.sendJson({ type: "subscribe", interest: { rooms: ["Arcade"] } });
      const occSub = await arcadeBtn.conn.ws.nextJson("subscribed", 6000);
      const lineupBefore = occupant.welcome.state.arcadeLineup?.rev ?? 0;
      const rev0 = occupant.welcome.state.arcade?.rev ?? 0;
      arcadeBtn.conn.ws.sendJson({ type: "edit", key: "arcade", rev: rev0, value: true });
      const refused = await arcadeBtn.conn.ws.nextJson((m) => m.type === "edit" && m.key === "arcade", 6000);
      ctx.assert.equal(refused.error, "Room in use");

      const checkObs = await joinWorld(target, { name: "ArcadeCheck" });
      try {
        const lineupAfter = checkObs.welcome.state.arcadeLineup?.rev ?? 0;
        ctx.assertOracle(
          "ORA-WORLD-AUTH",
          {
            roomOccupants: occSub.people.length,
            gateClosed: Boolean(checkObs.welcome.state.arcade?.value),
            rotationApplied: lineupAfter !== lineupBefore,
          },
          "Arcade shutter must refuse close while occupied",
        );
      } finally {
        checkObs.ws.close();
      }

      occupant.ws.close();
      await occupant.ws.waitForClose(4000);

      arcadeBtn.conn.ws.sendJson({ type: "subscribe", interest: { rooms: ["Arcade"] } });
      const emptySub = await arcadeBtn.conn.ws.nextJson("subscribed", 6000);
      arcadeBtn.conn.ws.sendJson({ type: "edit", key: "arcade", rev: refused.rev, value: true });
      const closed = await arcadeBtn.conn.ws.nextJson((m) => m.type === "edit" && m.key === "arcade" && !m.error, 6000);
      ctx.assert.equal(closed.value, true);

      arcadeBtn.conn.ws.sendJson({ type: "edit", key: "arcade", rev: closed.rev, value: false });
      const opened = await arcadeBtn.conn.ws.nextJson((m) => m.type === "edit" && m.key === "arcade" && !m.error, 6000);
      ctx.assert.equal(opened.value, false);

      arcadeBtn.conn.ws.sendJson({ type: "subscribe", interest: null });
      await arcadeBtn.conn.ws.nextJson("subscribed", 6000);

      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        { roomOccupants: emptySub.people.length, gateClosed: Boolean(closed.value) },
        "Arcade shutter must close when room is empty",
      );
    } finally {
      occupant.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "W06-02",
    feature: "A4-W06",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "den shutter refuses close when occupied ('Room in use') and closes cleanly when empty",
  },
  async (ctx) => {
    const target = await getTarget();
    const { denBtn } = await getParkedActors();
    const occupant = await joinWorld(target, { name: "DenOcc" });
    try {
      await walkConnection(occupant, PATHS.denInside);
      denBtn.conn.ws.sendJson({ type: "subscribe", interest: { rooms: ["Den"] } });
      const occSub = await denBtn.conn.ws.nextJson("subscribed", 6000);
      ctx.assert.equal(occSub.people.length, 1);
      const rev0 = occupant.welcome.state.den?.rev ?? 0;
      denBtn.conn.ws.sendJson({ type: "edit", key: "den", rev: rev0, value: true });
      const refused = await denBtn.conn.ws.nextJson((m) => m.type === "edit" && m.key === "den", 6000);
      ctx.assert.equal(refused.error, "Room in use");

      const checkObs = await joinWorld(target, { name: "DenCheck" });
      try {
        ctx.assertOracle(
          "ORA-WORLD-AUTH",
          {
            clientStates: [
              { den: Boolean(refused.value) },
              { den: Boolean(checkObs.welcome.state.den?.value) },
            ],
          },
          "Den shutter must remain open while occupied",
        );
      } finally {
        checkObs.ws.close();
      }
      ctx.assert.equal(Boolean(refused.value), false);

      occupant.ws.close();
      await occupant.ws.waitForClose(4000);

      denBtn.conn.ws.sendJson({ type: "subscribe", interest: { rooms: ["Den"] } });
      const emptySub = await denBtn.conn.ws.nextJson("subscribed", 6000);
      denBtn.conn.ws.sendJson({ type: "edit", key: "den", rev: refused.rev, value: true });
      const closed = await denBtn.conn.ws.nextJson((m) => m.type === "edit" && m.key === "den" && !m.error, 6000);
      ctx.assert.equal(closed.value, true);

      denBtn.conn.ws.sendJson({ type: "edit", key: "den", rev: closed.rev, value: false });
      const opened = await denBtn.conn.ws.nextJson((m) => m.type === "edit" && m.key === "den" && !m.error, 6000);
      ctx.assert.equal(opened.value, false);

      denBtn.conn.ws.sendJson({ type: "subscribe", interest: null });
      await denBtn.conn.ws.nextJson("subscribed", 6000);

      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        { roomOccupants: emptySub.people.length, gateClosed: Boolean(closed.value) },
        "Den shutter must close when empty",
      );
    } finally {
      occupant.ws.close();
    }
  },
);

// ---------------- A4-W07: Zero NPCs ----------------

defineSuperCase(
  {
    id: "W07-01",
    feature: "A4-W07",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Zero NPCs appear in welcome.people or Playwright Hotel menu roster",
  },
  async (ctx) => {
    const target = await getTarget();
    const probe = await joinWorld(target, { name: "NpcAudit" });
    try {
      const badWs = probe.welcome.people.filter((p) => !/^[ug]-[a-f0-9]{32}$/.test(p.id));
      ctx.assert.equal(badWs.length, 0);

      await withPage({}, async ({ page }) => {
        await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
        await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
          timeout: 15000,
        });
        await page.click("#menu");
        await page.waitForSelector("#panel[open]");
        const rosterText = await page.locator("#content").innerText();
        ctx.assert.doesNotMatch(rosterText, /\b(?:NPC|Bot|AI Clerk|Receptionist Bot)\b/i);
        const rows = await page.locator("#content .people").count();
        ctx.assert.equal(rows, probe.welcome.people.length + 1);
      });

      ctx.assertOracle(
        "ORA-ACCESS-ACL",
        { npcs: badWs },
        "Zero NPCs allowed in official world or DOM roster",
      );
    } finally {
      probe.ws.close();
    }
  },
);

// ---------------- A4-W08: Desktop/Mobile HUD & focus/blur ----------------

defineSuperCase(
  {
    id: "W08-01",
    feature: "A4-W08",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Desktop 1280x800 renders HUD landmarks, #keys, #spoken, #hint with zero errors and no overflow",
  },
  async (ctx) => {
    await withPage({ viewport: { width: 1280, height: 800 } }, async ({ target, page, pageErrors, consoleErrors, failedAssets }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
        timeout: 15000,
      });
      const metrics = await page.evaluate(() => {
        const ids = ["world", "hud", "room", "status", "hint", "spoken", "controls", "keys", "talk", "settings", "menu"];
        const missing = ids.filter((id) => !document.getElementById(id));
        const landmarks = document.querySelectorAll("header, footer, [role='log'], [role='status'], [role='group'], canvas[aria-label]").length;
        const labeledIds = ["world", "talk", "settings", "menu", "controls"];
        const ariaLabeled = labeledIds.every((id) => {
          const el = document.getElementById(id);
          return Boolean(el?.getAttribute("aria-label")?.trim() || el?.getAttribute("aria-labelledby")?.trim());
        });
        return {
          missing,
          landmarks,
          ariaLabeled,
          room: document.getElementById("room")?.textContent?.trim(),
          keysVisible: getComputedStyle(document.getElementById("keys")).display !== "none",
          scrollWidth: document.documentElement.scrollWidth,
          innerWidth: window.innerWidth,
          spokenRole: document.getElementById("spoken")?.getAttribute("role"),
          hintRole: document.getElementById("hint")?.getAttribute("role"),
        };
      });
      ctx.assert.deepEqual(metrics.missing, []);
      ctx.assert.equal(metrics.room, "Reception");
      ctx.assert.equal(metrics.spokenRole, "log");
      ctx.assert.equal(metrics.hintRole, "status");
      ctx.assert.deepEqual(pageErrors, []);
      ctx.assert.deepEqual(consoleErrors, []);
      ctx.assert.deepEqual(failedAssets, []);
      ctx.assertOracle(
        "ORA-A11Y-MOBILE",
        {
          scrollWidth: metrics.scrollWidth,
          innerWidth: metrics.innerWidth,
          controlsVisible: metrics.keysVisible,
          landmarksCount: metrics.landmarks,
          ariaLabeled: metrics.ariaLabeled,
        },
        "Desktop HUD landmarks and overflow invariants failed",
      );
    });
  },
);

defineSuperCase(
  {
    id: "W08-02",
    feature: "A4-W08",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Mobile 390x844 viewport fits with zero overflow and touch controls >=44px",
  },
  async (ctx) => {
    await withPage(
      { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true },
      async ({ target, page, pageErrors, consoleErrors, failedAssets }) => {
        await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
        await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
          timeout: 15000,
        });
        const measure = () =>
          page.evaluate(() => {
            const btns = ["talk", "settings", "menu", "run", "jump", "act"].map((id) => {
              const rect = document.getElementById(id)?.getBoundingClientRect();
              return { id, h: rect?.height ?? 0, w: rect?.width ?? 0 };
            });
            return {
              mode: document.getElementById("controls")?.getAttribute("data-mode") || "",
              btns,
              scrollWidth: document.documentElement.scrollWidth,
              innerWidth: window.innerWidth,
              stickLabel: document.getElementById("stick")?.getAttribute("aria-label") || "",
              stickRect: (() => {
                const r = document.getElementById("stick")?.getBoundingClientRect();
                return { w: r?.width ?? 0, h: r?.height ?? 0 };
              })(),
              landmarks: document.querySelectorAll("header, footer, [role='log'], [role='status'], [role='group']").length,
            };
          });
        const edgeMetrics = await measure();
        ctx.assert.deepEqual(pageErrors, []);
        ctx.assert.deepEqual(consoleErrors, []);
        ctx.assert.deepEqual(failedAssets, []);
        ctx.assert.equal(edgeMetrics.mode, "edge");
        ctx.assert.equal(edgeMetrics.stickRect.w >= 44 && edgeMetrics.stickRect.h >= 44, true);
        ctx.assert.match(edgeMetrics.stickLabel, /outer rim to run/i);
        for (const b of edgeMetrics.btns) {
          if (b.id === "run") {
            ctx.assert.equal(b.h, 0, "Expected #run hidden in default edge mode");
          } else {
            ctx.assert.equal(b.h >= 44, true, `Button #${b.id} height ${b.h} < 44px`);
          }
        }
        // Switch to 'hold' mode and confirm #run is visible and >= 44px with zero overflow.
        await page.locator("#settings").click();
        await page.locator("#pref-runMode").selectOption("hold");
        await page.locator("#panel").getByRole("button", { name: "Done", exact: true }).click();
        await page.locator("#panel").waitFor({ state: "hidden" });
        const metrics = await measure();
        ctx.assert.equal(metrics.mode, "hold");
        for (const b of metrics.btns) {
          ctx.assert.equal(b.h >= 44, true, `Button #${b.id} height ${b.h} < 44px in hold mode`);
        }
        ctx.assertOracle(
          "ORA-A11Y-MOBILE",
          {
            scrollWidth: metrics.scrollWidth,
            innerWidth: metrics.innerWidth,
            controlsVisible: metrics.stickRect.w > 0,
            landmarksCount: metrics.landmarks,
          },
          "Mobile viewport controls and overflow checks failed",
        );
      },
    );
  },
);

defineSuperCase(
  {
    id: "W08-03",
    feature: "A4-W08",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-A11Y-MOBILE", "ORA-PHYSICS-COLL"],
    title: "Chat composer isolates WASD typing, Escape restores focus, and blur releases held keys",
  },
  async (ctx) => {
    await withPage({ viewport: { width: 1280, height: 800 } }, async ({ target, page }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("world")?.dataset?.y !== undefined, null, {
        timeout: 15000,
      });
      await page.click("#talk");
      await page.waitForSelector("#compose:not([hidden])");
      const beforeY = Number(await page.locator("#world").getAttribute("data-y"));
      await page.keyboard.type("wasd");
      await sleep(250);
      const duringY = Number(await page.locator("#world").getAttribute("data-y"));
      ctx.assert.equal(duringY, beforeY);

      await page.keyboard.press("Escape");
      await page.waitForSelector("#compose[hidden]", { state: "hidden" });
      const focusedAfterEsc = await page.evaluate(() => document.activeElement?.id);
      ctx.assert.equal(focusedAfterEsc, "world");

      // Hold ArrowUp, then trigger blur and verify motion halts.
      await page.keyboard.down("ArrowUp");
      await sleep(250);
      await page.evaluate(() => window.dispatchEvent(new Event("blur")));
      await sleep(200);
      const yAtBlur = Number(await page.locator("#world").getAttribute("data-y"));
      await sleep(300);
      const yAfterBlur = Number(await page.locator("#world").getAttribute("data-y"));
      await page.keyboard.up("ArrowUp");
      ctx.assert.equal(Math.abs(yAfterBlur - yAtBlur) <= 2, true);

      ctx.assertOracle(
        "ORA-A11Y-MOBILE",
        { focusRestored: focusedAfterEsc === "world", blurReleasedKeys: Math.abs(yAfterBlur - yAtBlur) <= 2 },
        "Focus restore and blur key-release failed",
      );
      ctx.assertOracle(
        "ORA-PHYSICS-COLL",
        { heldKeysAfterBlur: Math.abs(yAfterBlur - yAtBlur) <= 2 ? [] : ["ArrowUp"] },
        "Blur must clear held movement keys",
      );
    });
  },
);

defineSuperCase(
  {
    id: "W08-04",
    feature: "A4-W08",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Hotel menu opens/closes restoring #world focus and chat updates #spoken live log",
  },
  async (ctx) => {
    await withPage({ viewport: { width: 1280, height: 800 } }, async ({ target, page }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
        timeout: 15000,
      });
      await page.click("#menu");
      await page.waitForSelector("#panel[open]");
      await page.click("#exit");
      await page.waitForSelector("#panel:not([open])", { state: "hidden" });
      const focused = await page.evaluate(() => document.activeElement?.id);
      ctx.assert.equal(focused, "world");

      const chatText = `hud-spoken-${crypto.randomUUID().slice(0, 8)}`;
      await page.click("#talk");
      await page.fill("#compose input", chatText);
      await page.click("#compose button:not(#cancel)");
      await page.waitForFunction(
        (txt) => document.getElementById("spoken")?.textContent?.includes(txt),
        chatText,
        { timeout: 8000 },
      );
      const spoken = await page.locator("#spoken").textContent();
      ctx.assert.match(spoken || "", new RegExp(chatText));
      ctx.assertOracle("ORA-A11Y-MOBILE", { focusRestored: focused === "world" }, "Menu close must restore canvas focus");
    });
  },
);

// ---------------- A4-A01..A07: Avatars, chat, gestures, stickers, achievements, scale, themes ----------------

defineSuperCase(
  {
    id: "A01-01",
    feature: "A4-A01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT"],
    title: "Avatar portrait, color, hue, and palette propagate identically across two peers",
  },
  async (ctx) => {
    const target = await getTarget();
    const portrait = "p2:0123456789abcdef";
    const peerA = await joinWorld(target, {
      name: "PaletteA",
      color: "#58c6f7",
      hue: 215,
      palette: "winter_glass",
      avatar: portrait,
    });
    const peerB = await joinWorld(target, {
      name: "InvalidStyle",
      color: "not-a-color",
      palette: "bad!palette",
    });
    try {
      const seenA = peerB.welcome.people.find((p) => p.id === peerA.id);
      ctx.assert.equal(seenA.color, "#58c6f7");
      ctx.assert.equal(seenA.hue, 215);
      ctx.assert.equal(seenA.palette, "winter_glass");
      ctx.assert.equal(seenA.avatar, portrait);

      ctx.assert.equal(peerB.welcome.player.color, "#85daca");
      ctx.assert.equal(peerB.welcome.player.palette, undefined);
      ctx.assertOracle(
        "ORA-AVATAR-CHAT",
        { p2A: seenA.avatar, p2B: peerA.welcome.player.avatar },
        "Portrait string must propagate deterministically between peers",
      );
    } finally {
      peerA.ws.close();
      peerB.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "A02-01",
    feature: "A4-A02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT"],
    title: "Chat bubbles deliver monotonic seq/proof and sanitize BiDi, control chars, and XSS safely",
  },
  async (ctx) => {
    const target = await getTarget();
    const sender = await joinWorld(target, { name: "Sanitizer" });
    try {
      const payload = "Hi\u0007\u202e\u2066<img src=x onerror=alert(1)>";
      await withPage({ viewport: { width: 1280, height: 800 } }, async ({ page }) => {
        await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
        await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
          timeout: 15000,
        });
        sender.ws.sendJson({ type: "chat", text: payload });
        const echo = await sender.ws.nextJson((m) => m.type === "chat" && m.player.id === sender.id, 6000);
        ctx.assert.equal(Number.isSafeInteger(echo.seq), true);
        ctx.assert.equal(echo.proof.length, 36);
        ctx.assert.doesNotMatch(echo.text, /[\x00-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]/);

        await page.waitForFunction(() => document.getElementById("spoken")?.textContent?.includes("Hi"), null, {
          timeout: 8000,
        });
        const imgCount = await page.locator("#spoken img").count();
        ctx.assert.equal(imgCount, 0);
        ctx.assertOracle(
          "ORA-AVATAR-CHAT",
          { sanitizedText: echo.text },
          "Control/BiDi chars and XSS payloads must be stripped from chat",
        );
      });
    } finally {
      sender.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "A03-01",
    feature: "A4-A03",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT"],
    title: "All 7 gestures sync across live WS peers and appear as buttons in #menu",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await joinWorld(target, { name: "Dancer" });
    const peer = await joinWorld(target, { name: "Audience" });
    try {
      const seen = [];
      for (const gesture of GESTURES) {
        actor.ws.sendJson({ type: "pose", name: "Dancer", emote: gesture, points: [] });
        const pkt = await peer.ws.nextJson(
          (m) => m.type === "pose" && m.player.id === actor.id && m.player.emote === gesture,
          6000,
        );
        seen.push(pkt.player.emote);
      }
      ctx.assert.deepEqual(seen, GESTURES);

      await withPage({}, async ({ page }) => {
        await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
        await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
          timeout: 15000,
        });
        await page.click("#menu");
        const menuText = await page.locator("#content").innerText();
        for (const label of ["wave", "dance", "Rave Dance", "Cheer", "Tip Hat", "Shrug", "Sleep"]) {
          ctx.assert.equal(menuText.includes(label), true, `Missing gesture button '${label}'`);
        }
      });
      ctx.assertOracle(
        "ORA-AVATAR-CHAT",
        { sanitizedText: seen.join(" ") },
        "All 7 gesture IDs must be valid sanitized strings",
      );
    } finally {
      actor.ws.close();
      peer.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "A04-01",
    feature: "A4-A04",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT", "ORA-ACCESS-ACL"],
    title: "Stickers sync over pose and local Mute chat suppresses peer output in #spoken",
  },
  async (ctx) => {
    const target = await getTarget();
    const sender = await joinWorld(target, { name: "StickerSender" });
    const observer = await joinWorld(target, { name: "StickerObs" });
    try {
      const seenStickers = [];
      for (const sticker of STICKERS) {
        sender.ws.sendJson({ type: "pose", name: "StickerSender", emote: sticker, points: [] });
        const pkt = await observer.ws.nextJson(
          (m) => m.type === "pose" && m.player.id === sender.id && m.player.emote === sticker,
          6000,
        );
        ctx.assert.equal(pkt.player.emote, sticker);
        seenStickers.push(pkt.player.emote);
      }

      await withPage({}, async ({ page }) => {
        await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
        await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
          timeout: 15000,
        });
        await page.click("#menu");
        const row = page.locator("#content .people", { hasText: "StickerSender" });
        await row.waitFor({ state: "visible", timeout: 8000 });
        await row.getByRole("button", { name: "Mute chat" }).click();
        await page.click("#exit");

        const mutedMsg = `muted-secret-${crypto.randomUUID().slice(0, 8)}`;
        sender.ws.sendJson({ type: "chat", text: mutedMsg });
        await observer.ws.nextJson((m) => m.type === "chat" && m.text === mutedMsg, 6000);
        await sleep(300);
        const spoken = (await page.locator("#spoken").textContent()) || "";
        ctx.assert.equal(spoken.includes(mutedMsg), false);
        ctx.assertOracle(
          "ORA-ACCESS-ACL",
          { privateDrafts: [mutedMsg], exportedLogs: spoken },
          "Muted sender chat must not render in #spoken",
        );
      });
      ctx.assertOracle(
        "ORA-AVATAR-CHAT",
        { sanitizedText: seenStickers.join(" ") },
        "All stickers must serialize cleanly",
      );
    } finally {
      sender.ws.close();
      observer.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "A05-01",
    feature: "A4-A05",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT"],
    title: "Achievements list/display enforce server-earned proofs, reject unearned/pool IDs, and broadcast badges",
  },
  async (ctx) => {
    const target = await getTarget();
    const guest = await joinWorld(target, { name: "GuestAch" });
    const earner = await createSignedInActor(target, "AchEarner");
    const viewer = await joinWorld(target, { name: "AchViewer" });
    try {
      guest.ws.sendJson({ type: "achievements-list" });
      const gList = await guest.ws.nextJson("achievements", 6000);
      ctx.assert.deepEqual(gList.items, []);
      guest.ws.sendJson({ type: "achievement-display", achievementId: "reception_greeter" });
      const gDisp = await guest.ws.nextJson("achievement-display", 6000);
      ctx.assert.equal(gDisp.error, "Sign in to display achievements.");

      // Reject unearned and pool-tainted IDs
      earner.conn.ws.sendJson({ type: "achievement-display", achievementId: "arcade_champion" });
      const unearned = await earner.conn.ws.nextJson("achievement-display", 6000);
      ctx.assert.equal(unearned.error, "Achievement not earned.");
      earner.conn.ws.sendJson({ type: "achievement-display", achievementId: "pool_champion" });
      const poolRej = await earner.conn.ws.nextJson("achievement-display", 6000);
      ctx.assert.equal(poolRej.error, "Achievement unavailable.");

      // Earn reception_greeter by chatting in Reception
      const hello = `earn-badge-${crypto.randomUUID().slice(0, 8)}`;
      earner.conn.ws.sendJson({ type: "chat", text: hello });
      await earner.conn.ws.nextJson((m) => m.type === "chat" && m.text === hello, 6000);

      earner.conn.ws.sendJson({ type: "achievements-list" });
      const list = await earner.conn.ws.nextJson("achievements", 6000);
      const earned = list.items.find((b) => b.id === "reception_greeter");
      ctx.assert.equal(Boolean(earned?.proofId), true);

      earner.conn.ws.sendJson({ type: "achievement-display", achievementId: "reception_greeter" });
      const disp = await earner.conn.ws.nextJson("achievement-display", 6000);
      ctx.assert.equal(disp.badge.id, "reception_greeter");
      const peerPose = await viewer.ws.nextJson(
        (m) => m.type === "pose" && m.player.id === earner.actorId && m.player.badge?.id === "reception_greeter",
        6000,
      );
      ctx.assert.equal(peerPose.player.badge.proofId, earned.proofId);

      // Clear badge
      earner.conn.ws.sendJson({ type: "achievement-display", achievementId: "" });
      const cleared = await earner.conn.ws.nextJson("achievement-display", 6000);
      ctx.assert.equal(cleared.badge, null);

      ctx.assertOracle(
        "ORA-AVATAR-CHAT",
        { forgedAchievement: true, accepted: Boolean(unearned.badge) || Boolean(poolRej.badge) },
        "Unearned achievement display must be rejected",
      );
    } finally {
      guest.ws.close();
      earner.conn.ws.close();
      viewer.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "A06-01",
    feature: "A4-A06",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT"],
    title: "scaleClass small/medium/large propagate to peers and unknown values clamp to medium",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await joinWorld(target, { name: "ScaleActor", scaleClass: "small" });
    const viewer = await joinWorld(target, { name: "ScaleViewer" });
    try {
      ctx.assert.equal(viewer.welcome.people.find((p) => p.id === actor.id).scaleClass, "small");
      for (const [input, expected] of [
        ["medium", "medium"],
        ["large", "large"],
        ["giant", "medium"],
      ]) {
        actor.ws.sendJson({ type: "pose", name: "ScaleActor", scaleClass: input, points: [] });
        const pkt = await viewer.ws.nextJson(
          (m) => m.type === "pose" && m.player.id === actor.id && m.player.scaleClass === expected,
          6000,
        );
        ctx.assert.equal(pkt.player.scaleClass, expected);
      }
      const playRes = await httpFetch(target, "/try/super/play.mjs", { method: "GET" });
      ctx.assert.equal(playRes.status, 200);
      const playSrc = await playRes.text();
      const match = /SCALE_FACTORS\s*=\s*Object\.freeze\(\s*\{([^}]+)\}\s*\)/.exec(playSrc);
      ctx.assert.notEqual(match, null, "Expected SCALE_FACTORS definition in served /try/super/play.mjs");
      const factors = {};
      for (const pair of match[1].matchAll(/([a-z]+)\s*:\s*([0-9.]+)/g)) {
        factors[pair[1]] = Number(pair[2]);
      }
      ctx.assertOracle(
        "ORA-AVATAR-CHAT",
        { scaleClasses: { small: factors.small, standard: factors.medium, large: factors.large } },
        "Scale class ordering must satisfy small < medium < large",
      );
    } finally {
      actor.ws.close();
      viewer.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "A07-01",
    feature: "A4-A07",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT", "ORA-WORLD-AUTH"],
    title: "festival fixture edits propagate across peers, reject invalid tuples, and unknown theme falls back cleanly",
  },
  async (ctx) => {
    const target = await getTarget();
    const { booth6 } = await getParkedActors();
    const observer = await joinWorld(target, { name: "FestObs" });
    try {
      const rev0 = observer.welcome.state.festival?.rev ?? 0;
      booth6.conn.ws.sendJson({ type: "edit", key: "festival", rev: rev0, value: [9, 0, 0] });
      const bad = await booth6.conn.ws.nextJson((m) => m.type === "edit" && m.key === "festival", 6000);
      ctx.assert.equal(bad.error, "Invalid fixture");

      booth6.conn.ws.sendJson({ type: "edit", key: "festival", rev: bad.rev, value: [2, 1, 3] });
      const ok = await observer.ws.nextJson((m) => m.type === "edit" && m.key === "festival" && !m.error, 6000);
      ctx.assert.deepEqual(ok.value, [2, 1, 3]);

      let fallbackOk = false;
      await withPage({}, async ({ page, pageErrors, consoleErrors }) => {
        await page.addInitScript(() => {
          // Stay a guest: a first visit otherwise signs in with a device ID.
          localStorage.setItem("id.launchpad.signed-out/v1", "yes");
          localStorage.setItem(
            "super.guest.wardrobe.v1",
            JSON.stringify({ theme: "missing_event_theme", stamps: [], sewn: [] }),
          );
        });
        await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
        await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
          timeout: 15000,
        });
        await page.locator("#world").focus();
        await page.keyboard.press("KeyX");
        await page.locator("#content button", { hasText: "Bar" }).click();
        const barText = await page.locator("#content").innerText();
        fallbackOk = barText.includes("Seltzer • clear");
        ctx.assert.equal(fallbackOk, true, `Expected default fallback drink, got: ${barText}`);
        ctx.assert.deepEqual(pageErrors, []);
        ctx.assert.deepEqual(consoleErrors, []);
      });

      await withPage({}, async ({ page, pageErrors, consoleErrors }) => {
        await page.addInitScript(() => {
          // Stay a guest: a first visit otherwise signs in with a device ID.
          localStorage.setItem("id.launchpad.signed-out/v1", "yes");
          localStorage.setItem(
            "super.guest.wardrobe.v1",
            JSON.stringify({ theme: "frost", stamps: [], sewn: [] }),
          );
        });
        await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
        await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
          timeout: 15000,
        });
        await page.locator("#world").focus();
        await page.keyboard.press("KeyX");
        await page.locator("#content button", { hasText: "Bar" }).click();
        const barText = await page.locator("#content").innerText();
        ctx.assert.equal(barText.includes("Spruce fizz • clear"), true, `Expected frost drink, got: ${barText}`);
        ctx.assert.deepEqual(pageErrors, []);
        ctx.assert.deepEqual(consoleErrors, []);
      });

      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        {
          clientStates: [
            { festival: ok.value },
            { festival: [2, 1, 3] },
          ],
        },
        "festival fixture edit must converge across peers",
      );
      ctx.assertOracle(
        "ORA-AVATAR-CHAT",
        { missingTheme: true, fallbackUsed: fallbackOk, activeTheme: fallbackOk ? "default" : "unknown" },
        "Unknown theme in wardrobe must fall back cleanly to default",
      );
    } finally {
      observer.ws.close();
    }
  },
);
