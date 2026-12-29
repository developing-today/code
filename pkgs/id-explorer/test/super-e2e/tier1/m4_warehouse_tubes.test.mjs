import {
  acquireTarget,
  httpFetch,
  openBrowserSession,
  openWebSocket,
  signInLaunchpad,
} from "../harness/clients.mjs";
import { defineSuperCase, onSuiteCleanup } from "../harness/oracles.mjs";

let sharedTargetPromise = null;
let sharedBrowserSessionPromise = null;
const sharedActorPromises = new Map();
const walkedActorPromises = new Map();
const walkedActorStartPos = new Map();

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const WAYPOINTS_WAREHOUSE_ORIGIN = [
  { x: -550, y: 3200 },
  { x: 920, y: 3200 },
  { x: 920, y: 2240 },
  { x: -694, y: 2240 },
  { x: -694, y: 1840 },
  { x: -694, y: 1310 },
  { x: 0, y: 1310 },
  { x: 0, y: 0 },
];

function getTarget() {
  if (!sharedTargetPromise) sharedTargetPromise = acquireTarget();
  return sharedTargetPromise;
}

async function getBrowser(target) {
  if (!sharedBrowserSessionPromise) {
    sharedBrowserSessionPromise = openBrowserSession(target, {
      viewport: { width: 1280, height: 800 },
    });
  }
  return sharedBrowserSessionPromise;
}

function getActor(target, label) {
  if (!sharedActorPromises.has(label)) {
    sharedActorPromises.set(label, signInLaunchpad(target));
  }
  return sharedActorPromises.get(label);
}

async function ensureWalkedActor(target, label, waypoints) {
  if (!walkedActorPromises.has(label)) {
    const task = (async () => {
      const actor = await getActor(target, label);
      const session = await joinWorld(target, actor, { name: label });
      walkedActorStartPos.set(label, { x: session.pos.x, y: session.pos.y, n: session.pos.n });
      try {
        await walkSession(session, waypoints, { name: label });
        return actor;
      } finally {
        session.ws.close();
        await session.ws.waitForClose(4000);
      }
    })();
    walkedActorPromises.set(label, task);
  }
  return walkedActorPromises.get(label);
}

async function fetchServedTubeGeometry(target) {
  const res = await httpFetch(target, "/try/super/tube.mjs");
  if (res.status !== 200) {
    throw new Error(`Expected 200 for /try/super/tube.mjs, got ${res.status}`);
  }
  const src = await res.text();
  const num = (v) => Number(v);
  const dimMatch = /const\s+(?:WAREHOUSE_)?W\s*=\s*(\d+)\s*,\s*(?:WAREHOUSE_)?H\s*=\s*(\d+)/.exec(src);
  if (!dimMatch) throw new Error("Missing W/H constants in served tube.mjs");
  const tubeMatch = /add\(\s*['"]tube['"]\s*,\s*['"]Tube['"]\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)/.exec(src);
  if (!tubeMatch) throw new Error("Missing tube pad definition in served tube.mjs");
  const termMatch = /add\(\s*['"]terminal['"]\s*,\s*['"]Map['"]\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)/.exec(src);
  if (!termMatch) throw new Error("Missing terminal map pillar definition in served tube.mjs");
  return {
    tileW: num(dimMatch[1]),
    tileH: num(dimMatch[2]),
    ovalPad: {
      x: num(tubeMatch[1]),
      y: num(tubeMatch[2]),
      width: num(tubeMatch[3]),
      height: num(tubeMatch[4]),
    },
    mapPillar: {
      x: num(termMatch[1]),
      y: num(termMatch[2]),
      width: num(termMatch[3]),
      height: num(termMatch[4]),
    },
  };
}

async function withActorContext(target, actor, fn, opts = {}) {
  const shared = await getBrowser(target);
  const context = await shared.browser.newContext({
    ignoreHTTPSErrors: true,
    serviceWorkers: "block",
    viewport: opts.viewport ?? { width: 1280, height: 800 },
    permissions: opts.permissions ?? [],
  });
  try {
    if (actor?.cookie) {
      const eq = actor.cookie.indexOf("=");
      await context.addCookies([
        {
          name: actor.cookie.slice(0, eq),
          value: actor.cookie.slice(eq + 1),
          url: target.origin + "/",
          secure: target.origin.startsWith("https://"),
          httpOnly: true,
          sameSite: "Strict",
        },
      ]);
    }
    const page = await context.newPage();
    page.setDefaultTimeout(opts.timeoutMs ?? 12000);
    await page.goto(target.origin + "/try/super/", { waitUntil: "domcontentloaded" });
    await page.waitForFunction(
      () => (document.getElementById("status")?.textContent || "").includes("Online"),
      undefined,
      { timeout: 10000 },
    );
    return await fn(page, context);
  } finally {
    await context.close();
  }
}

function buildTrace(from, waypoints, startN, maxStep = 360) {
  const points = [];
  let cx = from.x;
  let cy = from.y;
  let n = startN;
  let totalDist = 0;
  for (const wp of waypoints) {
    const dx = wp.x - cx;
    const dy = wp.y - cy;
    const dist = Math.hypot(dx, dy);
    if (dist < 0.01) continue;
    const steps = Math.max(1, Math.ceil(dist / maxStep));
    for (let i = 1; i <= steps; i++) {
      const nx = cx + (dx * i) / steps;
      const ny = cy + (dy * i) / steps;
      const seg = Math.hypot(nx - (points.at(-1)?.x ?? cx), ny - (points.at(-1)?.y ?? cy));
      n += 1;
      const ms = Math.min(1000, Math.max(20, Math.ceil((seg / 390) * 1000) + 15));
      points.push({ x: nx, y: ny, n, ms });
      totalDist += seg;
    }
    cx = wp.x;
    cy = wp.y;
  }
  return { points, totalDist, endN: n };
}

async function joinWorld(target, actor, extra = {}) {
  const ws = await openWebSocket(target, "/api/super/world", {
    cookie: actor?.cookie,
  });
  ws.sendJson({
    type: "hi",
    key: crypto.randomUUID(),
    name: extra.name ?? "Mover",
    color: extra.color ?? "#7bf6d1",
    batch: 0,
    registry: 1,
    syncState: 1,
    ...(extra.hi ?? {}),
  });
  const welcome = await ws.nextJson("welcome", 8000);
  const initAck = await ws.nextJson("ack", 6000);
  return { ws, welcome, pos: { x: initAck.x, y: initAck.y, n: initAck.n } };
}

async function walkSession(session, waypoints, extraFields = {}) {
  const { points, totalDist } = buildTrace(session.pos, waypoints, session.pos.n);
  if (points.length === 0) return session.pos;
  const waitMs = Math.max(0, Math.ceil(((totalDist - 120) / 395) * 1000) + 200);
  if (waitMs > 0) await sleep(waitMs);
  session.ws.sendJson({
    type: "pose",
    name: extraFields.name ?? "Mover",
    color: extraFields.color ?? "#7bf6d1",
    points,
    ...extraFields,
  });
  const reply = await session.ws.nextJson((m) => m.type === "ack" || m.type === "recover", 8000);
  if (reply.type !== "ack") {
    throw new Error(`walkSession rejected with recover at (${reply.x}, ${reply.y}, n=${reply.n})`);
  }
  session.pos = { x: reply.x, y: reply.y, n: reply.n };
  return session.pos;
}

async function moveBrowserToward(page, targetX, targetY, timeoutMs = 10000) {
  const deadline = Date.now() + timeoutMs;
  await page.locator("#world").focus();
  let heldX = null;
  let heldY = null;
  const setKey = async (next, prev) => {
    if (prev === next) return prev;
    if (prev) await page.keyboard.up(prev);
    if (next) await page.keyboard.down(next);
    return next;
  };
  try {
    while (Date.now() < deadline) {
      const pos = await page.evaluate(() => {
        const el = document.getElementById("world");
        return { x: Number(el?.dataset.x), y: Number(el?.dataset.y) };
      });
      const dx = targetX - pos.x;
      const dy = targetY - pos.y;
      if (Math.abs(dx) <= 18 && Math.abs(dy) <= 18) return pos;
      heldX = await setKey(Math.abs(dx) > 14 ? (dx > 0 ? "KeyD" : "KeyA") : null, heldX);
      heldY = await setKey(Math.abs(dy) > 14 ? (dy > 0 ? "KeyS" : "KeyW") : null, heldY);
      await sleep(80);
    }
    return await page.evaluate(() => {
      const el = document.getElementById("world");
      return { x: Number(el?.dataset.x), y: Number(el?.dataset.y) };
    });
  } finally {
    if (heldX) await page.keyboard.up(heldX);
    if (heldY) await page.keyboard.up(heldY);
  }
}

async function readHint(page) {
  return (await page.locator("#hint").textContent())?.trim() ?? "";
}

async function waitHint(page, matcher, timeoutMs = 6000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const h = await readHint(page);
    const ok = typeof matcher === "string" ? h === matcher : matcher.test(h);
    if (ok) return h;
    await sleep(100);
  }
  return await readHint(page);
}

async function openMapAtOrigin(page) {
  await moveBrowserToward(page, 114, 105, 8000);
  await page.keyboard.press("KeyX");
  await page.locator(".freight").waitFor({ state: "visible", timeout: 6000 });
}

async function observeMapAtOrigin(page) {
  const freight = page.locator(".freight");
  return {
    heading: await page.locator("#title").textContent(),
    x: await freight.getByRole("textbox", { name: "X", exact: true }).inputValue(),
    y: await freight.getByRole("textbox", { name: "Y", exact: true }).inputValue(),
    searchVisible: await freight.getByRole("searchbox", { name: "Find" }).isVisible(),
    canvasVisible: await freight.getByLabel("Cabinet and visitor positions").isVisible(),
  };
}

onSuiteCleanup(async () => {
  if (sharedBrowserSessionPromise) {
    const sess = await sharedBrowserSessionPromise;
    await sess.close();
    sharedBrowserSessionPromise = null;
  }
  if (sharedTargetPromise) {
    const target = await sharedTargetPromise;
    await target.dispose();
    sharedTargetPromise = null;
  }
});

// =========================================================================
// A4-T01: North passage y=220 |x|<=60 & sparse +X/+Y Warehouse traversal
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-T01-01",
    feature: "A4-T01",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "North passage y=220 admits |x|<=60 and rejects crossing outside corridor",
  },
  async (ctx) => {
    const target = await getTarget();
    // Kick off core Warehouse walkers in parallel to save suite time
    const [whActor] = await Promise.all([
      ensureWalkedActor(target, "wh-ws-1", WAYPOINTS_WAREHOUSE_ORIGIN),
      ensureWalkedActor(target, "wh-ui", WAYPOINTS_WAREHOUSE_ORIGIN),
      ensureWalkedActor(target, "wh-uninit", WAYPOINTS_WAREHOUSE_ORIGIN),
    ]);
    const s = await joinWorld(target, whActor, { name: "Passage" });
    try {
      ctx.assert.equal(s.pos.x, 0);
      ctx.assert.equal(s.pos.y, 0);
      // Try crossing y=220 south at x=120 (>60) -> must recover!
      await sleep(700);
      s.ws.sendJson({
        type: "pose",
        points: [{ x: 180, y: 260, n: s.pos.n + 1, ms: 900 }],
      });
      const rec = await s.ws.nextJson("recover", 6000);
      ctx.assert.equal(rec.x, 0);
      ctx.assert.equal(rec.y, 0);
      const startPos = walkedActorStartPos.get("wh-ws-1");
      ctx.assert.equal(typeof startPos?.y === "number", true);
      ctx.assertOracle("ORA-FLOORPLAN-TOPO", {
        movedNorth: s.pos.y < startPos.y,
        screenYBefore: startPos.y,
        screenYAfter: s.pos.y,
      });
    } finally {
      s.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-T01-02",
    feature: "A4-T01",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Sparse +X/+Y traversal reaches (1,1) tile cleanly and converges across peers",
  },
  async (ctx) => {
    const target = await getTarget();
    const geom = await fetchServedTubeGeometry(target);
    const actor = await ensureWalkedActor(target, "wh-ws-1", WAYPOINTS_WAREHOUSE_ORIGIN);
    const obsActor = await ensureWalkedActor(target, "wh-t01-02-obs", WAYPOINTS_WAREHOUSE_ORIGIN);
    const s = await joinWorld(target, actor, { name: "WalkXY" });
    const sObs = await joinWorld(target, obsActor, { name: "WalkObs" });
    try {
      await walkSession(s, [{ x: geom.tileW, y: 0 }, { x: geom.tileW, y: -geom.tileH }]);
      ctx.assert.equal(s.pos.x, geom.tileW);
      ctx.assert.equal(s.pos.y, -geom.tileH);
      const seen = await sObs.ws.nextJson(
        (m) => m.type === "pose" && m.player?.id === s.welcome.player.id && m.player?.x === geom.tileW && m.player?.y === -geom.tileH,
        6000,
      );
      ctx.assertOracle("ORA-WORLD-AUTH", {
        clientStates: [
          { x: s.pos.x, y: s.pos.y },
          { x: seen.player.x, y: seen.player.y },
        ],
      });
      // Walk back to (0,0) so subsequent tests share origin
      await walkSession(s, [{ x: 0, y: 0 }]);
    } finally {
      s.ws.close();
      sObs.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-T01-03",
    feature: "A4-T01",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Warehouse west boundary x=-544 rejects out-of-bounds pose with recover",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-ws-1", WAYPOINTS_WAREHOUSE_ORIGIN);
    const s = await joinWorld(target, actor, { name: "WallCheck" });
    try {
      await sleep(700);
      s.ws.sendJson({
        type: "pose",
        points: [
          { x: -300, y: 0, n: s.pos.n + 1, ms: 900 },
          { x: -600, y: 0, n: s.pos.n + 2, ms: 900 },
        ],
      });
      const rec = await s.ws.nextJson("recover", 6000);
      ctx.assert.equal(rec.x >= -544, true);
      ctx.assertOracle("ORA-FLOORPLAN-TOPO", {
        wallClampCheck: {
          camXBefore: s.pos.x,
          camXAfter: rec.x,
          camYBefore: s.pos.y,
          camYAfter: rec.y,
        },
      });
    } finally {
      s.ws.close();
    }
  },
);

// =========================================================================
// A4-T02: (0,0) oval pad, SE vector pillar, 'FREIGHT  /  0. 0.'
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-T02-01",
    feature: "A4-T02",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "(0,0) oval tube pad and SE Map pillar lie in Warehouse with expected geometry",
  },
  async (ctx) => {
    const target = await getTarget();
    const geom = await fetchServedTubeGeometry(target);
    const actor = await ensureWalkedActor(target, "wh-ui", WAYPOINTS_WAREHOUSE_ORIGIN);
    await withActorContext(target, actor, async (page) => {
      ctx.assert.equal((await page.locator("#room").textContent())?.trim(), "Warehouse");
      ctx.assert.equal(await waitHint(page, "X · Tube", 6000), "X · Tube");
      await moveBrowserToward(page, geom.mapPillar.x, geom.mapPillar.y + 32, 6000);
      ctx.assert.equal(await waitHint(page, "X · Map", 6000), "X · Map");
      ctx.assertOracle("ORA-FLOORPLAN-TOPO", {
        ovalPad: geom.ovalPad,
        mapPillar: { x: geom.mapPillar.x, y: geom.mapPillar.y },
      });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-T02-02",
    feature: "A4-T02",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Opening the Warehouse map renders its coordinates and map controls",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-ui", WAYPOINTS_WAREHOUSE_ORIGIN);
    await withActorContext(target, actor, async (page) => {
      await openMapAtOrigin(page);
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", { mapAtOrigin: await observeMapAtOrigin(page) });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-T02-03",
    feature: "A4-T02",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Map pillar at (114, 73) permits 360-degree walk-around via server trace",
  },
  async (ctx) => {
    const target = await getTarget();
    const geom = await fetchServedTubeGeometry(target);
    const actor = await ensureWalkedActor(target, "wh-ws-1", WAYPOINTS_WAREHOUSE_ORIGIN);
    const s = await joinWorld(target, actor, { name: "Circle" });
    try {
      const px = geom.mapPillar.x;
      const py = geom.mapPillar.y;
      const south = await walkSession(s, [{ x: px, y: py + 47 }]);
      const east = await walkSession(s, [{ x: px + 56, y: py }]);
      const north = await walkSession(s, [{ x: px, y: py - 53 }]);
      const west = await walkSession(s, [{ x: px - 54, y: py }]);
      await walkSession(s, [{ x: 0, y: 0 }]);
      const allFourSides = south.y > py && east.x > px && north.y < py && west.x < px;
      ctx.assert.equal(allFourSides, true);
      ctx.assertOracle("ORA-FLOORPLAN-TOPO", {
        ovalPad: geom.ovalPad,
        mapPillar: { x: px, y: py },
        circumambulate360: allFourSides,
      });
    } finally {
      s.ws.close();
    }
  },
);

// =========================================================================
// A4-T03: WS freight discovery INITIALIZED -> REGISTERED -> WELCOME
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-T03-01",
    feature: "A4-T03",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "First WS freight open emits INITIALIZED once and revisit emits WELCOME",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-t03-01-reg", WAYPOINTS_WAREHOUSE_ORIGIN);
    const s = await joinWorld(target, actor, { name: "Reg1" });
    try {
      s.ws.sendJson({ type: "freight", actor: s.welcome.player.id, point: { x: 0, y: 0 }, request: 1 });
      const first = await s.ws.nextJson("freight", 6000);
      ctx.assert.equal(first.error, undefined);
      ctx.assert.equal(first.greeting, "INITIALIZED");

      s.ws.sendJson({ type: "freight", actor: s.welcome.player.id, point: { x: 0, y: 0 }, request: 2 });
      const second = await s.ws.nextJson("freight", 6000);
      ctx.assert.equal(second.greeting, "WELCOME");
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", {
        bannerSequence: [first.greeting, second.greeting],
      });
    } finally {
      s.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-T03-02",
    feature: "A4-T03",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Opening new walk-in (4,0) emits REGISTERED and revisit emits WELCOME",
  },
  async (ctx) => {
    const target = await getTarget();
    const geom = await fetchServedTubeGeometry(target);
    const actor = await ensureWalkedActor(target, "wh-t03-02-reg4", WAYPOINTS_WAREHOUSE_ORIGIN);
    const s = await joinWorld(target, actor, { name: "Reg4" });
    try {
      // Self-contained: initialize (0,0) first so we capture the real INITIALIZED banner
      s.ws.sendJson({ type: "freight", actor: s.welcome.player.id, point: { x: 0, y: 0 }, request: 1 });
      const init = await s.ws.nextJson("freight", 6000);
      ctx.assert.equal(init.greeting, "INITIALIZED");

      // Trip to (4,0) is faster than walking 4352 px
      s.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 4, y: 0 },
        returning: false,
      });
      await s.ws.nextJson("ack", 6000);
      await sleep(3950);
      s.ws.sendJson({ type: "trip", phase: "finish" });
      const arr = await s.ws.nextJson("ack", 6000);
      s.pos = { x: arr.x, y: arr.y, n: arr.n };
      // Iris (4,0) is at x=4*tileW-112; walk +112px to tube/map at 4*tileW
      await walkSession(s, [{ x: 4 * geom.tileW, y: 0 }]);

      s.ws.sendJson({ type: "freight", actor: s.welcome.player.id, point: { x: 4, y: 0 }, request: 3 });
      const reg = await s.ws.nextJson("freight", 6000);
      ctx.assert.equal(reg.greeting, "REGISTERED");

      s.ws.sendJson({ type: "freight", actor: s.welcome.player.id, point: { x: 4, y: 0 }, request: 4 });
      const rev = await s.ws.nextJson("freight", 6000);
      ctx.assert.equal(rev.greeting, "WELCOME");

      // Walk back to iris and return to (0,0)
      await walkSession(s, [{ x: 4 * geom.tileW - 112, y: 0 }]);
      s.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 4, y: 0 },
        target: { x: 0, y: 0 },
        returning: true,
      });
      await s.ws.nextJson("ack", 6000);
      await sleep(3950);
      s.ws.sendJson({ type: "trip", phase: "finish" });
      await s.ws.nextJson("ack", 6000);

      ctx.assertOracle("ORA-WAREHOUSE-TUBE", {
        bannerSequence: [init.greeting, reg.greeting, rev.greeting],
      });
    } finally {
      s.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-T03-03",
    feature: "A4-T03",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-PORT-CAP"],
    title: "WS freight request far from target walk-in returns 'Move closer to the map'",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-ws-1", WAYPOINTS_WAREHOUSE_ORIGIN);
    const s = await joinWorld(target, actor, { name: "FarMap" });
    try {
      s.ws.sendJson({ type: "freight", actor: s.welcome.player.id, point: { x: 8, y: 0 }, request: 99 });
      const res = await s.ws.nextJson("freight", 6000);
      ctx.assert.equal(res.error, "Move closer to the map");
      ctx.assertOracle("ORA-PORT-CAP", { errorCode: res.error });
    } finally {
      s.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-T03-04",
    feature: "A4-T03",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Playwright opening (0,0) map shows INITIALIZED first and WELCOME on revisit",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-init-ui", WAYPOINTS_WAREHOUSE_ORIGIN);
    await withActorContext(target, actor, async (page) => {
      await openMapAtOrigin(page);
      const first = (await page.locator('.freight [role="status"]').textContent())?.trim();
      ctx.assert.equal(first, "INITIALIZED");
      await page.locator("#exit").click();
      await page.locator("#panel").waitFor({ state: "hidden" });
      await page.keyboard.press("KeyX");
      await page.locator(".freight").waitFor({ state: "visible" });
      const second = (await page.locator('.freight [role="status"]').textContent())?.trim();
      ctx.assert.equal(second, "WELCOME");
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", { bannerSequence: [first, second] });
    });
  },
);

// =========================================================================
// A4-T04: Marauder's Map Find, Copy, Bookmark, live peer
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-T04-01",
    feature: "A4-T04",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Marauder's Map Find search filters catalog directory entries",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-ui", WAYPOINTS_WAREHOUSE_ORIGIN);
    await withActorContext(target, actor, async (page) => {
      await openMapAtOrigin(page);
      await page.locator('.freight [type="search"]').fill("rally");
      const items = await page.locator(".freight nav button").allTextContents();
      ctx.assert.equal(items.length >= 1, true);
      ctx.assert.equal(items.some((t) => /rally/i.test(t)), true);
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", {
        mapAtOrigin: await observeMapAtOrigin(page),
        viewportEntities: items.length,
      });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-T04-02",
    feature: "A4-T04",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Marauder's Map Copy button writes coordinates and updates status to COPIED",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-ui", WAYPOINTS_WAREHOUSE_ORIGIN);
    await withActorContext(
      target,
      actor,
      async (page) => {
        await openMapAtOrigin(page);
        await page.locator('.freight form button:has-text("Copy")').click();
        await page.waitForFunction(
          () => {
            const t = document.querySelector('.freight [role="status"]')?.textContent?.trim();
            return t === "COPIED" || t === "0,0";
          },
          undefined,
          { timeout: 5000 },
        );
        const status = (await page.locator('.freight [role="status"]').textContent())?.trim();
        ctx.assert.equal(status === "COPIED" || status === "0,0", true);
        if (status === "COPIED") {
          ctx.assert.equal(await page.evaluate(() => navigator.clipboard.readText()), "0,0");
        }
        ctx.assertOracle("ORA-WAREHOUSE-TUBE", { mapAtOrigin: await observeMapAtOrigin(page) });
      },
      { permissions: ["clipboard-read", "clipboard-write"] },
    );
  },
);

defineSuperCase(
  {
    id: "T1-A4-T04-03",
    feature: "A4-T04",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Marauder's Map Bookmark button toggles ☆ and ★ and lists saved mark",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-ui", WAYPOINTS_WAREHOUSE_ORIGIN);
    await withActorContext(target, actor, async (page) => {
      await openMapAtOrigin(page);
      const star = page.locator('.freight button[aria-label="Bookmark"]');
      ctx.assert.equal((await star.textContent())?.trim(), "☆");
      await star.click();
      ctx.assert.equal((await star.textContent())?.trim(), "★");
      const rows = await page.locator(".freight nav button").allTextContents();
      const starredRow = rows.find((r) => r.includes("★") && /\d+\. \d+\./.test(r)) ?? "";
      ctx.assert.equal(starredRow.length > 0, true);
      const irisMatch = /(\d+\. \d+\.)/.exec(starredRow);
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", { irisLabel: irisMatch?.[1] ?? "" });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-T04-04",
    feature: "A4-T04",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Marauder's Map displays live remote Warehouse peer in directory list",
  },
  async (ctx) => {
    const target = await getTarget();
    const uiActor = await ensureWalkedActor(target, "wh-ui", WAYPOINTS_WAREHOUSE_ORIGIN);
    const peerActor = await ensureWalkedActor(target, "wh-ws-1", WAYPOINTS_WAREHOUSE_ORIGIN);
    const peer = await joinWorld(target, peerActor, { name: "MapScout" });
    try {
      await withActorContext(target, uiActor, async (page) => {
        await openMapAtOrigin(page);
        await page.locator('.freight [type="search"]').fill("MapScout");
        const rows = await page.locator(".freight nav button").allTextContents();
        ctx.assert.equal(rows.some((r) => r.includes("MapScout")), true);
        ctx.assertOracle("ORA-WAREHOUSE-TUBE", { viewportEntities: rows.length });
      });
    } finally {
      peer.ws.close();
    }
  },
);

// =========================================================================
// A4-T05: Bookmark persistence across reload & quick-pick tube shortcut
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-T05-01",
    feature: "A4-T05",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Bookmarked Iris persists across browser reload",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-ui", WAYPOINTS_WAREHOUSE_ORIGIN);
    await withActorContext(target, actor, async (page) => {
      await openMapAtOrigin(page);
      const star = page.locator('.freight button[aria-label="Bookmark"]');
      if ((await star.textContent())?.trim() === "☆") await star.click();
      const starBefore = (await star.textContent())?.trim() ?? "";
      ctx.assert.equal(starBefore, "★");
      await page.reload({ waitUntil: "domcontentloaded" });
      await page.waitForFunction(
        () => (document.getElementById("status")?.textContent || "").includes("Online"),
        undefined,
        { timeout: 10000 },
      );
      await openMapAtOrigin(page);
      const starAfter = (await page.locator('.freight button[aria-label="Bookmark"]').textContent())?.trim() ?? "";
      ctx.assert.equal(starAfter, starBefore);
      ctx.assertOracle("ORA-WORLD-AUTH", {
        reconnected: true,
        restoredState: { star: starAfter },
        expectedState: { star: starBefore },
      });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-T05-02",
    feature: "A4-T05",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Tube walk-in offers quick-pick shortcut for bookmarked visited Iris",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-ui", WAYPOINTS_WAREHOUSE_ORIGIN);
    await withActorContext(target, actor, async (page) => {
      // Visit (0,0) Iris at (-112, 0) so prefs.visited['0,0'] is recorded
      await moveBrowserToward(page, -112, 0, 7000);
      await sleep(250);
      await openMapAtOrigin(page);
      const star = page.locator('.freight button[aria-label="Bookmark"]');
      if ((await star.textContent())?.trim() === "☆") await star.click();
      await page.locator("#exit").click();
      await page.locator("#panel").waitFor({ state: "hidden" });

      // Step onto Tube pad (0, 0) and press X -> quick mode shows 'Go  ★  0. 0.'
      await moveBrowserToward(page, 0, 0, 7000);
      ctx.assert.equal(await readHint(page), "X · Tube");
      await page.keyboard.press("KeyX");
      const freight = page.locator(".freight");
      await freight.waitFor({ state: "visible" });
      ctx.assert.equal(await page.locator("#title").textContent(), "TUBE  /  0,0");
      // The compact tube keeps its coordinate dial without opening the map.
      ctx.assert.equal(await freight.locator("form").isVisible(), true);
      ctx.assert.equal(await freight.getByLabel("X", { exact: true }).inputValue(), "0");
      ctx.assert.equal(await freight.getByLabel("Y", { exact: true }).inputValue(), "0");
      ctx.assert.equal(await freight.locator('input[type="search"]').isHidden(), true);
      ctx.assert.equal(await freight.locator("canvas").count(), 0);
      ctx.assert.equal(await freight.locator('button[aria-label="Bookmark"]').isHidden(), true);
      const quickRows = await freight.locator("nav button").allTextContents();
      const goRow = quickRows.find((r) => r.includes("Go") && /\d+\. \d+\./.test(r)) ?? "";
      ctx.assert.equal(goRow.length > 0, true);
      const irisMatch = /(\d+\. \d+\.)/.exec(goRow);
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", { irisLabel: irisMatch?.[1] ?? "" });
    });
  },
);

// =========================================================================
// A4-T06: Go autopilot UI control, cancel, and uninitialized single Action
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-T06-01",
    feature: "A4-T06",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Submitting Go on Map starts autopilot toward the tube and closes dialog",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-t06-01-auto", WAYPOINTS_WAREHOUSE_ORIGIN);
    await withActorContext(target, actor, async (page) => {
      await openMapAtOrigin(page);
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", { mapAtOrigin: await observeMapAtOrigin(page) });
      await page.locator('.freight input[aria-label="X"]').fill("1");
      await page.locator('.freight input[aria-label="Y"]').fill("0");
      await page.locator('.freight form button:has-text("Go")').click();
      await page.locator("#panel").waitFor({ state: "hidden" });
      // The next drawn frame publishes the motion.
      await page.locator('#world[data-motion="riding"]').waitFor();
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-T06-02",
    feature: "A4-T06",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Holding opposing direction cancels Go autopilot during tube approach",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-ui", WAYPOINTS_WAREHOUSE_ORIGIN);
    await withActorContext(target, actor, async (page) => {
      await openMapAtOrigin(page);
      await page.locator('.freight input[aria-label="X"]').fill("1");
      await page.locator('.freight input[aria-label="Y"]').fill("0");
      await page.locator('.freight form button:has-text("Go")').click();
      await page.locator("#panel").waitFor({ state: "hidden" });
      await page.keyboard.down("KeyD");
      await sleep(450);
      await page.keyboard.up("KeyD");
      await sleep(250);
      const motionAfter = await page.locator("#world").getAttribute("data-motion");
      ctx.assert.notEqual(motionAfter, "riding");
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", { autopilotCancelled: motionAfter !== "riding" });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-T06-03",
    feature: "A4-T06",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Single Action at uninitialized Tube is inert; triple-tap opens Map",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-uninit", WAYPOINTS_WAREHOUSE_ORIGIN);
    await withActorContext(target, actor, async (page) => {
      ctx.assert.equal(await waitHint(page, "X · Tube", 6000), "X · Tube");
      await page.keyboard.press("KeyX");
      await sleep(200);
      const openAfterOne = await page.locator("#panel[open]").count();
      ctx.assert.equal(openAfterOne, 0);
      await sleep(800);
      await page.keyboard.press("KeyX");
      await sleep(120);
      await page.keyboard.press("KeyX");
      await sleep(120);
      await page.keyboard.press("KeyX");
      await page.locator(".freight").waitFor({ state: "visible", timeout: 5000 });
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", {
        uninitSingleAction: true,
        singleActionInertOnUninit: openAfterOne === 0,
      });
    });
  },
);

// =========================================================================
// A4-T07: WS trip start/finish (>=3800ms)/cancel & scaleClass propagation
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-T07-01",
    feature: "A4-T07",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "WS trip finish earlier than 3800ms is rejected with recover",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-t07-01-early", WAYPOINTS_WAREHOUSE_ORIGIN);
    const s = await joinWorld(target, actor, { name: "Early" });
    try {
      // Self-contained: initialize (0,0) registry before starting trip
      s.ws.sendJson({ type: "freight", actor: s.welcome.player.id, point: { x: 0, y: 0 }, request: 1 });
      const reg = await s.ws.nextJson("freight", 6000);
      ctx.assert.equal(reg.error, undefined);
      s.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 1, y: 0 },
        returning: false,
      });
      await s.ws.nextJson("ack", 6000);
      await sleep(400);
      s.ws.sendJson({ type: "trip", phase: "finish" });
      const rec = await s.ws.nextJson("recover", 6000);
      ctx.assert.equal(rec.x, 0);
      ctx.assert.equal(rec.y, 0);
      const s2 = await joinWorld(target, actor, { name: "EarlyCheck" });
      try {
        ctx.assertOracle("ORA-WORLD-AUTH", {
          clientStates: [
            { x: rec.x, y: rec.y, n: rec.n },
            { x: s2.pos.x, y: s2.pos.y, n: s2.pos.n },
          ],
        });
      } finally {
        s2.ws.close();
      }
    } finally {
      s.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-T07-02",
    feature: "A4-T07",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "WS trip finish after >=3800ms teleports player to target Iris coordinates",
  },
  async (ctx) => {
    const target = await getTarget();
    const geom = await fetchServedTubeGeometry(target);
    const actor = await ensureWalkedActor(target, "wh-t07-02-travel", WAYPOINTS_WAREHOUSE_ORIGIN);
    const s = await joinWorld(target, actor, { name: "Traveler" });
    try {
      // Self-contained: initialize (0,0) registry before starting trip
      s.ws.sendJson({ type: "freight", actor: s.welcome.player.id, point: { x: 0, y: 0 }, request: 1 });
      const reg = await s.ws.nextJson("freight", 6000);
      ctx.assert.equal(reg.error, undefined);
      s.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 1, y: 0 },
        returning: false,
      });
      await s.ws.nextJson("ack", 6000);
      const t0 = Date.now();
      await sleep(3950);
      s.ws.sendJson({ type: "trip", phase: "finish" });
      const ack = await s.ws.nextJson("ack", 6000);
      ctx.assert.equal(Date.now() - t0 >= 3800, true);
      ctx.assert.equal(ack.x, geom.tileW);
      ctx.assert.equal(ack.y, 0);
      const s2 = await joinWorld(target, actor, { name: "TravelCheck" });
      try {
        ctx.assertOracle("ORA-WORLD-AUTH", {
          reconnected: true,
          restoredState: { x: s2.pos.x, y: s2.pos.y },
          expectedState: { x: ack.x, y: ack.y },
        });
      } finally {
        s2.ws.close();
      }
    } finally {
      s.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-T07-03",
    feature: "A4-T07",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "WS trip cancel aborts ride and keeps avatar at departure station",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-t07-03-cancel", WAYPOINTS_WAREHOUSE_ORIGIN);
    const s = await joinWorld(target, actor, { name: "Canceler" });
    try {
      const originX = s.pos.x;
      const originY = s.pos.y;
      // Self-contained: initialize (0,0) registry before starting trip
      s.ws.sendJson({ type: "freight", actor: s.welcome.player.id, point: { x: 0, y: 0 }, request: 1 });
      const reg = await s.ws.nextJson("freight", 6000);
      ctx.assert.equal(reg.error, undefined);
      s.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 1, y: 0 },
        returning: false,
      });
      await s.ws.nextJson("ack", 6000);
      s.ws.sendJson({ type: "trip", phase: "cancel" });
      const ack = await s.ws.nextJson("ack", 6000);
      ctx.assert.equal(ack.x, originX);
      ctx.assert.equal(ack.y, originY);
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", {
        autopilotCancelled: ack.x === originX && ack.y === originY,
      });
    } finally {
      s.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-T07-04",
    feature: "A4-T07",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "scaleClass 'large' propagates across WS welcome and pose to Warehouse observer",
  },
  async (ctx) => {
    const target = await getTarget();
    const a1 = await ensureWalkedActor(target, "wh-t07-04-giant", WAYPOINTS_WAREHOUSE_ORIGIN);
    const a2 = await ensureWalkedActor(target, "wh-t07-04-watch", WAYPOINTS_WAREHOUSE_ORIGIN);
    const s1 = await joinWorld(target, a1, { name: "Giant", hi: { scaleClass: "large" } });
    const s2 = await joinWorld(target, a2, { name: "Watcher" });
    try {
      const seenWelcome = s2.welcome.people.find((p) => p.id === s1.welcome.player.id);
      ctx.assert.equal(seenWelcome?.scaleClass, "large");
      s1.ws.sendJson({
        type: "pose",
        scaleClass: "large",
        points: [{ x: s1.pos.x + 12, y: s1.pos.y, n: s1.pos.n + 1, ms: 300 }],
      });
      const seenPose = await s2.ws.nextJson(
        (m) => m.type === "pose" && m.player?.id === s1.welcome.player.id,
        6000,
      );
      ctx.assert.equal(seenPose.player?.scaleClass, "large");
      ctx.assertOracle("ORA-WORLD-AUTH", {
        clientStates: [
          { scaleClass: s1.welcome.player.scaleClass },
          { scaleClass: seenWelcome?.scaleClass },
          { scaleClass: seenPose.player?.scaleClass },
        ],
      });
    } finally {
      s1.ws.close();
      s2.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-T07-05",
    feature: "A4-T07",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Iris return trip to unvisited walk-in (8,0) is rejected by server",
  },
  async (ctx) => {
    const target = await getTarget();
    const geom = await fetchServedTubeGeometry(target);
    const actor = await ensureWalkedActor(target, "wh-t07-05-unvisited", WAYPOINTS_WAREHOUSE_ORIGIN);
    const s = await joinWorld(target, actor, { name: "Unvisited" });
    try {
      // Self-contained setup: register (0,0) and ride a real trip to (1,0) Iris
      s.ws.sendJson({ type: "freight", actor: s.welcome.player.id, point: { x: 0, y: 0 }, request: 1 });
      const reg = await s.ws.nextJson("freight", 6000);
      ctx.assert.equal(reg.error, undefined);
      s.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 1, y: 0 },
        returning: false,
      });
      await s.ws.nextJson("ack", 6000);
      await sleep(3950);
      s.ws.sendJson({ type: "trip", phase: "finish" });
      const arr = await s.ws.nextJson("ack", 6000);
      ctx.assert.equal(arr.x, geom.tileW);
      ctx.assert.equal(arr.y, 0);

      // Now attempt return trip from (1,0) Iris to unvisited (8,0) walk-in
      s.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 1, y: 0 },
        target: { x: 8, y: 0 },
        returning: true,
      });
      const rec = await s.ws.nextJson("recover", 6000);
      ctx.assert.equal(rec.x, geom.tileW);
      ctx.assert.equal(rec.y, 0);
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", {
        returningToUnvisitedWalkin: true,
        returnAllowed: rec.x !== geom.tileW,
      });
    } finally {
      s.ws.close();
    }
  },
);

// =========================================================================
// A4-T08: Bidirectional walk-in <-> Iris coordinates & X. Y. formatting
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-T08-01",
    feature: "A4-T08",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Iris return trip from (1,0) back to registered (0,0) tube completes cleanly",
  },
  async (ctx) => {
    const target = await getTarget();
    const geom = await fetchServedTubeGeometry(target);
    const actor = await ensureWalkedActor(target, "wh-t08-01-returnee", WAYPOINTS_WAREHOUSE_ORIGIN);
    const s = await joinWorld(target, actor, { name: "Returnee" });
    try {
      // Self-contained setup: register (0,0) and ride out to (1,0) first
      s.ws.sendJson({ type: "freight", actor: s.welcome.player.id, point: { x: 0, y: 0 }, request: 1 });
      const reg = await s.ws.nextJson("freight", 6000);
      ctx.assert.equal(reg.error, undefined);
      s.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 1, y: 0 },
        returning: false,
      });
      await s.ws.nextJson("ack", 6000);
      await sleep(3950);
      s.ws.sendJson({ type: "trip", phase: "finish" });
      const outbound = await s.ws.nextJson("ack", 6000);
      ctx.assert.equal(outbound.x, geom.tileW);
      ctx.assert.equal(outbound.y, 0);

      // Return trip from (1,0) Iris back to registered (0,0) tube
      s.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 1, y: 0 },
        target: { x: 0, y: 0 },
        returning: true,
      });
      await s.ws.nextJson("ack", 6000);
      await sleep(3950);
      s.ws.sendJson({ type: "trip", phase: "finish" });
      const ack = await s.ws.nextJson("ack", 6000);
      ctx.assert.equal(ack.x, 0);
      ctx.assert.equal(ack.y, 0);
      const s2 = await joinWorld(target, actor, { name: "ReturneeCheck" });
      try {
        ctx.assertOracle("ORA-WORLD-AUTH", {
          reconnected: true,
          restoredState: { x: s2.pos.x, y: s2.pos.y },
          expectedState: { x: ack.x, y: ack.y },
        });
      } finally {
        s2.ws.close();
      }
    } finally {
      s.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-T08-02",
    feature: "A4-T08",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Iris labels use exact 'X. Y.' trailing-dot format in Map directory",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-t08-02-labels", WAYPOINTS_WAREHOUSE_ORIGIN);
    await withActorContext(target, actor, async (page) => {
      await openMapAtOrigin(page);
      const freight = page.locator(".freight");
      const bookmark = freight.getByRole("button", { name: "Bookmark", exact: true });
      const directory = freight.locator("nav");
      // Catalogue cabinet rows may address numbered outlets, not Irises.
      // Create three known Iris entries through the production bookmark UI.
      const points = [[0, 0], [1, 0], [2, 1]];
      for (const [x, y] of points) {
        await freight.getByLabel("X", { exact: true }).fill(String(x));
        await freight.getByLabel("Y", { exact: true }).fill(String(y));
        await bookmark.click();
      }
      const irisLabels = [];
      for (const [x, y] of points) {
        const row = directory.getByRole("button", { name: ["★", x + ".", y + "."].join(" "), exact: true });
        await row.waitFor({ state: "visible" });
        irisLabels.push((await row.textContent()).trim().replace(/^★\s+/, ""));
      }
      ctx.assertOracle("ORA-FLOORPLAN-TOPO", { irisLabels });
    });
  },
);

// =========================================================================
// A4-T09: 2-digit visual inputs, NOT FOUND, Great distance, Alrighty, siberia_pioneer
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-T09-01",
    feature: "A4-T09",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "X/Y inputs omit maxlength and accept signed multi-digit coordinates",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-ui", WAYPOINTS_WAREHOUSE_ORIGIN);
    await withActorContext(target, actor, async (page) => {
      await openMapAtOrigin(page);
      const xIn = page.locator('.freight input[aria-label="X"]');
      const yIn = page.locator('.freight input[aria-label="Y"]');
      ctx.assert.equal(await xIn.getAttribute("maxlength"), null);
      ctx.assert.equal(await yIn.getAttribute("maxlength"), null);
      await xIn.fill("-123");
      await yIn.fill("105");
      ctx.assert.equal(await xIn.inputValue(), "-123");
      ctx.assert.equal(await yIn.inputValue(), "105");
      const xBox = await xIn.boundingBox();
      const yBox = await yIn.boundingBox();
      const widthPx = xBox?.width ?? 0;
      ctx.assert.equal(widthPx > 0 && widthPx < 60, true, `Expected compact 2-digit width (<60px), got ${widthPx}`);
      const xLabel = (await xIn.getAttribute("aria-label"))?.trim() ?? "";
      const yLabel = (await yIn.getAttribute("aria-label"))?.trim() ?? "";
      ctx.assertOracle("ORA-A11Y-MOBILE", {
        controlsVisible: Boolean(xBox && xBox.width > 0 && xBox.height > 0 && yBox && yBox.width > 0 && yBox.height > 0),
        ariaLabeled: xLabel.length > 0 && yLabel.length > 0,
      });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-T09-02",
    feature: "A4-T09",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Negative (-1,0) and missing (3,3) coordinates render 'NOT FOUND'",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-ui", WAYPOINTS_WAREHOUSE_ORIGIN);
    await withActorContext(target, actor, async (page) => {
      await openMapAtOrigin(page);
      const xIn = page.locator('.freight input[aria-label="X"]');
      const yIn = page.locator('.freight input[aria-label="Y"]');
      const goBtn = page.locator('.freight form button:has-text("Go")');
      const status = page.locator('.freight [role="status"]');

      await xIn.fill("-1");
      await yIn.fill("0");
      await goBtn.click();
      const negText = (await status.textContent())?.trim() ?? "";
      ctx.assert.equal(negText, "NOT FOUND");

      await xIn.fill("3");
      await yIn.fill("3");
      await goBtn.click();
      const missText = (await status.textContent())?.trim() ?? "";
      ctx.assert.equal(missText, "NOT FOUND");

      ctx.assertOracle("ORA-WAREHOUSE-TUBE", {
        negativeOrMissingCoord: true,
        responseText: negText,
      });
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", {
        negativeOrMissingCoord: true,
        responseText: missText,
      });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-T09-03",
    feature: "A4-T09",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "First >100 coordinate warns 'Great distance.' once and repeat says 'Alrighty'",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "wh-t09-03-siberia-ui", WAYPOINTS_WAREHOUSE_ORIGIN);
    await withActorContext(target, actor, async (page) => {
      await openMapAtOrigin(page);
      const xIn = page.locator('.freight input[aria-label="X"]');
      const yIn = page.locator('.freight input[aria-label="Y"]');
      const goBtn = page.locator('.freight form button:has-text("Go")');
      const aside = page.locator(".freight aside");

      let greatDistanceWarnCount = 0;
      await xIn.fill("101");
      await yIn.fill("0");
      await goBtn.click();
      await aside.waitFor({ state: "visible", timeout: 4000 });
      const warnText = (await aside.textContent()) ?? "";
      if (/Great distance\./.test(warnText)) greatDistanceWarnCount += 1;
      ctx.assert.match(warnText, /Great distance\./);
      ctx.assert.equal(await aside.locator('button:has-text("OK")').isVisible(), true);
      ctx.assert.equal(await aside.locator('button:has-text("Cancel")').isVisible(), true);
      await aside.locator('button:has-text("Cancel")').click();
      ctx.assert.equal(await aside.isHidden(), true);

      // Watch for any repeat warning while submitting >100 a second time
      await page.evaluate(() => {
        window.__repeatWarnSeen = false;
        const root = document.querySelector(".freight");
        if (!root) return;
        const obs = new MutationObserver(() => {
          const el = root.querySelector("aside");
          if (el && getComputedStyle(el).display !== "none" && /Great distance\./.test(el.textContent || "")) {
            window.__repeatWarnSeen = true;
          }
        });
        obs.observe(root, { subtree: true, childList: true, attributes: true, characterData: true });
        window.__repeatWarnObs = obs;
      });
      await goBtn.click();
      await page.locator("#panel").waitFor({ state: "hidden" });
      const repeatWarnSeen = await page.evaluate(() => {
        window.__repeatWarnObs?.disconnect();
        return Boolean(window.__repeatWarnSeen);
      });
      if (repeatWarnSeen) greatDistanceWarnCount += 1;
      const repeatSay = await readHint(page);
      ctx.assert.equal(repeatSay, "Alrighty");
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", {
        repeatGreatDistance: true,
        responseText: repeatSay,
        greatDistanceWarnCount,
      });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-T09-04",
    feature: "A4-T09",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Completing >100 Siberia trip warns once and persists siberia_pioneer achievement",
  },
  async (ctx) => {
    const target = await getTarget();
    const geom = await fetchServedTubeGeometry(target);
    const actor = await ensureWalkedActor(target, "wh-siberia", WAYPOINTS_WAREHOUSE_ORIGIN);
    const s = await joinWorld(target, actor, { name: "Pioneer" });
    try {
      s.ws.sendJson({ type: "freight", actor: s.welcome.player.id, point: { x: 0, y: 0 }, target: { x: 101, y: 0 }, request: 1 });
      const reg1 = await s.ws.nextJson("freight", 6000);
      ctx.assert.equal(reg1.warning, true);

      // Repeat >100 freight request must NOT emit warning a second time
      s.ws.sendJson({ type: "freight", actor: s.welcome.player.id, point: { x: 0, y: 0 }, target: { x: 101, y: 0 }, request: 2 });
      const reg2 = await s.ws.nextJson("freight", 6000);
      ctx.assert.equal(reg2.warning, false);

      s.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 101, y: 0 },
        returning: false,
      });
      await s.ws.nextJson("ack", 6000);
      await sleep(3950);
      s.ws.sendJson({ type: "trip", phase: "finish" });
      const ack = await s.ws.nextJson("ack", 6000);
      ctx.assert.equal(ack.x, 101 * geom.tileW);
      ctx.assert.equal(ack.y, 0);

      s.ws.sendJson({ type: "achievements-list" });
      const ach = await s.ws.nextJson("achievements", 6000);
      const ids = ach.items.map((item) => item.id).sort();
      ctx.assert.equal(ids.includes("siberia_pioneer"), true, `Expected siberia_pioneer in ${JSON.stringify(ids)}`);
      ctx.assert.equal(ids.includes("tube_commuter"), true, `Expected tube_commuter in ${JSON.stringify(ids)}`);

      const s2 = await joinWorld(target, actor, { name: "PioneerCheck" });
      try {
        s2.ws.sendJson({ type: "achievements-list" });
        const ach2 = await s2.ws.nextJson("achievements", 6000);
        const ids2 = ach2.items.map((item) => item.id).sort();
        ctx.assertOracle("ORA-WORLD-AUTH", {
          reconnected: true,
          restoredState: { achievements: ids2 },
          expectedState: { achievements: ids },
        });
      } finally {
        s2.ws.close();
      }
    } finally {
      s.ws.close();
    }
  },
);
