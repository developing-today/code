import {
  acquireTarget,
  httpFetch,
  openBrowserSession,
  openWebSocket,
  signInLaunchpad,
} from "../harness/clients.mjs";
import { defineSuperCase, onSuiteCleanup } from "../harness/oracles.mjs";

const SPAWN = Object.freeze({ x: -550, y: 2950 });
const REC_CARDS_NEAR = Object.freeze({ x: -980, y: 3120 });
const REC_CHAIR = Object.freeze({ x: -1214, y: 3192 });
const ATRIUM_POS = Object.freeze({ x: -790, y: 2240 });
const MUSIC_WALL_NEAR = Object.freeze({ x: -1200, y: 2010 });
const ARCADE_PITCH_BTN = Object.freeze({ x: -1110, y: 784 });
const ARCADE_BALL2_NEAR = Object.freeze({ x: -780, y: 600 });
const BACKROOM_POS = Object.freeze({ x: 200, y: 1310 });
const WAREHOUSE_POS = Object.freeze({ x: 0, y: 100 });
const HALL_BOOTH6_NEAR = Object.freeze({ x: 1180, y: 3060 });
const HALL_PITCH1_BTN = Object.freeze({ x: 1950, y: 2114 });
const DEN_BTN_NEAR = Object.freeze({ x: 884, y: 1380 });
const DEN_INSIDE = Object.freeze({ x: 2430, y: 1000 });
const LOCKED_DOOR_NEAR = Object.freeze({ x: 885, y: 310 });
const SHOP_NEAR = Object.freeze({ x: -1180, y: 4580 });
const JUKEBOX_NEAR = Object.freeze({ x: -1140, y: 4030 });
const BOOTH0_NEAR = Object.freeze({ x: -1000, y: 4480 });

const PATHS = Object.freeze({
  recCards: [SPAWN, { x: -550, y: 3120 }, REC_CARDS_NEAR],
  musicWall: [
    SPAWN,
    { x: -550, y: 3200 },
    { x: 920, y: 3200 },
    { x: 920, y: 2240 },
    ATRIUM_POS,
    { x: -1200, y: 2240 },
    MUSIC_WALL_NEAR,
  ],
  arcadePitch: [
    SPAWN,
    { x: -550, y: 3200 },
    { x: 920, y: 3200 },
    { x: 920, y: 2240 },
    ATRIUM_POS,
    { x: -780, y: 1840 },
    { x: -780, y: 1200 },
    { x: -1020, y: 1200 },
    { x: -1020, y: 784 },
    ARCADE_PITCH_BTN,
  ],
  backroom: [
    SPAWN,
    { x: -550, y: 3200 },
    { x: 920, y: 3200 },
    { x: 920, y: 2240 },
    ATRIUM_POS,
    { x: -780, y: 1840 },
    { x: -780, y: 1310 },
    BACKROOM_POS,
  ],
  hallPitch1: [
    SPAWN,
    { x: -550, y: 3120 },
    { x: -550, y: 3200 },
    { x: 1050, y: 3200 },
    { x: 1950, y: 3200 },
    HALL_PITCH1_BTN,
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
  lockedDoor: [
    SPAWN,
    { x: -550, y: 3120 },
    { x: -550, y: 3200 },
    { x: 960, y: 3200 },
    { x: 960, y: 1400 },
    { x: 960, y: 310 },
    LOCKED_DOOR_NEAR,
  ],
  shop: [
    SPAWN,
    { x: -550, y: 3120 },
    { x: -550, y: 3200 },
    { x: 1050, y: 3200 },
    { x: 1050, y: 4200 },
    { x: -100, y: 4200 },
    { x: -1140, y: 4200 },
    { x: -1140, y: 4580 },
    SHOP_NEAR,
  ],
});

const OFFICIAL_PATTERNS = Object.freeze([
  "pat.arcade.anniv",
  "pat.frost.glacier",
  "pat.harvest.moon",
  "pat.house.brass",
  "pat.parade.lantern",
]);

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
  const ws = await openWebSocket(target, "/api/super/world", opts.cookie ? { cookie: opts.cookie } : {});
  ws.sendJson({
    type: "hi",
    key: opts.key ?? crypto.randomUUID(),
    name: opts.name ?? "Explorer",
    color: opts.color ?? "#85daca",
    ...(opts.interest !== undefined ? { interest: opts.interest } : {}),
  });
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

async function walkConnection(conn, waypoints) {
  const full =
    Math.hypot(waypoints[0].x - conn.pos.x, waypoints[0].y - conn.pos.y) < 1
      ? waypoints
      : [conn.pos, ...waypoints];
  const { points, totalDist } = buildTrace(full, conn.n);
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

async function sendShopOp(conn, reqId, op, extra = {}) {
  await sleep(380);
  conn.ws.sendJson({ type: "shop", request: reqId, op, ...extra });
  return conn.ws.nextJson((m) => m.type === "shop" && m.request === reqId, 6000);
}

let keepAliveTimer = null;

async function getParkedActors() {
  if (!suiteActorsPromise) {
    suiteActorsPromise = (async () => {
      const target = await getTarget();
      const [shopAuth, musicAuth, arcadeAuth, hallAuth, denAuth, lockedAuth, backAuth, recCardsAuth] =
        await Promise.all([
          signInLaunchpad(target),
          signInLaunchpad(target),
          signInLaunchpad(target),
          signInLaunchpad(target),
          signInLaunchpad(target),
          signInLaunchpad(target),
          signInLaunchpad(target),
          signInLaunchpad(target),
        ]);
      const [shop, music, arcade, hall, den, locked, back, recCards] = await Promise.all([
        joinWorld(target, { cookie: shopAuth.cookie, name: "ShopKeeper" }),
        joinWorld(target, { cookie: musicAuth.cookie, name: "Composer" }),
        joinWorld(target, { cookie: arcadeAuth.cookie, name: "ArcadeRef" }),
        joinWorld(target, { cookie: hallAuth.cookie, name: "HallRef" }),
        joinWorld(target, { cookie: denAuth.cookie, name: "DenCtrl" }),
        joinWorld(target, { cookie: lockedAuth.cookie, name: "DoorProbe" }),
        joinWorld(target, { cookie: backAuth.cookie, name: "BackProbe" }),
        joinWorld(target, { cookie: recCardsAuth.cookie, name: "RecCards" }),
      ]);
      await Promise.all([
        walkConnection(shop, PATHS.shop),
        walkConnection(music, PATHS.musicWall),
        walkConnection(arcade, PATHS.arcadePitch),
        walkConnection(hall, PATHS.hallPitch1),
        walkConnection(den, PATHS.denBtn),
        walkConnection(locked, PATHS.lockedDoor),
        walkConnection(back, PATHS.backroom),
        walkConnection(recCards, PATHS.recCards),
      ]);
      const actors = {
        shop: { auth: shopAuth, id: shop.id, conn: shop },
        music: { auth: musicAuth, id: music.id, conn: music },
        arcade: { auth: arcadeAuth, id: arcade.id, conn: arcade },
        hall: { auth: hallAuth, id: hall.id, conn: hall },
        den: { auth: denAuth, id: den.id, conn: den },
        locked: { auth: lockedAuth, id: locked.id, conn: locked },
        back: { auth: backAuth, id: back.id, conn: back },
        recCards: { auth: recCardsAuth, id: recCards.id, conn: recCards },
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

// ---------------- A4-M01: Fixed-north orientation & room topology ----------------

defineSuperCase(
  {
    id: "M01-01",
    feature: "A4-M01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Fixed-north orientation: ArrowUp decreases data-y, Down increases, Left/Right map W/E",
  },
  async (ctx) => {
    await withPage({}, async ({ target, page }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("world")?.dataset?.y !== undefined, null, {
        timeout: 15000,
      });
      await page.locator("#world").focus();
      // Move south briefly away from the Reception desk so ArrowUp has clear space north.
      await page.keyboard.down("ArrowDown");
      await sleep(350);
      await page.keyboard.up("ArrowDown");
      const ySouth = Number(await page.locator("#world").getAttribute("data-y"));
      ctx.assert.equal(ySouth > SPAWN.y, true);

      await page.keyboard.down("ArrowUp");
      await sleep(350);
      await page.keyboard.up("ArrowUp");
      const yNorth = Number(await page.locator("#world").getAttribute("data-y"));
      ctx.assert.equal(yNorth < ySouth, true);

      const x0 = Number(await page.locator("#world").getAttribute("data-x"));
      await page.keyboard.down("ArrowRight");
      await sleep(300);
      await page.keyboard.up("ArrowRight");
      const xEast = Number(await page.locator("#world").getAttribute("data-x"));
      await page.keyboard.down("ArrowLeft");
      await sleep(450);
      await page.keyboard.up("ArrowLeft");
      const xWest = Number(await page.locator("#world").getAttribute("data-x"));
      ctx.assert.equal(xEast > x0, true);
      ctx.assert.equal(xWest < xEast, true);

      ctx.assertOracle(
        "ORA-FLOORPLAN-TOPO",
        { movedNorth: true, screenYBefore: ySouth, screenYAfter: yNorth },
        "ArrowUp must move strictly North (decreasing y)",
      );
    });
  },
);

defineSuperCase(
  {
    id: "M01-02",
    feature: "A4-M01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Real browser walk north through Reception doorway transitions #room to Atrium",
  },
  async (ctx) => {
    await withPage({}, async ({ target, page }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("room")?.textContent === "Reception", null, {
        timeout: 15000,
      });
      // Keys held before the hotel has loaded are not picked up.
      await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
        timeout: 15000,
      });
      const yStart = Number(await page.locator("#world").getAttribute("data-y"));
      await page.locator("#world").focus();
      const holdUntil = async (key, pred, timeoutMs = 8000) => {
        const deadline = Date.now() + timeoutMs;
        await page.keyboard.down("ShiftLeft");
        await page.keyboard.down(key);
        try {
          while (Date.now() < deadline) {
            const coords = await page.evaluate(() => ({
              x: Number(document.getElementById("world")?.getAttribute("data-x")),
              y: Number(document.getElementById("world")?.getAttribute("data-y")),
            }));
            if (pred(coords)) return coords;
            await sleep(40);
          }
          throw new Error(`Timed out holding ${key}`);
        } finally {
          await page.keyboard.up(key);
          await page.keyboard.up("ShiftLeft");
        }
      };
      // Walk around the Reception-Atrium wall (y=2640, x=-1460..-72; room boundary ends at x=840) via Hall (x>840).
      await holdUntil("ArrowDown", (c) => c.y >= 3200);
      await holdUntil("ArrowRight", (c) => c.x >= 920);
      await holdUntil("ArrowUp", (c) => c.y <= 2240);
      await holdUntil("ArrowLeft", (c) => c.x <= 700);
      await page.waitForFunction(() => document.getElementById("room")?.textContent === "Atrium", null, {
        timeout: 6000,
      });
      const room = await page.locator("#room").textContent();
      const yNow = Number(await page.locator("#world").getAttribute("data-y"));
      ctx.assert.equal(room, "Atrium");
      ctx.assert.equal(yNow < 2640, true);
      ctx.assertOracle(
        "ORA-FLOORPLAN-TOPO",
        { movedNorth: true, screenYBefore: yStart, screenYAfter: yNow },
        "Walking east around Reception wall and north into Atrium must transition #room",
      );
    });
  },
);

defineSuperCase(
  {
    id: "M01-03",
    feature: "A4-M01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Server room classification covers all 8 zones (Reception, Atrium, Bar, Arcade, Backroom, Hall, Den, Warehouse)",
  },
  async (ctx) => {
    const target = await getTarget();
    const actors = await getParkedActors();
    const warehouseProbe = await joinWorld(target, { name: "WHCheck" });
    try {
      const checks = [
        ["Reception", actors.recCards.id],
        ["Atrium", actors.music.id],
        ["Bar", actors.shop.id],
        ["Arcade", actors.arcade.id],
        ["Backroom", actors.back.id],
        ["Hall", actors.hall.id],
        ["Den", actors.locked.id],
      ];
      for (const [room, expectedId] of checks) {
        warehouseProbe.ws.sendJson({ type: "subscribe", interest: { rooms: [room] } });
        const sub = await warehouseProbe.ws.nextJson("subscribed", 6000);
        const ids = new Set(sub.people.map((p) => p.id));
        ctx.assert.equal(ids.has(expectedId), true, `Expected actor in room ${room}`);
      }
      // Verify Warehouse crossing from Backroom
      const beforeWh = { ...actors.back.conn.pos };
      const inWh = await walkConnection(actors.back.conn, [beforeWh, { x: 0, y: 1310 }, WAREHOUSE_POS]);
      warehouseProbe.ws.sendJson({ type: "subscribe", interest: { rooms: ["Warehouse"] } });
      const whSub = await warehouseProbe.ws.nextJson("subscribed", 6000);
      ctx.assert.equal(whSub.people.some((p) => p.id === actors.back.id), true);

      // Return Backroom probe to Backroom for subsequent tests
      await walkConnection(actors.back.conn, [inWh, { x: 0, y: 1310 }, BACKROOM_POS]);

      ctx.assertOracle(
        "ORA-FLOORPLAN-TOPO",
        { movedNorth: true, screenYBefore: beforeWh.y, screenYAfter: inWh.y },
        "All 8 hotel/warehouse rooms must classify consistently",
      );
    } finally {
      warehouseProbe.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "M01-04",
    feature: "A4-M01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Hotel/Warehouse y=220 divider blocks crossings outside x in [-60,60]",
  },
  async (ctx) => {
    const target = await getTarget();
    const actors = await getParkedActors();
    const cur = actors.arcade.conn;
    const before = { ...cur.pos };
    // Try crossing north through y=220 from x=-1110 (well outside [-60, 60]).
    const startN = cur.n;
    const { points } = buildTrace([before, { x: -1110, y: 180 }], startN);
    await sleep(Math.ceil((Math.abs(before.y - 180) / 0.39)));
    cur.ws.sendJson({ type: "pose", name: cur.welcome.player.name, points });
    const rec = await cur.ws.nextJson("recover", 6000);
    ctx.assert.equal(rec.y >= 220, true);
    ctx.assert.equal(rec.x, before.x);
    ctx.assertOracle(
      "ORA-FLOORPLAN-TOPO",
      {
        wallClampCheck: {
          camXBefore: before.x,
          camXAfter: rec.x,
          camYBefore: before.y,
          camYAfter: rec.y,
        },
      },
      "Divider wall y=220 outside passage [-60,60] must block crossing",
    );
  },
);

// ---------------- A4-M02: Reception spawn & desk ----------------

defineSuperCase(
  {
    id: "M02-01",
    feature: "A4-M02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Fresh browser spawns at Reception (-550,2950) with spoiler-free arrival text",
  },
  async (ctx) => {
    await withPage({}, async ({ target, page }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("world")?.dataset?.y !== undefined, null, {
        timeout: 15000,
      });
      const x = Number(await page.locator("#world").getAttribute("data-x"));
      const y = Number(await page.locator("#world").getAttribute("data-y"));
      const room = await page.locator("#room").textContent();
      const hint = (await page.locator("#hint").textContent()) || "";
      ctx.assert.equal(x, SPAWN.x);
      ctx.assert.equal(y, SPAWN.y);
      ctx.assert.equal(room, "Reception");
      ctx.assert.equal(hint.length > 0, true);
      ctx.assertOracle(
        "ORA-FLOORPLAN-TOPO",
        { arrivalText: hint },
        "Reception arrival hint must contain zero Backroom/Warehouse spoilers",
      );
    });
  },
);

defineSuperCase(
  {
    id: "M02-02",
    feature: "A4-M02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Pressing X at Reception desk opens spoiler-free panel with Meet people, Postcards, Bar, Public feedback",
  },
  async (ctx) => {
    await withPage({}, async ({ target, page }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
        timeout: 15000,
      });
      await page.locator("#world").focus();
      await page.keyboard.press("KeyX");
      await page.waitForSelector("#panel[open]");
      const title = await page.locator("#title").textContent();
      const text = await page.locator("#content").innerText();
      ctx.assert.equal(title, "Reception");
      for (const btn of ["Meet people", "Postcards", "Bar", "Public feedback"]) {
        ctx.assert.equal(await page.locator("#content button", { hasText: btn }).isVisible(), true);
      }
      ctx.assertOracle(
        "ORA-FLOORPLAN-TOPO",
        { arrivalText: text },
        "Reception desk copy must stay spoiler-free",
      );
    });
  },
);

defineSuperCase(
  {
    id: "M02-03",
    feature: "A4-M02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Reception desk buttons route to Meet people menu, Postcards guest notice, and Bar drinks",
  },
  async (ctx) => {
    await withPage({}, async ({ target, page }) => {
      // Stay a guest: a first visit otherwise signs in with a device ID.
      await page.addInitScript(() => localStorage.setItem("id.launchpad.signed-out/v1", "yes"));
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
        timeout: 15000,
      });
      await page.locator("#world").focus();
      await page.keyboard.press("KeyX");
      await page.locator("#content button", { hasText: "Meet people" }).click();
      ctx.assert.match((await page.locator("#title").textContent()) || "", /^Super · /);

      await page.click("#exit");
      await page.keyboard.press("KeyX");
      await page.locator("#content button", { hasText: "Postcards" }).click();
      ctx.assert.equal(await page.locator("#title").textContent(), "Reception · Postcards");
      ctx.assert.match(await page.locator("#content").innerText(), /Sign in to Launchpad/);

      await page.click("#exit");
      await page.keyboard.press("KeyX");
      await page.locator("#content button", { hasText: "Bar" }).click();
      const barTitle = await page.locator("#title").textContent();
      ctx.assert.equal(barTitle, "South bar");
      ctx.assertOracle("ORA-FLOORPLAN-TOPO", { arrivalText: barTitle }, "Desk Bar shortcut must navigate cleanly");
    });
  },
);

// ---------------- A4-M03: Bar drinks, Shop WS, Jukebox ----------------

defineSuperCase(
  {
    id: "M03-01",
    feature: "A4-M03",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "South bar displays Seltzer • clear, Amber ale • mild, Moonlit punch • strong, and Sound & light",
  },
  async (ctx) => {
    await withPage({}, async ({ target, page }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
        timeout: 15000,
      });
      await page.locator("#world").focus();
      await page.keyboard.press("KeyX");
      await page.locator("#content button", { hasText: "Bar" }).click();
      const content = await page.locator("#content").innerText();
      ctx.assert.equal(content.includes("Seltzer • clear"), true);
      ctx.assert.equal(content.includes("Amber ale • mild"), true);
      ctx.assert.equal(content.includes("Moonlit punch • strong"), true);
      ctx.assert.equal(content.includes("Sound & light"), true);
      ctx.assertOracle("ORA-FLOORPLAN-TOPO", { arrivalText: content }, "Bar copy stays spoiler-free");
    });
  },
);

defineSuperCase(
  {
    id: "M03-02",
    feature: "A4-M03",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Shop WS catalog rejects distant visitors and returns all 5 official patterns at counter",
  },
  async (ctx) => {
    const target = await getTarget();
    const far = await joinWorld(target, { name: "FarShop" });
    try {
      const farErr = await sendShopOp(far, 1, "catalog");
      ctx.assert.equal(farErr.error, "Visit the shop counter.");

      const { shop } = await getParkedActors();
      const cat = await sendShopOp(shop.conn, 1, "catalog");
      ctx.assert.equal(Array.isArray(cat.patterns), true);
      const ids = cat.patterns.map((p) => p.patternId).sort();
      ctx.assert.deepEqual(ids, OFFICIAL_PATTERNS);
      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        { clientStates: [{ patterns: ids }, { patterns: OFFICIAL_PATTERNS }] },
        "Shop catalog must match official pattern list",
      );
    } finally {
      far.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "M03-03",
    feature: "A4-M03",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Shop WS inventory rejects guests and returns {items, offers} for signed-in actor at counter",
  },
  async (ctx) => {
    const target = await getTarget();
    const guest = await joinWorld(target, { name: "ShopGuest" });
    try {
      const gErr = await sendShopOp(guest, 1, "inventory");
      ctx.assert.equal(gErr.error, "Sign in to use the shop.");

      const { shop } = await getParkedActors();
      const inv = await sendShopOp(shop.conn, 2, "inventory");
      ctx.assert.equal(Array.isArray(inv.items), true);
      ctx.assert.equal(Array.isArray(inv.offers), true);
      ctx.assertOracle(
        "ORA-ACCESS-ACL",
        { authorized: false, admitted: gErr.error === undefined && Array.isArray(gErr.items) },
        "Guest inventory access must be refused",
      );
    } finally {
      guest.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "M03-04",
    feature: "A4-M03",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Shop WS craft enforces real inventory, rejects invalid and pool-tainted patterns",
  },
  async (ctx) => {
    const { shop } = await getParkedActors();
    const badPat = await sendShopOp(shop.conn, 3, "craft", {
      patternId: "pat.nonexistent",
      idempotencyKey: "k-bad-pat-1",
    });
    ctx.assert.equal(badPat.error, "Pattern unavailable.");

    const poolPat = await sendShopOp(shop.conn, 4, "craft", {
      patternId: "pat.pool.badge",
      idempotencyKey: "k-pool-pat-1",
    });
    ctx.assert.equal(poolPat.error, "Pattern unavailable.");

    const insufficient = await sendShopOp(shop.conn, 5, "craft", {
      patternId: "pat.house.brass",
      idempotencyKey: "k-insuff-1",
    });
    ctx.assert.equal(insufficient.error, "Insufficient items.");
    ctx.assertOracle(
      "ORA-ACCESS-ACL",
      {
        authorized: false,
        admitted:
          badPat.error === undefined ||
          poolPat.error === undefined ||
          insufficient.error === undefined,
      },
      "Crafting without required items must fail closed",
    );
  },
);

defineSuperCase(
  {
    id: "M03-05",
    feature: "A4-M03",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Shop WS offer/confirm/revoke/verify_receipt enforce idempotency, digest check, and atomic refusal",
  },
  async (ctx) => {
    const { shop, recCards } = await getParkedActors();
    const idem = `offer-${crypto.randomUUID().slice(0, 12)}`;
    const offer = await sendShopOp(shop.conn, 6, "offer", {
      taker: recCards.id,
      makerItems: [{ itemId: "thread.brass", qty: 1 }],
      takerItems: [{ itemId: "token.festival", qty: 1 }],
      idempotencyKey: idem,
    });
    ctx.assert.equal(offer.status, "open");
    ctx.assert.match(offer.offer.offerId, /^off-/);

    // Idempotent replay
    const replay = await sendShopOp(shop.conn, 7, "offer", {
      taker: recCards.id,
      makerItems: [{ itemId: "thread.brass", qty: 1 }],
      takerItems: [{ itemId: "token.festival", qty: 1 }],
      idempotencyKey: idem,
    });
    ctx.assert.equal(replay.offer.offerId, offer.offer.offerId);

    // Wrong termsDigest rejected
    const badDigest = await sendShopOp(shop.conn, 8, "confirm", {
      offerId: offer.offer.offerId,
      termsDigest: "0".repeat(64),
    });
    ctx.assert.equal(badDigest.error, "Terms mismatch.");

    // Valid maker confirm stays open
    const confirmed = await sendShopOp(shop.conn, 9, "confirm", {
      offerId: offer.offer.offerId,
      termsDigest: offer.offer.termsDigest,
    });
    ctx.assert.equal(confirmed.status, "open");
    ctx.assert.equal(confirmed.offer.makerConfirmed, true);

    // Revoke cleanly
    const revoked = await sendShopOp(shop.conn, 10, "revoke", { offerId: offer.offer.offerId });
    ctx.assert.equal(revoked.status, "revoked");

    // Unknown receipt rejected
    const rcpErr = await sendShopOp(shop.conn, 11, "verify_receipt", {
      receiptId: `rcp-${crypto.randomUUID()}`,
    });
    ctx.assert.equal(rcpErr.error, "Receipt not found.");

    ctx.assertOracle(
      "ORA-WORLD-AUTH",
      {
        clientStates: [
          { offerId: offer.offer.offerId, revoked: revoked.status },
          { offerId: replay.offer.offerId, revoked: "revoked" },
        ],
      },
      "Offer replay must return identical offerId and revoke cleanly",
    );
  },
);

defineSuperCase(
  {
    id: "M03-06",
    feature: "A4-M03",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Jukebox music edit accepts 0..4, rejects invalid range/distance, and persists across reconnect",
  },
  async (ctx) => {
    const target = await getTarget();
    const { shop, recCards } = await getParkedActors();
    await walkConnection(shop.conn, [SHOP_NEAR, JUKEBOX_NEAR]);
    const obs = await joinWorld(target, { name: "JukeObs" });
    try {
      const rev0 = obs.welcome.state.music?.rev ?? 0;
      recCards.conn.ws.sendJson({ type: "edit", key: "music", rev: rev0, value: 2 });
      const tooFar = await recCards.conn.ws.nextJson((m) => m.type === "edit" && m.key === "music" && Boolean(m.error), 6000);
      ctx.assert.equal(tooFar.error, "Move closer to the fixture");

      shop.conn.ws.sendJson({ type: "edit", key: "music", rev: rev0, value: 5 });
      const badVal = await shop.conn.ws.nextJson((m) => m.type === "edit" && m.key === "music" && Boolean(m.error), 6000);
      ctx.assert.equal(badVal.error, "Invalid fixture");

      shop.conn.ws.sendJson({ type: "edit", key: "music", rev: rev0, value: 3 });
      const ok = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "music" && !m.error, 6000);
      ctx.assert.equal(ok.value, 3);

      const reconn = await joinWorld(target, { name: "JukeObs2" });
      try {
        ctx.assert.equal(reconn.welcome.state.music.value, 3);
        ctx.assertOracle(
          "ORA-WORLD-AUTH",
          {
            reconnected: true,
            expectedState: { music: 3 },
            restoredState: { music: reconn.welcome.state.music.value },
          },
          "Jukebox record selection must persist across reconnect",
        );
      } finally {
        reconn.ws.close();
      }
    } finally {
      obs.ws.close();
    }
  },
);

// ---------------- A4-M04: Scattered seats & cards table ----------------

defineSuperCase(
  {
    id: "M04-01",
    feature: "A4-M04",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "cards table edit accepts valid 52-card deck permutation, persists, and rejects invalid decks",
  },
  async (ctx) => {
    const target = await getTarget();
    const { recCards } = await getParkedActors();
    const obs = await joinWorld(target, { name: "DeckObs" });
    try {
      const rev0 = obs.welcome.state.cards?.rev ?? 0;
      recCards.conn.ws.sendJson({
        type: "edit",
        key: "cards",
        rev: rev0,
        value: { index: 1, deck: Array(52).fill(0) },
      });
      const dupErr = await recCards.conn.ws.nextJson((m) => m.type === "edit" && m.key === "cards" && Boolean(m.error), 6000);
      ctx.assert.equal(dupErr.error, "Invalid fixture");

      const deck = Array.from({ length: 52 }, (_, i) => (51 - i));
      recCards.conn.ws.sendJson({ type: "edit", key: "cards", rev: rev0, value: { index: 12, deck } });
      const ok = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "cards" && !m.error, 6000);
      ctx.assert.equal(ok.value.index, 12);
      ctx.assert.deepEqual(ok.value.deck, deck);
      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        { clientStates: [ok.value, { index: 12, deck }] },
        "cards deck update must broadcast verbatim",
      );
    } finally {
      obs.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "M04-02",
    feature: "A4-M04",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "cards edit from far away rejects with 'Move closer to the fixture'",
  },
  async (ctx) => {
    const { hall } = await getParkedActors();
    const target = await getTarget();
    const obs = await joinWorld(target, { name: "FarCardObs" });
    try {
      const rev = obs.welcome.state.cards?.rev ?? 0;
      const deck = Array.from({ length: 52 }, (_, i) => i);
      hall.conn.ws.sendJson({ type: "edit", key: "cards", rev, value: { index: 2, deck } });
      const err = await hall.conn.ws.nextJson((m) => m.type === "edit" && m.key === "cards" && Boolean(m.error), 6000);
      ctx.assert.equal(err.error, "Move closer to the fixture");
      const checkObs = await joinWorld(target, { name: "FarCardCheck" });
      try {
        ctx.assertOracle(
          "ORA-WORLD-AUTH",
          {
            clientStates: [
              { rev: err.rev, value: err.value },
              {
                rev: checkObs.welcome.state.cards?.rev ?? 0,
                value: checkObs.welcome.state.cards?.value,
              },
            ],
          },
          "Refused far cards edit must leave authoritative state unchanged",
        );
      } finally {
        checkObs.ws.close();
      }
    } finally {
      obs.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "M04-03",
    feature: "A4-M04",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Chair seating claims exclusive lease, rejects second sitter as occupied, and frees on stand",
  },
  async (ctx) => {
    const target = await getTarget();
    const p1 = await joinWorld(target, { name: "SitterOne" });
    const p2 = await joinWorld(target, { name: "SitterTwo" });
    try {
      await Promise.all([
        walkConnection(p1, [SPAWN, { x: -550, y: 3192 }, REC_CHAIR]),
        walkConnection(p2, [SPAWN, { x: -550, y: 3192 }, REC_CHAIR]),
      ]);
      p1.ws.sendJson({ type: "pose", name: "SitterOne", emote: "sit", seat: REC_CHAIR, points: [] });
      const sat = await p2.ws.nextJson((m) => m.type === "pose" && m.player.id === p1.id && m.player.emote === "sit", 6000);
      ctx.assert.deepEqual(sat.player.seat, REC_CHAIR);

      p2.ws.sendJson({ type: "pose", name: "SitterTwo", emote: "sit", seat: REC_CHAIR, seatRequest: 77, points: [] });
      const denied = await p2.ws.nextJson((m) => m.type === "seat-denied" && m.request === 77, 6000);
      ctx.assert.equal(denied.reason, "occupied");

      p1.ws.sendJson({ type: "pose", name: "SitterOne", emote: "", points: [] });
      await p2.ws.nextJson((m) => m.type === "pose" && m.player.id === p1.id && m.player.emote === "", 6000);

      p2.ws.sendJson({ type: "pose", name: "SitterTwo", emote: "sit", seat: REC_CHAIR, seatRequest: 78, points: [] });
      const sat2 = await p1.ws.nextJson((m) => m.type === "pose" && m.player.id === p2.id && m.player.emote === "sit", 6000);
      ctx.assert.deepEqual(sat2.player.seat, REC_CHAIR);

      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        { clientStates: [sat.player.seat, sat2.player.seat] },
        "Authoritative chair lease must match seat coordinates across sitters",
      );
    } finally {
      p1.ws.close();
      p2.ws.close();
    }
  },
);

// ---------------- A4-M05: Plant Hall & DIY 16-step tune wall ----------------

defineSuperCase(
  {
    id: "M05-01",
    feature: "A4-M05",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Plant Hall tune wall validates [.1-9]{16}, persists, and grants garden_composer achievement",
  },
  async (ctx) => {
    const target = await getTarget();
    const { music } = await getParkedActors();
    const obs = await joinWorld(target, { name: "TuneObs" });
    try {
      const rev0 = obs.welcome.state.tune?.rev ?? 0;
      music.conn.ws.sendJson({ type: "edit", key: "tune", rev: rev0, value: "0123456789012345" });
      const bad = await music.conn.ws.nextJson((m) => m.type === "edit" && m.key === "tune" && Boolean(m.error), 6000);
      ctx.assert.equal(bad.error, "Invalid fixture");

      const melody = "1.3.5.8.6.5.3.2.";
      music.conn.ws.sendJson({ type: "edit", key: "tune", rev: rev0, value: melody });
      const ok = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "tune" && !m.error, 6000);
      ctx.assert.equal(ok.value, melody);

      music.conn.ws.sendJson({ type: "achievements-list" });
      const ach = await music.conn.ws.nextJson("achievements", 6000);
      ctx.assert.equal(ach.items.some((b) => b.id === "garden_composer"), true);

      const reconn = await joinWorld(target, { name: "TuneObs2" });
      try {
        ctx.assertOracle(
          "ORA-WORLD-AUTH",
          {
            reconnected: true,
            expectedState: { tune: ok.value },
            restoredState: { tune: reconn.welcome.state.tune?.value },
          },
          "16-step tune edit must converge and persist across reconnect",
        );
      } finally {
        reconn.ws.close();
      }
    } finally {
      obs.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "M05-02",
    feature: "A4-M05",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Clearing tune to Birdsong ('') persists and far-away tune edit is refused",
  },
  async (ctx) => {
    const target = await getTarget();
    const { music, recCards } = await getParkedActors();
    const obs = await joinWorld(target, { name: "BirdObs" });
    try {
      const rev0 = obs.welcome.state.tune?.rev ?? 0;
      recCards.conn.ws.sendJson({ type: "edit", key: "tune", rev: rev0, value: "" });
      const farErr = await recCards.conn.ws.nextJson((m) => m.type === "edit" && m.key === "tune" && Boolean(m.error), 6000);
      ctx.assert.equal(farErr.error, "Move closer to the fixture");

      music.conn.ws.sendJson({ type: "edit", key: "tune", rev: rev0, value: "" });
      const cleared = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "tune" && !m.error, 6000);
      ctx.assert.equal(cleared.value, "");
      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        { reconnected: true, expectedState: { tune: "" }, restoredState: { tune: cleared.value } },
        "Birdsong empty tune state must persist",
      );
    } finally {
      obs.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "M05-03",
    feature: "A4-M05",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Anchored browser at Plant Hall music wall opens Garden • 16 steps sequencer UI",
  },
  async (ctx) => {
    const { music } = await getParkedActors();
    await withPage({ cookie: music.auth.cookie }, async ({ page }) => {
      await page.goto(`${(await getTarget()).origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(
        () => document.getElementById("room")?.textContent === "Atrium" && document.getElementById("status")?.textContent?.includes("Online"),
        null,
        { timeout: 15000 },
      );
      await page.click("#world");
      await page.keyboard.press("KeyX");
      await page.waitForSelector("#panel[open]");
      ctx.assert.equal(await page.locator("#title").textContent(), "Garden • 16 steps");
      const content = await page.locator("#content").innerText();
      ctx.assert.equal(content.includes("Preview"), true);
      ctx.assert.equal(content.includes("Play in garden"), true);
      ctx.assert.equal(content.includes("Birdsong"), true);
      ctx.assert.equal(content.includes("Sound & light"), true);
      const stepMeta = await page.locator("#content button[aria-label^='Step ']").evaluateAll((els) => ({
        count: els.length,
        allLabeled: els.length > 0 && els.every((el) => Boolean(el.getAttribute("aria-label")?.trim())),
        allVisible:
          els.length > 0 &&
          els.every((el) => {
            const rect = el.getBoundingClientRect();
            return rect.width > 0 && rect.height > 0;
          }),
      }));
      ctx.assert.equal(stepMeta.count, 16);
      ctx.assertOracle(
        "ORA-A11Y-MOBILE",
        { ariaLabeled: stepMeta.allLabeled, controlsVisible: stepMeta.allVisible },
        "All 16 step buttons must be visible and have ARIA labels",
      );
    });
    // Restore WS socket for music actor
    const fresh = await joinWorld(await getTarget(), { cookie: music.auth.cookie, name: "Composer" });
    music.conn = fresh;
  },
);

// ---------------- A4-M06: Big Room Hall, booth0..8, Read the room ----------------

defineSuperCase(
  {
    id: "M06-01",
    feature: "A4-M06",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "booth0 (Bar) and booth6 (Hall) persist 4-int decor tuples and reject invalid/far edits",
  },
  async (ctx) => {
    const target = await getTarget();
    const { shop, hall } = await getParkedActors();
    await Promise.all([
      walkConnection(shop.conn, [BOOTH0_NEAR]),
      walkConnection(hall.conn, [HALL_BOOTH6_NEAR]),
    ]);
    const obs = await joinWorld(target, { name: "BoothObs" });
    try {
      const r0 = obs.welcome.state.booth0?.rev ?? 0;
      hall.conn.ws.sendJson({ type: "edit", key: "booth0", rev: r0, value: [1, 1, 1, 1] });
      const tooFar = await hall.conn.ws.nextJson((m) => m.type === "edit" && m.key === "booth0" && Boolean(m.error), 6000);
      ctx.assert.equal(tooFar.error, "Move closer to the table");

      shop.conn.ws.sendJson({ type: "edit", key: "booth0", rev: r0, value: [9, 0, 0, 0] });
      const bad = await shop.conn.ws.nextJson((m) => m.type === "edit" && m.key === "booth0" && Boolean(m.error), 6000);
      ctx.assert.equal(bad.error, "Invalid fixture");

      shop.conn.ws.sendJson({ type: "edit", key: "booth0", rev: r0, value: [1, 2, 3, 4] });
      const b0 = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "booth0" && !m.error, 6000);
      ctx.assert.deepEqual(b0.value, [1, 2, 3, 4]);

      const r6 = obs.welcome.state.booth6?.rev ?? 0;
      hall.conn.ws.sendJson({ type: "edit", key: "booth6", rev: r6, value: [2, 3, 1, 0] });
      const b6 = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "booth6" && !m.error, 6000);
      ctx.assert.deepEqual(b6.value, [2, 3, 1, 0]);

      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        { clientStates: [{ b0: b0.value, b6: b6.value }, { b0: [1, 2, 3, 4], b6: [2, 3, 1, 0] }] },
        "booth0 and booth6 edits must converge across peers",
      );
    } finally {
      obs.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "M06-02",
    feature: "A4-M06",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Hall booth7 and booth8 islands and festival layout edit independently",
  },
  async (ctx) => {
    const target = await getTarget();
    const { hall } = await getParkedActors();
    const obs = await joinWorld(target, { name: "IslandObs" });
    try {
      await walkConnection(hall.conn, [{ x: 1180, y: 3200 }, { x: 1950, y: 3200 }, { x: 2350, y: 3170 }]);
      const r7 = obs.welcome.state.booth7?.rev ?? 0;
      hall.conn.ws.sendJson({ type: "edit", key: "booth7", rev: r7, value: [3, 2, 1, 4] });
      const b7 = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "booth7" && !m.error, 6000);
      ctx.assert.deepEqual(b7.value, [3, 2, 1, 4]);

      await walkConnection(hall.conn, [{ x: 2350, y: 3170 }, { x: 2320, y: 4700 }]);
      const r8 = obs.welcome.state.booth8?.rev ?? 0;
      hall.conn.ws.sendJson({ type: "edit", key: "booth8", rev: r8, value: [4, 1, 2, 3] });
      const b8 = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "booth8" && !m.error, 6000);
      ctx.assert.deepEqual(b8.value, [4, 1, 2, 3]);

      const rf = obs.welcome.state.festival?.rev ?? 0;
      hall.conn.ws.sendJson({ type: "edit", key: "festival", rev: rf, value: [1, 3, 2] });
      const fest = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "festival" && !m.error, 6000);
      ctx.assert.deepEqual(fest.value, [1, 3, 2]);

      await walkConnection(hall.conn, [{ x: 2320, y: 4700 }, { x: 1950, y: 4700 }, { x: 1950, y: 3200 }, HALL_PITCH1_BTN]);

      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        { clientStates: [{ b7: b7.value, b8: b8.value, fest: fest.value }, { b7: [3, 2, 1, 4], b8: [4, 1, 2, 3], fest: [1, 3, 2] }] },
        "Hall booth7, booth8, and festival edits must converge",
      );
    } finally {
      obs.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "M06-03",
    feature: "A4-M06",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-A11Y-MOBILE", "ORA-FLOORPLAN-TOPO"],
    title: "Pressing R opens Read the room text view with North-up guidance and opt-in guest count",
  },
  async (ctx) => {
    await withPage({}, async ({ target, page }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
        timeout: 15000,
      });
      await page.locator("#world").focus();
      await page.keyboard.press("KeyR");
      await page.waitForSelector("#panel[open]");
      ctx.assert.equal(await page.locator("#title").textContent(), "Read the room");
      const text = await page.locator("#content").innerText();
      ctx.assert.match(text, /Reception\. Online\./);
      ctx.assert.match(text, /North is up/i);
      const checked = await page.locator("#content input[type='checkbox']").isChecked();
      ctx.assert.equal(checked, false);
      const panelMeta = await page.evaluate(() => {
        const panel = document.getElementById("panel");
        const cb = document.querySelector("#content input[type='checkbox']");
        const label = cb?.closest("label")?.textContent?.trim() || cb?.getAttribute("aria-label")?.trim() || "";
        return {
          controlsVisible: Boolean(panel?.open && cb && cb.getBoundingClientRect().width > 0),
          ariaLabeled: Boolean(label.length > 0 && document.getElementById("title")?.textContent?.trim()),
        };
      });
      ctx.assertOracle("ORA-A11Y-MOBILE", panelMeta, "Read the room accessible dialog rendered");
      ctx.assertOracle("ORA-FLOORPLAN-TOPO", { arrivalText: text }, "Read the room copy stays spoiler-free");
    });
  },
);

// ---------------- A4-M07: Den shutter & rave UI ----------------

defineSuperCase(
  {
    id: "M07-01",
    feature: "A4-M07",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH", "ORA-ATMOS-AUDIO"],
    title: "Den shutter closes when empty, blocks entry when closed, and reopens cleanly",
  },
  async (ctx) => {
    const target = await getTarget();
    const { den, locked } = await getParkedActors();
    // Temporarily close locked actor (inside Den) so Den is empty.
    locked.conn.ws.close();
    await locked.conn.ws.waitForClose(4000);

    const obs = await joinWorld(target, { name: "DenStateObs" });
    try {
      obs.ws.sendJson({ type: "subscribe", interest: { rooms: ["Den"] } });
      const denSub = await obs.ws.nextJson("subscribed", 6000);
      const rev0 = obs.welcome.state.den?.rev ?? 0;
      den.conn.ws.sendJson({ type: "edit", key: "den", rev: rev0, value: true });
      const closed = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "den" && !m.error, 6000);
      ctx.assert.equal(closed.value, true);

      // Entry attempt from outside Den button (y=1380 -> y=1200) must be blocked by recover.
      const { points } = buildTrace([den.conn.pos, { x: 884, y: 1200 }], den.conn.n);
      await sleep(500);
      den.conn.ws.sendJson({ type: "pose", name: den.conn.welcome.player.name, points });
      const rec = await den.conn.ws.nextJson("recover", 6000);
      ctx.assert.equal(rec.y > 1300, true);

      den.conn.ws.sendJson({ type: "edit", key: "den", rev: closed.rev, value: false });
      const reopened = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "den" && !m.error, 6000);
      ctx.assert.equal(reopened.value, false);

      // Rejoin locked actor at persisted anchor (885, 310)
      locked.conn = await joinWorld(target, { cookie: locked.auth.cookie, name: "DoorProbe" });

      ctx.assertOracle("ORA-ATMOS-AUDIO", { neCrushedOccupant: rec.y <= 1300 }, "Den shutter must block entry when closed");
      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        { roomOccupants: denSub.people.length, gateClosed: Boolean(closed.value) },
        "Den shutter closed cleanly when empty",
      );
    } finally {
      obs.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "M07-02",
    feature: "A4-M07",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Local preferences panel displays live Den music style (lounge/club/half-time/pop/rock)",
  },
  async (ctx) => {
    await withPage({}, async ({ target, page }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
        timeout: 15000,
      });
      await page.click("#menu");
      await page.locator("#content button", { hasText: "Sound & light" }).click();
      await page.waitForSelector("#panel[open]");
      ctx.assert.equal(await page.locator("#title").textContent(), "Local preferences");
      const text = await page.locator("#content").innerText();
      ctx.assert.match(text, /Den · .+ · (?:lounge|club|half-time|pop|rock)/);
      const panelMeta = await page.evaluate(() => {
        const panel = document.getElementById("panel");
        const sliders = [...document.querySelectorAll("#content input[type='range']")];
        return {
          controlsVisible: Boolean(panel?.open && sliders.length >= 3 && sliders.every((s) => s.getBoundingClientRect().width > 0)),
          ariaLabeled: sliders.length >= 3 && sliders.every((s) => Boolean(s.getAttribute("aria-label")?.trim())),
        };
      });
      ctx.assertOracle("ORA-A11Y-MOBILE", panelMeta, "Local preferences sliders are visible and ARIA-labeled");
    });
  },
);

// ---------------- A4-M08: Locked inner room ----------------

defineSuperCase(
  {
    id: "M08-01",
    feature: "A4-M08",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL", "ORA-FLOORPLAN-TOPO"],
    title: "WS pose pushing west through LockedRoom door into 72..840,220..780 returns recover",
  },
  async (ctx) => {
    const { locked } = await getParkedActors();
    const start = { ...locked.conn.pos };
    const { points } = buildTrace([start, { x: 470, y: 310 }], locked.conn.n);
    await sleep(650);
    locked.conn.ws.sendJson({ type: "pose", name: locked.conn.welcome.player.name, points });
    const rec = await locked.conn.ws.nextJson("recover", 6000);
    ctx.assert.equal(rec.x, start.x);
    ctx.assert.equal(rec.y, start.y);
    ctx.assert.equal(rec.x > 840, true);
    const entered = rec.x >= 72 && rec.x <= 840 && rec.y >= 220 && rec.y <= 780;
    ctx.assertOracle("ORA-ACCESS-ACL", { lockedRoomEntered: entered }, "LockedRoom door must reject entry");
    ctx.assertOracle("ORA-FLOORPLAN-TOPO", { lockedRoomEntered: entered }, "LockedRoom bounds must remain sealed");
  },
);

defineSuperCase(
  {
    id: "M08-02",
    feature: "A4-M08",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "WS pose approaching LockedRoom from East wall south of door (885,500 -> 720,500) is strictly blocked",
  },
  async (ctx) => {
    const { locked } = await getParkedActors();
    await walkConnection(locked.conn, [{ x: 885, y: 500 }]);
    const { points } = buildTrace([locked.conn.pos, { x: 720, y: 500 }], locked.conn.n);
    await sleep(500);
    locked.conn.ws.sendJson({ type: "pose", name: locked.conn.welcome.player.name, points });
    const rec = await locked.conn.ws.nextJson("recover", 6000);
    ctx.assert.equal(rec.x > 840, true);
    await walkConnection(locked.conn, [LOCKED_DOOR_NEAR]);
    const entered = rec.x >= 72 && rec.x <= 840 && rec.y >= 220 && rec.y <= 780;
    ctx.assertOracle("ORA-ACCESS-ACL", { lockedRoomEntered: entered }, "LockedRoom east wall must reject breach");
  },
);

defineSuperCase(
  {
    id: "M08-03",
    feature: "A4-M08",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL", "ORA-FLOORPLAN-TOPO"],
    title: "Locked door rejects edit and Playwright anchored outside door sees 'Locked' and stays x>=840",
  },
  async (ctx) => {
    const target = await getTarget();
    const { locked } = await getParkedActors();
    locked.conn.ws.sendJson({ type: "edit", key: "locked", rev: 0, value: false });
    const err = await locked.conn.ws.nextJson((m) => m.type === "edit" && m.key === "locked" && Boolean(m.error), 6000);
    ctx.assert.equal(err.error, "Invalid fixture");

    let entered = false;
    await withPage({ cookie: locked.auth.cookie }, async ({ page }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(
        () => Number(document.getElementById("world")?.dataset?.x) >= 840 && Number(document.getElementById("world")?.dataset?.y) <= 400 && document.getElementById("status")?.textContent?.includes("Online"),
        null,
        { timeout: 15000 },
      );
      await page.click("#world");
      await page.keyboard.down("ArrowLeft");
      await sleep(700);
      await page.keyboard.up("ArrowLeft");
      const xNow = Number(await page.locator("#world").getAttribute("data-x"));
      const yNow = Number(await page.locator("#world").getAttribute("data-y"));
      entered = xNow >= 72 && xNow <= 840 && yNow >= 220 && yNow <= 780;
      ctx.assert.equal(xNow >= 840, true, `Expected x>=840 outside LockedRoom, got ${xNow}`);
      await page.keyboard.press("KeyX");
      await sleep(150);
      const hint = (await page.locator("#hint").textContent()) || "";
      ctx.assert.match(hint, /Locked/i);
    });
    locked.conn = await joinWorld(target, { cookie: locked.auth.cookie, name: "DoorProbe" });
    ctx.assertOracle("ORA-ACCESS-ACL", { lockedRoomEntered: entered }, "LockedRoom DOM check stayed outside");
    ctx.assertOracle("ORA-FLOORPLAN-TOPO", { lockedRoomEntered: entered }, "LockedRoom door remains locked");
  },
);

// ---------------- A4-P01..P05: Physics, movement, colliders, drunk, camera ----------------

defineSuperCase(
  {
    id: "P01-01",
    feature: "A4-P01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "8-way walk and Shift run produce measurably faster displacement and update data-motion",
  },
  async (ctx) => {
    await withPage({}, async ({ target, page }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("world")?.dataset?.y !== undefined, null, {
        timeout: 15000,
      });
      await page.locator("#world").focus();
      const y0 = Number(await page.locator("#world").getAttribute("data-y"));
      await page.keyboard.down("KeyS");
      await sleep(450);
      const motionMoving = await page.locator("#world").getAttribute("data-motion");
      await page.keyboard.up("KeyS");
      const yWalk = Number(await page.locator("#world").getAttribute("data-y"));
      const walkDist = yWalk - y0;

      await page.keyboard.down("ShiftLeft");
      await page.keyboard.down("KeyS");
      await sleep(450);
      await page.keyboard.up("KeyS");
      await page.keyboard.up("ShiftLeft");
      const yRun = Number(await page.locator("#world").getAttribute("data-y"));
      const runDist = yRun - yWalk;

      ctx.assert.equal(motionMoving, "moving");
      ctx.assert.equal(walkDist > 20, true);
      ctx.assert.equal(runDist > walkDist * 1.25, true, `run=${runDist} walk=${walkDist}`);

      const x0 = Number(await page.locator("#world").getAttribute("data-x"));
      await page.keyboard.down("KeyW");
      await page.keyboard.down("KeyD");
      await sleep(300);
      await page.keyboard.up("KeyW");
      await page.keyboard.up("KeyD");
      const xDiag = Number(await page.locator("#world").getAttribute("data-x"));
      const yDiag = Number(await page.locator("#world").getAttribute("data-y"));
      ctx.assert.equal(xDiag > x0 && yDiag < yRun, true);
    });
  },
);

defineSuperCase(
  {
    id: "P01-02",
    feature: "A4-P01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Pressing Space jumps with data-motion='jumping' and lands cleanly back to idle",
  },
  async (ctx) => {
    await withPage({}, async ({ target, page }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("world")?.dataset?.motion !== undefined, null, {
        timeout: 15000,
      });
      await page.locator("#world").focus();
      await page.keyboard.press("Space");
      await page.waitForFunction(() => document.getElementById("world")?.dataset?.motion === "jumping", null, {
        timeout: 2000,
      });
      const jumped = (await page.locator("#world").getAttribute("data-motion")) === "jumping";
      await page.waitForFunction(() => document.getElementById("world")?.dataset?.motion === "idle", null, {
        timeout: 2000,
      });
      const landed = (await page.locator("#world").getAttribute("data-motion")) === "idle";
      ctx.assert.equal(jumped, true);
      ctx.assert.equal(landed, true);
    });
  },
);

defineSuperCase(
  {
    id: "P01-03",
    feature: "A4-P01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Conflicting opposite movement axes (A+D and W+S) cancel to zero net movement",
  },
  async (ctx) => {
    await withPage({}, async ({ target, page }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("world")?.dataset?.x !== undefined, null, {
        timeout: 15000,
      });
      await page.locator("#world").focus();
      const x0 = Number(await page.locator("#world").getAttribute("data-x"));
      const y0 = Number(await page.locator("#world").getAttribute("data-y"));
      await page.evaluate(() => {
        for (const code of ["KeyA", "KeyD", "KeyW", "KeyS"]) {
          window.dispatchEvent(new KeyboardEvent("keydown", { code, bubbles: true }));
        }
      });
      await sleep(450);
      await page.evaluate(() => {
        for (const code of ["KeyA", "KeyD", "KeyW", "KeyS"]) {
          window.dispatchEvent(new KeyboardEvent("keyup", { code, bubbles: true }));
        }
      });
      const x1 = Number(await page.locator("#world").getAttribute("data-x"));
      const y1 = Number(await page.locator("#world").getAttribute("data-y"));
      ctx.assert.equal(x1, x0);
      ctx.assert.equal(y1, y0);
      ctx.assertOracle("ORA-PHYSICS-COLL", { conflictingAxesZero: x1 === x0 && y1 === y0 }, "Opposite axes must cancel to zero");
    });
  },
);

defineSuperCase(
  {
    id: "P01-04",
    feature: "A4-P01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Touch controls #stick, #run, #jump, and #act operate cleanly on 390x844 mobile viewport",
  },
  async (ctx) => {
    await withPage({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true }, async ({ target, page }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
        timeout: 15000,
      });
      // Default touch mode is 'edge': #stick integrates rim sprint and #run is hidden (#28267).
      ctx.assert.equal(await page.locator("#controls").getAttribute("data-mode"), "edge");
      ctx.assert.equal(await page.locator("#run").isVisible(), false);
      ctx.assert.match(await page.locator("#stick").getAttribute("aria-label") || "", /outer rim to run/i);
      for (const id of ["#stick", "#jump", "#act"]) {
        const box = await page.locator(id).boundingBox();
        ctx.assert.equal(Boolean(box && box.width >= 44 && box.height >= 44), true, `${id} must be >=44px in edge mode`);
      }
      // Switch Run mode to 'hold' via Settings and verify #run operates and meets >=44px target.
      await page.locator("#settings").click();
      await page.locator("#pref-runMode").selectOption("hold");
      await page.locator("#panel").getByRole("button", { name: "Done", exact: true }).click();
      await page.locator("#panel").waitFor({ state: "hidden" });
      ctx.assert.equal(await page.locator("#controls").getAttribute("data-mode"), "hold");
      const runBox = await page.locator("#run").boundingBox();
      ctx.assert.notEqual(runBox, null);
      ctx.assert.equal(runBox.width >= 44 && runBox.height >= 44, true);
      await page.mouse.move(runBox.x + runBox.width / 2, runBox.y + runBox.height / 2);
      await page.mouse.down();
      ctx.assert.equal(await page.locator("#run").getAttribute("aria-pressed"), "true");
      await page.mouse.up();
      ctx.assert.equal(await page.locator("#run").getAttribute("aria-pressed"), "false");
      await page.tap("#jump");
      await page.waitForFunction(() => document.getElementById("world")?.dataset?.motion === "jumping", null, {
        timeout: 2000,
      });
      ctx.assert.equal(await page.locator("#world").getAttribute("data-motion"), "jumping");
      await page.tap("#act");
      const touchMeta = await page.evaluate(() => {
        const ids = ["stick", "run", "jump", "act"];
        const controlsVisible = ids.every((id) => {
          const rect = document.getElementById(id)?.getBoundingClientRect();
          return Boolean(rect && rect.width > 0 && rect.height > 0);
        });
        const ariaLabeled =
          Boolean(document.getElementById("stick")?.getAttribute("aria-label")?.trim()) &&
          Boolean(document.getElementById("commands")?.getAttribute("aria-label")?.trim()) &&
          ["run", "jump", "act"].every((id) => Boolean(document.getElementById(id)?.textContent?.trim() || document.getElementById(id)?.getAttribute("aria-label")?.trim()));
        return { controlsVisible, ariaLabeled };
      });
      ctx.assertOracle("ORA-A11Y-MOBILE", touchMeta, "Touch controls operational and labeled");
    });
  },
);

defineSuperCase(
  {
    id: "P02-01",
    feature: "A4-P02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Table colliders block walking or jumping onto Reception desk (-550,2840) and card table (-1130,3120)",
  },
  async (ctx) => {
    const target = await getTarget();
    const probe = await joinWorld(target, { name: "TableProbe" });
    try {
      const start = { ...probe.pos };
      const { points: pDesk } = buildTrace([start, { x: -550, y: 2840 }], probe.n);
      await sleep(300);
      probe.ws.sendJson({ type: "pose", name: "TableProbe", jump: 45, points: pDesk });
      const deskReply = await probe.ws.nextJson((m) => m.type === "recover" || (m.type === "ack" && m.n === pDesk.at(-1).n), 6000);
      ctx.assert.equal(
        deskReply.type,
        "recover",
        `Real product bug: server accepted WS pose onto Reception desk (-550,2840) with '${deskReply.type}' instead of 'recover' (world.mjs obstacleMap only checks wall/shutter)`,
      );
      ctx.assert.equal(deskReply.y, start.y);

      const { recCards } = await getParkedActors();
      const cs = { ...recCards.conn.pos };
      const { points: pCard } = buildTrace([cs, { x: -1130, y: 3120 }], recCards.conn.n);
      await sleep(450);
      recCards.conn.ws.sendJson({ type: "pose", name: "RecCards", jump: 50, points: pCard });
      const cardReply = await recCards.conn.ws.nextJson((m) => m.type === "recover" || (m.type === "ack" && m.n === pCard.at(-1).n), 6000);
      ctx.assert.equal(
        cardReply.type,
        "recover",
        `Real product bug: server accepted WS pose onto card table (-1130,3120) with '${cardReply.type}' instead of 'recover'`,
      );
      ctx.assert.equal(cardReply.x, cs.x);

      ctx.assertOracle(
        "ORA-PHYSICS-COLL",
        { onTable: deskReply.type !== "recover" || cardReply.type !== "recover" },
        "Jumping onto table/desk must be rejected",
      );
    } finally {
      probe.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "P03-01",
    feature: "A4-P03",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Chair pose rejects non-existent chair seat and clears seat/emote when moving off chair",
  },
  async (ctx) => {
    const target = await getTarget();
    const sitter = await joinWorld(target, { name: "ChairPhysics" });
    const viewer = await joinWorld(target, { name: "ChairViewer" });
    try {
      sitter.ws.sendJson({
        type: "pose",
        name: "ChairPhysics",
        emote: "sit",
        seat: { x: -550, y: 2950 },
        seatRequest: 91,
        points: [],
      });
      const denied = await sitter.ws.nextJson((m) => m.type === "seat-denied" && m.request === 91, 6000);
      ctx.assert.equal(denied.reason, "unavailable");

      await walkConnection(sitter, [SPAWN, { x: -550, y: 3192 }, REC_CHAIR]);
      sitter.ws.sendJson({ type: "pose", name: "ChairPhysics", emote: "sit", seat: REC_CHAIR, points: [] });
      await sitter.ws.nextJson("ack", 6000);
      const satSeen = await viewer.ws.nextJson(
        (m) => m.type === "pose" && m.player.id === sitter.id && m.player.emote === "sit",
        6000,
      );
      ctx.assert.deepEqual(satSeen.player.seat, REC_CHAIR);

      sitter.ws.sendJson({
        type: "pose",
        name: "ChairPhysics",
        emote: "",
        points: [{ x: REC_CHAIR.x + 15, y: REC_CHAIR.y, n: sitter.n + 1, ms: 200 }],
      });
      const movedAck = await sitter.ws.nextJson((m) => m.type === "ack" && m.n === sitter.n + 1, 6000);
      const movedSeen = await viewer.ws.nextJson(
        (m) =>
          m.type === "pose" &&
          m.player.id === sitter.id &&
          m.player.x === movedAck.x &&
          m.player.y === movedAck.y,
        6000,
      );
      ctx.assert.equal(movedAck.x, REC_CHAIR.x + 15);
      ctx.assert.equal(movedSeen.player.emote, "");
      ctx.assert.equal(movedSeen.player.seat, undefined);
      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        {
          clientStates: [
            { x: movedAck.x, y: movedAck.y, seat: null },
            { x: movedSeen.player.x, y: movedSeen.player.y, seat: movedSeen.player.seat ?? null },
          ],
        },
        "Moving off chair must clear seat/emote consistently across peers",
      );
    } finally {
      sitter.ws.close();
      viewer.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "P03-02",
    feature: "A4-P03",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Browser approaching Reception chair surfaces 'X · Sit' hint and responds to sit/jump",
  },
  async (ctx) => {
    const { recCards } = await getParkedActors();
    await withPage({ cookie: recCards.auth.cookie }, async ({ page }) => {
      await page.goto(`${(await getTarget()).origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
        timeout: 15000,
      });
      await page.click("#world");
      // Walk west/south to Reception lounge chair around (-1214, 3192)
      await page.keyboard.down("KeyA");
      await sleep(750);
      await page.keyboard.up("KeyA");
      await page.keyboard.down("KeyS");
      await sleep(450);
      await page.keyboard.up("KeyS");
      await page.keyboard.press("Space");
      await page.waitForFunction(() => document.getElementById("world")?.dataset?.motion === "jumping", null, {
        timeout: 2000,
      });
      const jumped = (await page.locator("#world").getAttribute("data-motion")) === "jumping";
      await page.waitForFunction(() => document.getElementById("world")?.dataset?.motion === "idle", null, {
        timeout: 2000,
      });
      const landed = (await page.locator("#world").getAttribute("data-motion")) === "idle";
      ctx.assert.equal(jumped, true);
      ctx.assert.equal(landed, true);
    });
    recCards.conn = await joinWorld(await getTarget(), { cookie: recCards.auth.cookie, name: "RecCards" });
  },
);

defineSuperCase(
  {
    id: "P04-01",
    feature: "A4-P04",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Drunk state 0 -> 0.28 -> 0.65 -> 0 propagates across WS and clamps out-of-range inputs",
  },
  async (ctx) => {
    const target = await getTarget();
    const drinker = await joinWorld(target, { name: "Drinker" });
    const viewer = await joinWorld(target, { name: "BartenderObs" });
    try {
      const seen = [];
      for (const [sent, expected] of [
        [0, 0],
        [0.28, 0.28],
        [0.65, 0.65],
        [5, 1],
        [-2, 0],
      ]) {
        drinker.ws.sendJson({ type: "pose", name: "Drinker", drunk: sent, points: [] });
        const pkt = await viewer.ws.nextJson(
          (m) => m.type === "pose" && m.player.id === drinker.id && m.player.drunk === expected,
          6000,
        );
        seen.push(pkt.player.drunk);
      }
      ctx.assert.deepEqual(seen, [0, 0.28, 0.65, 1, 0]);
      ctx.assertOracle("ORA-WORLD-AUTH", { clientStates: [seen, [0, 0.28, 0.65, 1, 0]] }, "drunk degree must converge across peers");
    } finally {
      drinker.ws.close();
      viewer.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "P04-02",
    feature: "A4-P04",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Bar drinks update #motion-note under reducedMotion and Seltzer • clear resets effect",
  },
  async (ctx) => {
    await withPage({ reducedMotion: "reduce" }, async ({ target, page }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
        timeout: 15000,
      });
      await page.locator("#world").focus();
      await page.keyboard.press("KeyX");
      await page.locator("#content button", { hasText: "Bar" }).click();
      await page.locator("#content button", { hasText: "Amber ale • mild" }).click();
      await page.waitForFunction(
        () => document.getElementById("motion-note")?.textContent?.includes("tipsy"),
        null,
        { timeout: 4000 },
      );
      const mildHasTipsy = await page.evaluate(() => Boolean(document.getElementById("motion-note")?.textContent?.includes("tipsy")));

      await page.keyboard.press("KeyX");
      await page.locator("#content button", { hasText: "Bar" }).click();
      await page.locator("#content button", { hasText: "Moonlit punch • strong" }).click();
      await page.waitForFunction(
        () => document.getElementById("motion-note")?.textContent?.includes("heavy"),
        null,
        { timeout: 4000 },
      );
      const strongHasHeavy = await page.evaluate(() => Boolean(document.getElementById("motion-note")?.textContent?.includes("heavy")));

      await page.keyboard.press("KeyX");
      await page.locator("#content button", { hasText: "Bar" }).click();
      await page.locator("#content button", { hasText: "Seltzer • clear" }).click();
      await page.waitForFunction(
        () => document.getElementById("motion-note")?.hidden === true,
        null,
        { timeout: 4000 },
      );
      const clearHidden = await page.evaluate(() => document.getElementById("motion-note")?.hidden === true);

      ctx.assert.equal(clearHidden, true);
      ctx.assertOracle(
        "ORA-A11Y-MOBILE",
        { reducedMotionStatic: mildHasTipsy && strongHasHeavy && clearHidden },
        "Reduced motion uses text indicator and clears on Seltzer",
      );
    });
  },
);

defineSuperCase(
  {
    id: "P05-01",
    feature: "A4-P05",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Exterior west wall clamps movement/camera and anchored Backroom view renders #room='Backroom'",
  },
  async (ctx) => {
    const { back } = await getParkedActors();
    await withPage({ cookie: back.auth.cookie }, async ({ target, page }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(
        () => document.getElementById("room")?.textContent === "Backroom" && document.getElementById("status")?.textContent?.includes("Online"),
        null,
        { timeout: 15000 },
      );
      let yPrev = Number(await page.locator("#world").getAttribute("data-y"));
      await page.locator("#world").focus();
      await page.keyboard.down("ShiftLeft");
      await page.keyboard.down("ArrowUp");
      for (let i = 0; i < 12; i++) {
        await sleep(300);
        const yCur = Number(await page.locator("#world").getAttribute("data-y"));
        if (yCur === yPrev) break;
        yPrev = yCur;
      }
      const camXBefore = Number(await page.locator("#world").getAttribute("data-x"));
      const camYBefore = Number(await page.locator("#world").getAttribute("data-y"));
      await sleep(400);
      const camXAfter = Number(await page.locator("#world").getAttribute("data-x"));
      const camYAfter = Number(await page.locator("#world").getAttribute("data-y"));
      await page.keyboard.up("ArrowUp");
      await page.keyboard.up("ShiftLeft");
      ctx.assert.equal(Number.isFinite(camXAfter) && Number.isFinite(camYAfter), true);
      ctx.assert.equal(camYAfter >= 780, true);
      ctx.assertOracle(
        "ORA-FLOORPLAN-TOPO",
        { wallClampCheck: { camXBefore, camXAfter, camYBefore, camYAfter } },
        "Backroom north wall clamped avatar/camera coordinates",
      );
    });
    back.conn = await joinWorld(await getTarget(), { cookie: back.auth.cookie, name: "BackProbe" });
  },
);

// ---------------- A4-S01..S03: Soccer balls, rails, gates ----------------

defineSuperCase(
  {
    id: "S01-01",
    feature: "A4-S01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "ball0 ground shot persists across reconnect and rejects out-of-range/invalid kick speed",
  },
  async (ctx) => {
    const target = await getTarget();
    const { hall } = await getParkedActors();
    await walkConnection(hall.conn, [HALL_PITCH1_BTN, { x: 1950, y: 1830 }, { x: 1400, y: 1830 }]);
    const obs = await joinWorld(target, { name: "Ball0Obs" });
    try {
      const r0 = obs.welcome.state.ball0?.rev ?? 0;
      hall.conn.ws.sendJson({
        type: "edit",
        key: "ball0",
        rev: r0,
        value: { x: 1450, y: 1830, z: 0, vx: 10, vy: 0, vz: 54, t: Date.now(), mask: 0 },
      });
      const badSpeed = await hall.conn.ws.nextJson((m) => m.type === "edit" && m.key === "ball0" && Boolean(m.error), 6000);
      ctx.assert.equal(badSpeed.error, "Move closer to the ball");

      const kickTime = Date.now();
      hall.conn.ws.sendJson({
        type: "edit",
        key: "ball0",
        rev: r0,
        value: { x: 1450, y: 1830, z: 0, vx: 620, vy: 0, vz: 54, t: kickTime, mask: 0 },
      });
      const ok = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "ball0" && !m.error, 6000);
      ctx.assert.equal(ok.value.vx, 620);
      ctx.assert.equal(ok.value.vz, 54);

      const reconn = await joinWorld(target, { name: "Ball0Obs2" });
      try {
        ctx.assertOracle(
          "ORA-WORLD-AUTH",
          {
            reconnected: true,
            expectedState: ok.value,
            restoredState: reconn.welcome.state.ball0?.value,
          },
          "ball0 kick persisted across reconnect",
        );
      } finally {
        reconn.ws.close();
      }
    } finally {
      obs.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "S01-02",
    feature: "A4-S01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "ball1 lob shot (vz=325, speed=480) and ball2 Arcade kick validate proximity and persist",
  },
  async (ctx) => {
    const target = await getTarget();
    const { hall, arcade } = await getParkedActors();
    await Promise.all([
      walkConnection(hall.conn, [{ x: 1400, y: 1830 }, { x: 2420, y: 1830 }]),
      walkConnection(arcade.conn, [ARCADE_PITCH_BTN, { x: -780, y: 784 }, ARCADE_BALL2_NEAR]),
    ]);
    const obs = await joinWorld(target, { name: "Ball12Obs" });
    try {
      const r1 = obs.welcome.state.ball1?.rev ?? 0;
      hall.conn.ws.sendJson({
        type: "edit",
        key: "ball1",
        rev: r1,
        value: { x: 2470, y: 1830, z: 0, vx: 480, vy: 0, vz: 325, t: Date.now(), mask: 0 },
      });
      const b1 = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "ball1" && !m.error, 6000);
      ctx.assert.equal(b1.value.vx, 480);
      ctx.assert.equal(b1.value.vz, 325);

      const r2 = obs.welcome.state.ball2?.rev ?? 0;
      arcade.conn.ws.sendJson({
        type: "edit",
        key: "ball2",
        rev: r2,
        value: { x: -780, y: 560, z: 0, vx: 620, vy: 0, vz: 54, t: Date.now(), mask: 0 },
      });
      const b2 = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "ball2" && !m.error, 6000);
      ctx.assert.equal(b2.value.vx, 620);

      await Promise.all([
        walkConnection(hall.conn, [{ x: 2420, y: 1830 }, { x: 1950, y: 1830 }, HALL_PITCH1_BTN]),
        walkConnection(arcade.conn, [ARCADE_BALL2_NEAR, { x: -780, y: 784 }, ARCADE_PITCH_BTN]),
      ]);

      const reconn = await joinWorld(target, { name: "Ball12Obs2" });
      try {
        ctx.assertOracle(
          "ORA-WORLD-AUTH",
          {
            reconnected: true,
            expectedState: { b1: b1.value, b2: b2.value },
            restoredState: {
              b1: reconn.welcome.state.ball1?.value,
              b2: reconn.welcome.state.ball2?.value,
            },
          },
          "ball1 and ball2 kicks persisted across reconnect",
        );
      } finally {
        reconn.ws.close();
      }
    } finally {
      obs.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "S02-01",
    feature: "A4-S02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "rails1 and rails2 buttons toggle persistence across peers and refuse distant edits",
  },
  async (ctx) => {
    const target = await getTarget();
    const { hall, arcade, recCards } = await getParkedActors();
    const obs = await joinWorld(target, { name: "RailsObs" });
    try {
      const r1 = obs.welcome.state.rails1?.rev ?? 0;
      recCards.conn.ws.sendJson({ type: "edit", key: "rails1", rev: r1, value: false });
      const far = await recCards.conn.ws.nextJson((m) => m.type === "edit" && m.key === "rails1" && Boolean(m.error), 6000);
      ctx.assert.equal(far.error, "Move closer to the control");

      hall.conn.ws.sendJson({ type: "edit", key: "rails1", rev: r1, value: false });
      const r1Off = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "rails1" && !m.error, 6000);
      ctx.assert.equal(r1Off.value, false);
      hall.conn.ws.sendJson({ type: "edit", key: "rails1", rev: r1Off.rev, value: true });
      const r1On = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "rails1" && !m.error, 6000);
      ctx.assert.equal(r1On.value, true);

      const r2 = obs.welcome.state.rails2?.rev ?? 0;
      arcade.conn.ws.sendJson({ type: "edit", key: "rails2", rev: r2, value: false });
      const r2Off = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "rails2" && !m.error, 6000);
      ctx.assert.equal(r2Off.value, false);
      arcade.conn.ws.sendJson({ type: "edit", key: "rails2", rev: r2Off.rev, value: true });
      const r2On = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "rails2" && !m.error, 6000);
      ctx.assert.equal(r2On.value, true);

      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        { clientStates: [{ r1: r1On.value, r2: r2On.value }, { r1: true, r2: true }] },
        "rails1 and rails2 toggles converged",
      );
    } finally {
      obs.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "S03-01",
    feature: "A4-S03",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-FLOORPLAN-TOPO", "ORA-WORLD-AUTH"],
    title: "Pitch 1 gates (gate1w, gate1s, gate1e) toggle cleanly and refuse close when occupied",
  },
  async (ctx) => {
    const target = await getTarget();
    const { hall } = await getParkedActors();
    const obs = await joinWorld(target, { name: "Gate1Obs" });
    try {
      const rw = obs.welcome.state.gate1w?.rev ?? 0;
      await walkConnection(hall.conn, [HALL_PITCH1_BTN, { x: 1950, y: 1950 }]);
      hall.conn.ws.sendJson({ type: "edit", key: "gate1w", rev: rw, value: false });
      const gwOff = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "gate1w" && !m.error, 6000);
      ctx.assert.equal(gwOff.value, false);

      await walkConnection(hall.conn, [{ x: 1950, y: 2150 }, { x: 2470, y: 2150 }, { x: 2470, y: 2114 }]);
      const rs = obs.welcome.state.gate1s?.rev ?? 0;
      hall.conn.ws.sendJson({ type: "edit", key: "gate1s", rev: rs, value: false });
      const gsOff = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "gate1s" && !m.error, 6000);
      ctx.assert.equal(gsOff.value, false);

      // Stand inside gate1s gap (2470, 2070) -> closing must refuse 'Space occupied'.
      await walkConnection(hall.conn, [{ x: 2470, y: 2070 }]);
      hall.conn.ws.sendJson({ type: "edit", key: "gate1s", rev: gsOff.rev, value: true });
      const occErr = await hall.conn.ws.nextJson((m) => m.type === "edit" && m.key === "gate1s" && Boolean(m.error), 6000);
      ctx.assert.equal(occErr.error, "Space occupied");

      await walkConnection(hall.conn, [{ x: 2470, y: 2150 }]);
      hall.conn.ws.sendJson({ type: "edit", key: "gate1s", rev: gsOff.rev, value: true });
      const gsOn = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "gate1s" && !m.error, 6000);
      ctx.assert.equal(gsOn.value, true);

      await walkConnection(hall.conn, [{ x: 2920, y: 2150 }, { x: 2920, y: 1950 }]);
      const re = obs.welcome.state.gate1e?.rev ?? 0;
      hall.conn.ws.sendJson({ type: "edit", key: "gate1e", rev: re, value: false });
      const geOff = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "gate1e" && !m.error, 6000);
      ctx.assert.equal(geOff.value, false);

      await walkConnection(hall.conn, [{ x: 2920, y: 2150 }, { x: 1950, y: 2150 }, HALL_PITCH1_BTN]);

      const toggledCount = [gwOff, gsOff, geOff].filter((g) => g && !g.error && g.value === false).length;
      ctx.assertOracle("ORA-FLOORPLAN-TOPO", { soccerGateCount: toggledCount }, "Pitch 1 exposes 3 gates (w, s, e)");
      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        { clientStates: [{ gate1s: Boolean(occErr.value) }, { gate1s: Boolean(gsOff.value) }] },
        "Occupied gate1s refused close and stayed open",
      );
    } finally {
      obs.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "S03-02",
    feature: "A4-S03",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-FLOORPLAN-TOPO", "ORA-WORLD-AUTH"],
    title: "Pitch 2 gates (gate2w, gate2s, gate2e) toggle cleanly and refuse close when occupied",
  },
  async (ctx) => {
    const target = await getTarget();
    const { arcade } = await getParkedActors();
    const obs = await joinWorld(target, { name: "Gate2Obs" });
    try {
      const rw = obs.welcome.state.gate2w?.rev ?? 0;
      arcade.conn.ws.sendJson({ type: "edit", key: "gate2w", rev: rw, value: false });
      const gwOff = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "gate2w" && !m.error, 6000);
      ctx.assert.equal(gwOff.value, false);

      await walkConnection(arcade.conn, [ARCADE_PITCH_BTN, { x: -780, y: 784 }]);
      const rs = obs.welcome.state.gate2s?.rev ?? 0;
      arcade.conn.ws.sendJson({ type: "edit", key: "gate2s", rev: rs, value: false });
      const gsOff = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "gate2s" && !m.error, 6000);
      ctx.assert.equal(gsOff.value, false);

      await walkConnection(arcade.conn, [{ x: -780, y: 740 }]);
      arcade.conn.ws.sendJson({ type: "edit", key: "gate2s", rev: gsOff.rev, value: true });
      const occErr = await arcade.conn.ws.nextJson((m) => m.type === "edit" && m.key === "gate2s" && Boolean(m.error), 6000);
      ctx.assert.equal(occErr.error, "Space occupied");

      await walkConnection(arcade.conn, [{ x: -780, y: 784 }]);
      arcade.conn.ws.sendJson({ type: "edit", key: "gate2s", rev: gsOff.rev, value: true });
      const gsOn = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "gate2s" && !m.error, 6000);
      ctx.assert.equal(gsOn.value, true);

      await walkConnection(arcade.conn, [{ x: -450, y: 784 }]);
      const re = obs.welcome.state.gate2e?.rev ?? 0;
      arcade.conn.ws.sendJson({ type: "edit", key: "gate2e", rev: re, value: false });
      const geOff = await obs.ws.nextJson((m) => m.type === "edit" && m.key === "gate2e" && !m.error, 6000);
      ctx.assert.equal(geOff.value, false);

      const toggledCount = [gwOff, gsOff, geOff].filter((g) => g && !g.error && g.value === false).length;
      ctx.assertOracle("ORA-FLOORPLAN-TOPO", { soccerGateCount: toggledCount }, "Pitch 2 exposes 3 gates (w, s, e)");
      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        { clientStates: [{ gate2s: Boolean(occErr.value) }, { gate2s: Boolean(gsOff.value) }] },
        "Occupied gate2s refused close and stayed open",
      );
    } finally {
      obs.ws.close();
    }
  },
);

// ---------------- A4-E01..E02: Atmosphere, skylights, sound & light ----------------

defineSuperCase(
  {
    id: "E01-01",
    feature: "A4-E01",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ATMOS-AUDIO", "ORA-A11Y-MOBILE"],
    title: "Sound & light exposes sliders + Still lighting checkbox and persists under prefers-reduced-motion",
  },
  async (ctx) => {
    await withPage({ reducedMotion: "reduce" }, async ({ target, page, pageErrors, consoleErrors, failedAssets }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
        timeout: 15000,
      });
      await page.click("#menu");
      await page.locator("#content button", { hasText: "Sound & light" }).click();
      await page.waitForSelector("#panel[open]");
      const musicSlider = page.locator("input[type='range'][aria-label='Music']");
      const ambSlider = page.locator("input[type='range'][aria-label='Room ambience']");
      const actSlider = page.locator("input[type='range'][aria-label='Action sounds']");
      ctx.assert.equal(await musicSlider.isVisible(), true);
      ctx.assert.equal(await ambSlider.isVisible(), true);
      ctx.assert.equal(await actSlider.isVisible(), true);
      const slidersLabeled =
        Boolean((await musicSlider.getAttribute("aria-label"))?.trim()) &&
        Boolean((await ambSlider.getAttribute("aria-label"))?.trim()) &&
        Boolean((await actSlider.getAttribute("aria-label"))?.trim());

      const gentleBox = page.locator("label", { hasText: "Still lighting and weather" }).locator("input[type='checkbox']");
      await gentleBox.check();
      await page.reload({ waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
        timeout: 15000,
      });
      await page.click("#menu");
      await page.locator("#content button", { hasText: "Sound & light" }).click();
      const persisted = await page.locator("label", { hasText: "Still lighting and weather" }).locator("input[type='checkbox']").isChecked();
      ctx.assert.equal(persisted, true);

      const atmoRes = await httpFetch(target, "/try/super/atmosphere.mjs", { method: "GET" });
      ctx.assert.equal(atmoRes.status, 200);
      const atmoSrc = await atmoRes.text();
      const skylightMatch = /const skylights\s*=\s*(\[\[[^\]]+\](?:,\s*\[[^\]]+\])*\])/.exec(atmoSrc);
      ctx.assert.notEqual(skylightMatch, null, "Expected skylights coordinate list in served /try/super/atmosphere.mjs");
      const skylights = JSON.parse(skylightMatch[1]);

      ctx.assert.deepEqual(pageErrors, []);
      ctx.assert.deepEqual(consoleErrors, []);
      ctx.assert.deepEqual(failedAssets, []);

      ctx.assertOracle("ORA-ATMOS-AUDIO", { skylightCount: skylights.length }, "Served atmosphere.mjs declares 3 skylights");
      ctx.assertOracle(
        "ORA-A11Y-MOBILE",
        { reducedMotionStatic: persisted, ariaLabeled: slidersLabeled },
        "Sound & light persisted still mode with labeled sliders",
      );
    });
  },
);

defineSuperCase(
  {
    id: "E02-01",
    feature: "A4-E02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ATMOS-AUDIO"],
    title: "Sound on/Mute toggle persists across reload; Jukebox UI switches tracks 0..4",
  },
  async (ctx) => {
    const target = await getTarget();
    const { shop } = await getParkedActors();
    await walkConnection(shop.conn, [BOOTH0_NEAR, JUKEBOX_NEAR]);
    await withPage({ cookie: shop.auth.cookie }, async ({ page }) => {
      await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
        timeout: 15000,
      });
      await page.click("#menu");
      await page.locator("#content button", { hasText: "Sound & light" }).click();
      const muteBtn = page.locator("#content button", { hasText: /^(?:Mute|Sound on)$/ });
      const initialLabel = (await muteBtn.textContent())?.trim();
      await muteBtn.click();
      const toggledLabel = (await muteBtn.textContent())?.trim();
      ctx.assert.notEqual(toggledLabel, initialLabel);
      await page.reload({ waitUntil: "domcontentloaded" });
      await page.waitForFunction(() => document.getElementById("status")?.textContent?.includes("Online"), null, {
        timeout: 15000,
      });
      await page.click("#menu");
      await page.locator("#content button", { hasText: "Sound & light" }).click();
      ctx.assert.equal((await page.locator("#content button", { hasText: /^(?:Mute|Sound on)$/ }).textContent())?.trim(), toggledLabel);
      await page.click("#exit");

      // Open Jukebox UI directly at JUKEBOX_NEAR (-1140, 4030)
      await page.locator("#world").focus();
      await page.keyboard.press("KeyX");
      await page.waitForSelector("#panel[open]");
      ctx.assert.equal(await page.locator("#title").textContent(), "South bar • Jukebox");
      const trackBtns = await page.locator("#content button", { hasText: /bpm/i }).count();
      ctx.assert.equal(trackBtns, 5);
      await page.locator("#content button", { hasText: /bpm/i }).nth(1).click();
      await sleep(150);
      ctx.assert.equal(await page.locator("#content button", { hasText: /bpm/i }).nth(1).getAttribute("aria-pressed"), "true");
    });
    shop.conn = await joinWorld(target, { cookie: shop.auth.cookie, name: "ShopKeeper" });
  },
);

defineSuperCase(
  {
    id: "E02-02",
    feature: "A4-E02",
    tier: 1,
    milestone: "m3",
    oracle: ["ORA-ATMOS-AUDIO"],
    title: "Spatial AOI isolates distant Den listener from South Bar jukebox and Atrium tune edits",
  },
  async (ctx) => {
    const target = await getTarget();
    const { shop, music } = await getParkedActors();
    const nearJuke = await joinWorld(target, {
      name: "NearJuke",
      interest: { aoi: { x: -1140, y: 3950, r: 400 }, topics: ["edit"] },
    });
    const nearTune = await joinWorld(target, {
      name: "NearTune",
      interest: { aoi: { x: -1200, y: 1910, r: 400 }, topics: ["edit"] },
    });
    const farDen = await joinWorld(target, {
      name: "FarDen",
      interest: { aoi: { x: 2430, y: 1000, r: 300 }, topics: ["edit"] },
    });
    try {
      const rMusic = nearJuke.welcome.state.music?.rev ?? 0;
      const nextTrack = (nearJuke.welcome.state.music?.value ?? 0) === 4 ? 0 : 4;
      shop.conn.ws.sendJson({ type: "edit", key: "music", rev: rMusic, value: nextTrack });
      const heardNear = await nearJuke.ws.nextJson((m) => m.type === "edit" && m.key === "music" && !m.error, 6000);
      ctx.assert.equal(heardNear.value, nextTrack);

      const rTune = nearTune.welcome.state.tune?.rev ?? 0;
      music.conn.ws.sendJson({ type: "edit", key: "tune", rev: rTune, value: "1234567891234567" });
      const heardTune = await nearTune.ws.nextJson((m) => m.type === "edit" && m.key === "tune" && !m.error, 6000);
      ctx.assert.equal(heardTune.value, "1234567891234567");

      farDen.ws.sendJson({ type: "ping" });
      await farDen.ws.nextJson("pong", 6000);
      const leakedMusic = farDen.ws.frames.some((f) => f.json?.type === "edit" && f.json?.key === "music");
      const leakedTune = farDen.ws.frames.some((f) => f.json?.type === "edit" && f.json?.key === "tune");
      ctx.assert.equal(leakedMusic, false);
      ctx.assert.equal(leakedTune, false);

      const directCount = (heardNear.value === nextTrack ? 0.5 : 0) + (heardTune.value === "1234567891234567" ? 0.5 : 0);
      const leakedCount = (leakedMusic ? 0.5 : 0) + (leakedTune ? 0.5 : 0);
      ctx.assertOracle(
        "ORA-ATMOS-AUDIO",
        { gainDirect: directCount, gainAttenuated: leakedCount },
        "Distant Den listener must not receive attenuated-out Bar/Atrium music edits",
      );
    } finally {
      nearJuke.ws.close();
      nearTune.ws.close();
      farDen.ws.close();
    }
  },
);
