import {
  acquireTarget,
  httpFetch,
  openBrowserSession,
  openWebSocket,
  signInLaunchpad,
} from "../harness/clients.mjs";
import { defineSuperCase, onSuiteCleanup } from "../harness/oracles.mjs";

const SPEED_PX_PER_SEC = 390;

let targetPromise = null;
let sharedBrowserPromise = null;

function getTarget() {
  if (!targetPromise) targetPromise = acquireTarget();
  return targetPromise;
}

async function getSharedBrowser() {
  if (!sharedBrowserPromise) {
    const target = await getTarget();
    sharedBrowserPromise = openBrowserSession(target, {
      viewport: { width: 1280, height: 800 },
      defaultTimeoutMs: 15000,
    });
  }
  return sharedBrowserPromise;
}

onSuiteCleanup(async () => {
  if (sharedBrowserPromise) {
    const session = await sharedBrowserPromise;
    await session.close();
  }
  if (targetPromise) {
    const target = await targetPromise;
    await target.dispose();
  }
});

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function connectClient(opts = {}) {
  const target = await getTarget();
  const key = opts.key || crypto.randomUUID();
  const ws = await openWebSocket(target, "/api/super/world", {
    cookie: opts.cookie,
    origin: target.origin,
    timeoutMs: 10000,
  });
  ws.sendJson({
    type: "hi",
    key,
    name: opts.name || "m5-off",
    batch: opts.batch ?? 0,
    syncState: 1,
    registry: 1,
  });
  const welcome = await ws.nextJson("welcome", 8000);
  await ws.nextJson("ack", 8000);
  return {
    ws,
    key,
    welcome,
    pos: { x: welcome.player.x, y: welcome.player.y },
    n: welcome.n,
    state: welcome.state,
  };
}

async function stepTo(client, targetX, targetY) {
  let { x, y } = client.pos;
  while (Math.hypot(targetX - x, targetY - y) > 0.5) {
    const dx = targetX - x;
    const dy = targetY - y;
    const dist = Math.hypot(dx, dy);
    const stepDist = Math.min(dist, 340);
    const waitMs = Math.max(120, Math.ceil((stepDist / SPEED_PX_PER_SEC) * 1000) + 45);
    await sleep(waitMs);
    const nx = dist === stepDist ? targetX : Math.round((x + (dx / dist) * stepDist) * 10) / 10;
    const ny = dist === stepDist ? targetY : Math.round((y + (dy / dist) * stepDist) * 10) / 10;
    client.ws.sendJson({
      type: "pose",
      points: [{ x: nx, y: ny, ms: Math.min(1000, waitMs), n: client.n + 1 }],
    });
    const reply = await client.ws.nextJson((m) => m.type === "ack" || m.type === "recover", 8000);
    if (reply.type !== "ack") {
      throw new Error(`Walk to (${nx},${ny}) recovered at (${reply.x},${reply.y})`);
    }
    x = reply.x;
    y = reply.y;
    client.pos = { x, y };
    client.n = reply.n;
  }
}

async function closeClient(client) {
  client.ws.close(1000, "done");
  await client.ws.waitForClose(5000);
}

async function newContextPage(opts = {}) {
  const target = await getTarget();
  const shared = await getSharedBrowser();
  const context = await shared.browser.newContext({
    ignoreHTTPSErrors: true,
    serviceWorkers: "block",
    viewport: opts.viewport ?? { width: 1280, height: 800 },
    isMobile: opts.isMobile ?? false,
    hasTouch: opts.hasTouch ?? false,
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
  page.setDefaultTimeout(15000);
  return { context, page, target };
}

defineSuperCase(
  {
    id: "M5-OFF-01",
    feature: "A4-O04",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    mbtId: "MBT-04",
    title: "MBT-04: Reconnect with valid catchUp:true pose acks and stamps 'offline-authored*' to syncState:1 peers",
  },
  async (ctx) => {
    const target = await getTarget();
    const auth = await signInLaunchpad(target);
    let alice = await connectClient({ cookie: auth.cookie, name: "m5-alice" });
    const watcher = await connectClient({ name: "m5-watcher" });
    try {
      const start = { ...alice.pos };
      const startN = alice.n;
      await closeClient(alice);

      await sleep(300);
      alice = await connectClient({ cookie: auth.cookie, name: "m5-alice" });
      const nx = start.x + 60;
      alice.ws.sendJson({
        type: "pose",
        catchUp: true,
        points: [{ x: nx, y: start.y, ms: 300, n: startN + 1 }],
      });
      const ack = await alice.ws.nextJson("ack", 8000);
      ctx.assert.equal(ack.x, nx);
      ctx.assert.equal(ack.y, start.y);
      ctx.assert.equal(ack.n, startN + 1);

      const peerPose = await watcher.ws.nextJson(
        (m) => m.type === "pose" && m.player?.id === alice.welcome.player.id && m.player.x === nx,
        8000,
      );
      ctx.assert.equal(peerPose.player.syncState, "offline-authored*");

      await sleep(160);
      alice.ws.sendJson({
        type: "pose",
        points: [{ x: nx + 15, y: start.y, ms: 160, n: startN + 2 }],
      });
      await alice.ws.nextJson("ack", 8000);
      const livePose = await watcher.ws.nextJson(
        (m) => m.type === "pose" && m.player?.id === alice.welcome.player.id && m.player.x === nx + 15,
        8000,
      );
      ctx.assert.equal(livePose.player.syncState, "live");

      ctx.assertOracle("ORA-OFFLINE-SYNC", { offlinePlayBadge: peerPose.player.syncState });
    } finally {
      await Promise.all([closeClient(alice), closeClient(watcher)]);
    }
  },
);

defineSuperCase(
  {
    id: "M5-OFF-02",
    feature: "A4-O04",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    mbtId: "MBT-04",
    title: "MBT-04: Reconnect with impossible-speed (>400 px/s) catchUp:true trace recovers to last anchor",
  },
  async (ctx) => {
    const target = await getTarget();
    const auth = await signInLaunchpad(target);
    let client = await connectClient({ cookie: auth.cookie, name: "m5-fast-off" });
    const start = { ...client.pos };
    const startN = client.n;
    await closeClient(client);

    await sleep(250);
    client = await connectClient({ cookie: auth.cookie, name: "m5-fast-off" });
    try {
      client.ws.sendJson({
        type: "pose",
        catchUp: true,
        points: [{ x: start.x + 600, y: start.y, ms: 400, n: startN + 1 }],
      });
      const rec = await client.ws.nextJson("recover", 8000);
      ctx.assert.equal(rec.type, "recover");
      ctx.assert.equal(rec.x, start.x);
      ctx.assert.equal(rec.y, start.y);
      ctx.assert.equal(rec.n, startN);
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M5-OFF-03",
    feature: "A4-O04",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    edgeCases: ["EC-16"],
    mbtId: "MBT-04",
    title: "MBT-04: Reconnect with catchUp:true crossing closed arcade shutter recovers to anchor",
  },
  async (ctx) => {
    const target = await getTarget();
    const [opAuth, travelerAuth] = await Promise.all([
      signInLaunchpad(target),
      signInLaunchpad(target),
    ]);
    const op = await connectClient({ cookie: opAuth.cookie, name: "m5-op" });
    let traveler = await connectClient({ cookie: travelerAuth.cookie, name: "m5-trav" });
    try {
      await Promise.all([
        (async () => {
          await stepTo(op, -550, 3200);
          await stepTo(op, 920, 3200);
          await stepTo(op, 920, 2240);
          await stepTo(op, -650, 2240);
          await stepTo(op, -650, 1950);
          await stepTo(op, -304, 1950);
        })(),
        (async () => {
          await stepTo(traveler, -550, 3200);
          await stepTo(traveler, 920, 3200);
          await stepTo(traveler, 920, 2240);
          await stepTo(traveler, -650, 2240);
          await stepTo(traveler, -650, 1900);
        })(),
      ]);
      const anchor = { ...traveler.pos };
      const anchorN = traveler.n;
      await closeClient(traveler);

      const baseRev = op.state.arcade?.rev ?? 0;
      op.ws.sendJson({ type: "edit", key: "arcade", rev: baseRev, value: true });
      const closedEdit = await op.ws.nextJson((m) => m.type === "edit" && m.key === "arcade", 8000);
      ctx.assert.equal(closedEdit.value, true);

      await sleep(300);
      traveler = await connectClient({ cookie: travelerAuth.cookie, name: "m5-trav" });
      traveler.ws.sendJson({
        type: "pose",
        catchUp: true,
        points: [{ x: anchor.x, y: 1780, ms: 350, n: anchorN + 1 }],
      });
      const rec = await traveler.ws.nextJson("recover", 8000);
      ctx.assert.equal(rec.type, "recover");
      ctx.assert.equal(rec.x, anchor.x);
      ctx.assert.equal(rec.y, anchor.y);

      op.ws.sendJson({ type: "edit", key: "arcade", rev: closedEdit.rev, value: false });
      await op.ws.nextJson((m) => m.type === "edit" && m.key === "arcade" && m.value === false, 8000);
    } finally {
      await Promise.all([closeClient(op), closeClient(traveler)]);
    }
  },
);

defineSuperCase(
  {
    id: "M5-OFF-04",
    feature: "A4-O04",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    edgeCases: ["EC-16"],
    mbtId: "MBT-04",
    title: "MBT-04: Reconnect with catchUp:true crossing solid wall or stale sequence recovers",
  },
  async (ctx) => {
    const target = await getTarget();
    const auth = await signInLaunchpad(target);
    let client = await connectClient({ cookie: auth.cookie, name: "m5-wall-off" });
    // The solid baffle ends at x=-72; x=0 is the intended open passage.
    await stepTo(client, -300, 2950);
    await stepTo(client, -300, 2670);
    const anchor = { ...client.pos };
    const anchorN = client.n;
    const key = client.key;
    await closeClient(client);

    await sleep(250);
    client = await connectClient({ cookie: auth.cookie, name: "m5-wall-off", key });
    try {
      ctx.assert.deepEqual(client.pos, anchor);
      ctx.assert.equal(client.n, anchorN);
      client.ws.sendJson({
        type: "pose",
        catchUp: true,
        points: [{ x: anchor.x, y: 2610, ms: 250, n: anchorN + 1 }],
      });
      const recWall = await client.ws.nextJson("recover", 8000);
      ctx.assert.equal(recWall.type, "recover");
      ctx.assert.equal(recWall.x, anchor.x);
      ctx.assert.equal(recWall.y, anchor.y);

      client.ws.sendJson({
        type: "pose",
        catchUp: true,
        points: [{ x: anchor.x, y: 2665, ms: 250, n: anchorN }],
      });
      const recSeq = await client.ws.nextJson("recover", 8000);
      ctx.assert.equal(recSeq.type, "recover");
      ctx.assert.equal(recSeq.n, anchorN);
      ctx.assert.equal(recSeq.x, anchor.x);
      ctx.assert.equal(recSeq.y, anchor.y);
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M5-OFF-05",
    feature: "A4-O04",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    mbtId: "MBT-04",
    title: "MBT-04: catchUp:true trace exceeding 256 samples or crossing y=220 outside doorway recovers",
  },
  async (ctx) => {
    const client = await connectClient({ name: "m5-big-off" });
    try {
      const start = { ...client.pos };
      const points = Array.from({ length: 257 }, (_, i) => ({
        x: start.x,
        y: start.y,
        ms: 50,
        n: client.n + 1 + i,
      }));
      client.ws.sendJson({ type: "pose", catchUp: true, points });
      const recBig = await client.ws.nextJson("recover", 8000);
      ctx.assert.equal(recBig.type, "recover");
      ctx.assert.equal(recBig.x, start.x);
      ctx.assert.equal(recBig.y, start.y);

      const recDoor = await (async () => {
        client.ws.sendJson({
          type: "pose",
          catchUp: true,
          points: [{ x: 120, y: 200, ms: 1000, n: client.n + 1 }],
        });
        return client.ws.nextJson("recover", 8000);
      })();
      ctx.assert.equal(recDoor.type, "recover");
      ctx.assert.equal(recDoor.y, start.y);
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M5-OFF-06",
    feature: "A2-15",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "WS subscribe rejects invalid interest rooms, negative AOI radius, and excessive AOI span",
  },
  async (ctx) => {
    const client = await connectClient({ name: "m5-sub-bad" });
    try {
      const badInterests = [
        { rooms: ["NonExistent"] },
        { topics: ["secret"] },
        { aoi: { x: 0, y: 0, r: -10 } },
        { aoi: { x1: 0, y1: 0, x2: 20000, y2: 100 } },
      ];
      for (const interest of badInterests) {
        client.ws.sendJson({ type: "subscribe", interest });
        const reply = await client.ws.nextJson("subscribed", 8000);
        ctx.assert.equal(reply.error, "Invalid interest");
      }
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M5-OFF-07",
    feature: "A4-O03",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "Playwright offline chat shows 'Offline · message not sent' and keeps composer open",
  },
  async (ctx) => {
    const { context, page, target } = await newContextPage();
    try {
      await page.goto(target.origin + "/try/super/", { waitUntil: "domcontentloaded" });
      await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
      await context.setOffline(true);
      await page.evaluate(() => window.dispatchEvent(new Event("offline")));
      await page.locator("#status").filter({ hasText: /○ Offline \*/ }).waitFor({ timeout: 5000 });
      const statusText = ((await page.locator("#status").textContent()) || "").trim();

      await page.locator("#talk").click();
      await page.locator("#compose input").fill("hello offline");
      await page.locator("#compose button:has-text('Send')").click();
      const err = ((await page.locator('#compose [role="alert"]').textContent()) || "").trim();
      ctx.assert.equal(err, "Offline · message not sent");
      ctx.assert.equal(await page.locator("#compose").isVisible(), true);
      ctx.assertOracle("ORA-OFFLINE-SYNC", { offlinePlayBadge: statusText });
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M5-OFF-08",
    feature: "A4-O03",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    edgeCases: ["EC-15"],
    title: "Playwright offline tube displays MAINTENANCE and blocks teleport",
  },
  async (ctx) => {
    const target = await getTarget();
    const auth = await signInLaunchpad(target);
    const ws = await connectClient({ cookie: auth.cookie, name: "m5-tube-pre" });
    await stepTo(ws, -550, 3200);
    await stepTo(ws, 920, 3200);
    await stepTo(ws, 920, 2240);
    await stepTo(ws, -650, 2240);
    await stepTo(ws, -650, 1310);
    await stepTo(ws, 0, 1310);
    await stepTo(ws, 0, 240);
    await stepTo(ws, 0, 0);
    ws.ws.sendJson({
      type: "freight",
      actor: ws.welcome.player.id,
      request: 1,
      point: { x: 0, y: 0 },
    });
    await ws.ws.nextJson((m) => m.type === "freight" && m.request === 1, 8000);
    await closeClient(ws);

    const { context, page } = await newContextPage({ cookie: auth.cookie });
    try {
      await page.goto(target.origin + "/try/super/", { waitUntil: "domcontentloaded" });
      await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
      await context.setOffline(true);
      await page.evaluate(() => window.dispatchEvent(new Event("offline")));
      await page.locator("#status").filter({ hasText: /○ Offline \*/ }).waitFor({ timeout: 5000 });

      await page.locator("#world").focus();
      await sleep(200);
      await page.keyboard.press("x");
      await sleep(250);
      const hint = ((await page.locator("#hint").textContent()) || "").trim();
      const pos = await page.evaluate(() => {
        const c = document.getElementById("world");
        return { x: Number(c.dataset.x), y: Number(c.dataset.y), motion: c.dataset.motion };
      });
      const teleported = pos.motion === "riding" || pos.x !== 0 || pos.y !== 0;
      ctx.assert.match(hint, /maintenance/i);
      ctx.assert.equal(pos.motion === "riding", false);
      ctx.assert.equal(pos.x, 0);
      ctx.assert.equal(pos.y, 0);
      ctx.assertOracle("ORA-OFFLINE-SYNC", {
        offlineTubeAttempt: true,
        tubeBanner: hint,
        teleported,
      });
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M5-OFF-09",
    feature: "A4-O04",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    edgeCases: ["EC-16"],
    mbtId: "MBT-04",
    title: "Playwright offline conflict triggers Reconnect dialog where Stay offline keeps offline mode",
  },
  async (ctx) => {
    const target = await getTarget();
    const auth = await signInLaunchpad(target);
    const { context, page } = await newContextPage({ cookie: auth.cookie });
    try {
      await page.goto(target.origin + "/try/super/", { waitUntil: "domcontentloaded" });
      await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
      // Flush sync.mjs persist() via pagehide so room.v1 exists in localStorage before injecting an illegal offline trace.
      await page.evaluate(() => {
        window.dispatchEvent(new Event("pagehide"));
        const keys = Object.keys(localStorage).filter((k) => k.endsWith("room.v1"));
        if (!keys.length) throw new Error("Expected room.v1 to be persisted after pagehide");
        for (const k of keys) {
          const val = JSON.parse(localStorage.getItem(k) || "{}");
          val.anchor = { x: -550, y: 2950, n: 0 };
          val.motion = {
            actor: val.motion?.actor || "",
            hold: true,
            points: [{ x: 0, y: 2000, ms: 100, n: 1 }],
          };
          localStorage.setItem(k, JSON.stringify(val));
        }
      });
      await page.reload({ waitUntil: "domcontentloaded" });
      await page.locator("#recover").waitFor({ state: "visible", timeout: 12000 });
      const recoverVisible = await page.locator("#recover").isVisible();

      const recText = ((await page.locator("#recover").textContent()) || "").trim();
      ctx.assert.match(recText, /Go back online/i);
      await page.locator("#recover").click();
      await page.locator("#title").filter({ hasText: "Reconnect" }).waitFor({ timeout: 5000 });
      const dialogTitle = ((await page.locator("#title").textContent()) || "").trim();

      await page.locator('#content button:has-text("Stay offline")').click();
      ctx.assert.equal(await page.locator("#recover").isVisible(), true);
      const statusOffline = ((await page.locator("#status").textContent()) || "").trim();
      ctx.assert.match(statusOffline, /Offline/);

      await page.locator("#recover").click();
      await page.locator('#content button:has-text("Return online")').click();
      await page.locator("#recover").waitFor({ state: "hidden", timeout: 8000 });
      await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 10000 });

      ctx.assertOracle("ORA-OFFLINE-SYNC", {
        illegalOfflinePath: true,
        reconcileStatus: recoverVisible && dialogTitle === "Reconnect" && /Offline/.test(statusOffline) ? "conflict" : "ok",
        resetPromptText: recText,
      });
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M5-OFF-10",
    feature: "A4-O02",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "Playwright menu toggles Hide frozen players / Show frozen players cleanly",
  },
  async (ctx) => {
    const { context, page, target } = await newContextPage();
    try {
      await page.goto(target.origin + "/try/super/", { waitUntil: "domcontentloaded" });
      await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
      await page.locator("#menu").click();
      await page.locator('#content button:has-text("Hide frozen players")').click();
      await page.locator('#content button:has-text("Show frozen players")').waitFor({ state: "visible", timeout: 5000 });
      await page.locator('#content button:has-text("Show frozen players")').click();
      await page.locator('#content button:has-text("Hide frozen players")').waitFor({ state: "visible", timeout: 5000 });
      ctx.assert.equal(await page.locator('#content button:has-text("Hide frozen players")').isVisible(), true);
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M5-SEC-01",
    feature: "A1-10",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Core server-only modules (world.mjs, shop-server.mjs, places-server.mjs) return HTTP 404",
  },
  async (ctx) => {
    const target = await getTarget();
    for (const p of ["/try/super/world.mjs", "/try/super/shop-server.mjs", "/try/super/places-server.mjs"]) {
      const res = await httpFetch(target, p, { method: "GET", redirect: "manual" });
      ctx.assert.equal(res.status, 404, `Expected 404 for ${p}, got ${res.status}`);
      ctx.assertOracle("ORA-ACCESS-ACL", {
        authorized: false,
        admitted: res.status >= 200 && res.status < 300,
        status: res.status,
      });
    }
  },
);

defineSuperCase(
  {
    id: "M5-SEC-02",
    feature: "A1-10",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Test files (world.test.mjs, tube.test.mjs) return HTTP 404",
  },
  async (ctx) => {
    const target = await getTarget();
    for (const p of ["/try/super/world.test.mjs", "/try/super/tube.test.mjs"]) {
      const res = await httpFetch(target, p, { method: "GET", redirect: "manual" });
      ctx.assert.equal(res.status, 404, `Expected 404 for ${p}, got ${res.status}`);
      ctx.assertOracle("ORA-ACCESS-ACL", {
        authorized: false,
        admitted: res.status >= 200 && res.status < 300,
        status: res.status,
      });
    }
  },
);

defineSuperCase(
  {
    id: "M5-SEC-03",
    feature: "A1-10",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Double-slash and percent-encoded server-only path evasions return HTTP 404",
  },
  async (ctx) => {
    const target = await getTarget();
    for (const p of ["/try//super/world.mjs", "/try/super/%77orld.mjs"]) {
      const res = await httpFetch(target, p, { method: "GET", redirect: "manual" });
      ctx.assert.equal(res.status, 404, `Expected 404 for ${p}, got ${res.status}`);
      ctx.assertOracle("ORA-ACCESS-ACL", {
        authorized: false,
        admitted: res.status >= 200 && res.status < 300,
        status: res.status,
      });
    }
  },
);

defineSuperCase(
  {
    id: "M5-SEC-04",
    feature: "A1-10",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Service worker sw.mjs serves 200 JS and excludes all server-only and test modules",
  },
  async (ctx) => {
    const target = await getTarget();
    const res = await httpFetch(target, "/try/super/sw.mjs", { method: "GET" });
    ctx.assert.equal(res.status, 200);
    ctx.assert.match(res.headers.get("content-type") || "", /(?:javascript|ecmascript)/i);
    const body = await res.text();
    const forbidden = ["world.mjs", "shop-server.mjs", "places-server.mjs", ".test.mjs"];
    for (const f of forbidden) ctx.assert.equal(body.includes(f), false);
    ctx.assertOracle("ORA-ACCESS-ACL", { privateDrafts: forbidden, exportedLogs: body });
  },
);

defineSuperCase(
  {
    id: "M5-JRN-01",
    feature: "A3-10",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "Route journal clamps retention lower-bound days (-5->0) and upper-bound pages (9999->2048)",
  },
  async (ctx) => {
    const { context, page, target } = await newContextPage();
    try {
      await page.goto(target.origin + "/try/super/", { waitUntil: "domcontentloaded" });
      await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
      await page.locator("#menu").click();
      await page.locator('#content button:has-text("Route journal")').click();
      const days = page.locator('input[aria-label="Retention days"]');
      const pages = page.locator('input[aria-label="Maximum local pages"]');
      await days.waitFor({ state: "visible", timeout: 8000 });
      await days.fill("-5");
      await pages.fill("9999");
      await page.locator('#content button:has-text("Save retention")').click();
      await sleep(200);
      ctx.assert.equal(await days.inputValue(), "0");
      ctx.assert.equal(await pages.inputValue(), "2048");
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M5-JRN-02",
    feature: "A3-10",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "Route journal clamps retention upper-bound days (500->365) and lower-bound pages (0->1)",
  },
  async (ctx) => {
    const { context, page, target } = await newContextPage();
    try {
      await page.goto(target.origin + "/try/super/", { waitUntil: "domcontentloaded" });
      await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
      await page.locator("#menu").click();
      await page.locator('#content button:has-text("Route journal")').click();
      const days = page.locator('input[aria-label="Retention days"]');
      const pages = page.locator('input[aria-label="Maximum local pages"]');
      await days.waitFor({ state: "visible", timeout: 8000 });
      await days.fill("500");
      await pages.fill("0");
      await page.locator('#content button:has-text("Save retention")').click();
      await sleep(200);
      ctx.assert.equal(await days.inputValue(), "365");
      ctx.assert.equal(await pages.inputValue(), "1");
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M5-JRN-03",
    feature: "A3-10",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "Route journal empty retention inputs fall back cleanly to defaults (30 days, 256 pages)",
  },
  async (ctx) => {
    const { context, page, target } = await newContextPage();
    try {
      await page.goto(target.origin + "/try/super/", { waitUntil: "domcontentloaded" });
      await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
      await page.locator("#menu").click();
      await page.locator('#content button:has-text("Route journal")').click();
      const days = page.locator('input[aria-label="Retention days"]');
      const pages = page.locator('input[aria-label="Maximum local pages"]');
      await days.waitFor({ state: "visible", timeout: 8000 });
      await days.fill("");
      await pages.fill("");
      await page.locator('#content button:has-text("Save retention")').click();
      await sleep(200);
      ctx.assert.equal(await days.inputValue(), "30");
      ctx.assert.equal(await pages.inputValue(), "256");
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M5-JRN-04",
    feature: "A4-O01",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "Route journal Clear local cache & journal enforces double-step confirmation before wiping",
  },
  async (ctx) => {
    const { context, page, target } = await newContextPage();
    try {
      await page.goto(target.origin + "/try/super/", { waitUntil: "domcontentloaded" });
      await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
      await page.locator("#menu").click();
      await page.locator('#content button:has-text("Route journal")').click();
      const clearCacheBtn = page.getByRole("button", {
        name: /Clear local cache & journal|Confirm cache & journal clear/i,
      });
      await clearCacheBtn.waitFor({ state: "visible", timeout: 8000 });

      await clearCacheBtn.click();
      const confirmCacheText = ((await clearCacheBtn.textContent()) || "").trim();
      ctx.assert.equal(
        confirmCacheText,
        "Confirm cache & journal clear (pauses backup)",
      );

      const clearJrnBtn = page.getByRole("button", {
        name: /^(?:Clear local journal|Confirm local clear)$/,
      });
      await clearJrnBtn.click();
      ctx.assert.equal(((await clearJrnBtn.textContent()) || "").trim(), "Confirm local clear");

      await clearCacheBtn.click();
      await sleep(250);
      ctx.assert.equal(
        ((await clearCacheBtn.textContent()) || "").trim(),
        "Clear local cache & journal",
      );

      ctx.assertOracle("ORA-OFFLINE-SYNC", {
        clearWithUnsynced: true,
        clearUnsyncedWarned: /confirm/i.test(confirmCacheText),
      });
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M5-A11Y-01",
    feature: "A4-W08",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Narrow 320x568 viewport renders with zero horizontal overflow and visible HUD controls",
  },
  async (ctx) => {
    const { context, page, target } = await newContextPage({
      viewport: { width: 320, height: 568 },
      isMobile: true,
      hasTouch: true,
    });
    try {
      await page.goto(target.origin + "/try/super/", { waitUntil: "domcontentloaded" });
      await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
      const metrics = await page.evaluate(() => ({
        scrollWidth: document.documentElement.scrollWidth,
        innerWidth: window.innerWidth,
        landmarksCount: document.querySelectorAll("header, footer, [role='status'], [role='log']").length,
        controlsVisible: ["#hud", "#talk", "#settings", "#menu", "#world"].every((s) => {
          const el = document.querySelector(s);
          if (!el) return false;
          const r = el.getBoundingClientRect();
          return r.width > 0 && r.height > 0;
        }),
      }));
      ctx.assert.equal(metrics.scrollWidth <= metrics.innerWidth, true);
      ctx.assert.equal(metrics.controlsVisible, true);
      ctx.assertOracle("ORA-A11Y-MOBILE", metrics);
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M5-A11Y-02",
    feature: "A4-W08",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Mobile 390x844 viewport renders touch pad and HUD with zero horizontal overflow",
  },
  async (ctx) => {
    const { context, page, target } = await newContextPage({
      viewport: { width: 390, height: 844 },
      isMobile: true,
      hasTouch: true,
    });
    try {
      await page.goto(target.origin + "/try/super/", { waitUntil: "domcontentloaded" });
      await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
      const edgeMetrics = await page.evaluate(() => ({
        mode: document.querySelector("#controls")?.getAttribute("data-mode") || "",
        scrollWidth: document.documentElement.scrollWidth,
        innerWidth: window.innerWidth,
        landmarksCount: document.querySelectorAll("header, footer, [role='status'], [role='log']").length,
        stickLabel: document.querySelector("#stick")?.getAttribute("aria-label") || "",
        runHidden: (() => {
          const r = document.querySelector("#run")?.getBoundingClientRect();
          return !r || (r.width === 0 && r.height === 0);
        })(),
        controlsVisible: ["#stick", "#act", "#jump", "#hud"].every((s) => {
          const el = document.querySelector(s);
          if (!el) return false;
          const r = el.getBoundingClientRect();
          return r.width > 0 && r.height > 0;
        }),
      }));
      ctx.assert.equal(edgeMetrics.mode, "edge");
      ctx.assert.equal(edgeMetrics.runHidden, true);
      ctx.assert.match(edgeMetrics.stickLabel, /outer rim to run/i);
      ctx.assert.equal(edgeMetrics.scrollWidth <= edgeMetrics.innerWidth, true);
      ctx.assert.equal(edgeMetrics.controlsVisible, true);
      // Switch Run mode to 'hold' and confirm #run is visible with zero overflow.
      await page.locator("#settings").click();
      await page.locator("#pref-runMode").selectOption("hold");
      await page.locator("#panel").getByRole("button", { name: "Done", exact: true }).click();
      await page.locator("#panel").waitFor({ state: "hidden" });
      const metrics = await page.evaluate(() => ({
        mode: document.querySelector("#controls")?.getAttribute("data-mode") || "",
        scrollWidth: document.documentElement.scrollWidth,
        innerWidth: window.innerWidth,
        landmarksCount: document.querySelectorAll("header, footer, [role='status'], [role='log']").length,
        controlsVisible: ["#stick", "#act", "#jump", "#run", "#hud"].every((s) => {
          const el = document.querySelector(s);
          if (!el) return false;
          const r = el.getBoundingClientRect();
          return r.width > 0 && r.height > 0;
        }),
      }));
      ctx.assert.equal(metrics.mode, "hold");
      ctx.assert.equal(metrics.scrollWidth <= metrics.innerWidth, true);
      ctx.assert.equal(metrics.controlsVisible, true);
      ctx.assertOracle("ORA-A11Y-MOBILE", metrics);
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M5-A11Y-03",
    feature: "A4-W08",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "200% zoom equivalent viewport (640x400) has zero overflow and accessible controls",
  },
  async (ctx) => {
    const { context, page, target } = await newContextPage({ viewport: { width: 640, height: 400 } });
    try {
      await page.goto(target.origin + "/try/super/", { waitUntil: "domcontentloaded" });
      await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
      const metrics = await page.evaluate(() => ({
        scrollWidth: document.documentElement.scrollWidth,
        innerWidth: window.innerWidth,
        landmarksCount: document.querySelectorAll("header, footer, [role='status'], [role='log']").length,
        controlsVisible: ["#hud", "#talk", "#settings", "#menu"].every((s) => {
          const el = document.querySelector(s);
          if (!el) return false;
          const r = el.getBoundingClientRect();
          return r.width > 0 && r.height > 0;
        }),
      }));
      ctx.assert.equal(metrics.scrollWidth <= metrics.innerWidth, true);
      ctx.assert.equal(metrics.controlsVisible, true);
      ctx.assertOracle("ORA-A11Y-MOBILE", metrics);
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M5-A11Y-04",
    feature: "A4-W08",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Escape closes Menu and Settings dialogs and restores focus to #world canvas",
  },
  async (ctx) => {
    const { context, page, target } = await newContextPage();
    try {
      await page.goto(target.origin + "/try/super/", { waitUntil: "domcontentloaded" });
      await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
      let allRestored = true;
      for (const trigger of ["#menu", "#settings"]) {
        await page.locator(trigger).click();
        await page.locator("#panel").waitFor({ state: "visible", timeout: 5000 });
        await page.keyboard.press("Escape");
        await page.locator("#panel").waitFor({ state: "hidden", timeout: 5000 });
        const focusedId = await page.evaluate(() => document.activeElement?.id || "");
        ctx.assert.equal(focusedId, "world");
        if (focusedId !== "world") allRestored = false;
      }
      ctx.assertOracle("ORA-A11Y-MOBILE", { focusRestored: allRestored });
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M5-A11Y-05",
    feature: "A4-W08",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Escape closes Route journal and Compose dialogs and restores focus to #world canvas",
  },
  async (ctx) => {
    const { context, page, target } = await newContextPage();
    try {
      await page.goto(target.origin + "/try/super/", { waitUntil: "domcontentloaded" });
      await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
      await page.locator("#menu").click();
      await page.locator('#content button:has-text("Route journal")').click();
      await page.locator("#title").filter({ hasText: "Route journal" }).waitFor({ timeout: 5000 });
      await page.keyboard.press("Escape");
      await page.locator("#panel").waitFor({ state: "hidden", timeout: 5000 });
      const focusedAfterJournal = await page.evaluate(() => document.activeElement?.id || "");
      ctx.assert.equal(focusedAfterJournal, "world");

      await page.locator("#talk").click();
      await page.locator("#compose").waitFor({ state: "visible", timeout: 5000 });
      await page.keyboard.press("Escape");
      await page.locator("#compose").waitFor({ state: "hidden", timeout: 5000 });
      const focusedAfterCompose = await page.evaluate(() => document.activeElement?.id || "");
      ctx.assert.equal(focusedAfterCompose, "world");

      ctx.assertOracle("ORA-A11Y-MOBILE", {
        focusRestored: focusedAfterJournal === "world" && focusedAfterCompose === "world",
      });
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M5-A11Y-06",
    feature: "A4-W08",
    tier: 2,
    milestone: "m5",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "All core Super HUD elements, canvas, live regions, and composer expose ARIA labels/roles and 44px touch targets",
  },
  async (ctx) => {
    const { context, page, target } = await newContextPage();
    try {
      await page.goto(target.origin + "/try/super/", { waitUntil: "domcontentloaded" });
      await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
      const check = await page.evaluate(() => {
        const selectors = [
          "#world",
          "#talk",
          "#settings",
          "#menu",
          "#stick",
          "#commands",
          "#compose input",
          "#exit",
        ];
        const allLabeled = selectors.every((s) => {
          const el = document.querySelector(s);
          return Boolean(el && (el.getAttribute("aria-label") || el.textContent?.trim()));
        });
        const hudTargetsOk = ["#talk", "#settings", "#menu"].every((s) => {
          const r = document.querySelector(s).getBoundingClientRect();
          return r.width >= 44 && r.height >= 44;
        });
        const landmarksCount = document.querySelectorAll(
          "header, footer, [role='status'], [role='log']",
        ).length;
        return { allLabeled, hudTargetsOk, landmarksCount };
      });
      ctx.assert.equal(check.allLabeled, true);
      ctx.assert.equal(check.hudTargetsOk, true);
      ctx.assert.equal(check.landmarksCount >= 4, true);
      ctx.assertOracle("ORA-A11Y-MOBILE", {
        ariaLabeled: check.allLabeled,
        landmarksCount: check.landmarksCount,
      });
    } finally {
      await context.close();
    }
  },
);
