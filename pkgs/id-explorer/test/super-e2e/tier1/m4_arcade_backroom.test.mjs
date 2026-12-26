import { readFile } from "node:fs/promises";
import {
  acquireTarget,
  httpFetch,
  openBrowserSession,
  openWebSocket,
  signInLaunchpad,
} from "../harness/clients.mjs";
import { defineSuperCase, onSuiteCleanup } from "../harness/oracles.mjs";

const CHESS_START = "rnbqkbnrpppppppp" + ".".repeat(32) + "PPPPPPPPRNBQKBNR";
const CHESS_START_FEN = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const CHESS_E4_BOARD =
  "rnbqkbnrpppppppp" + ".".repeat(20) + "P" + ".".repeat(11) + "PPPP.PPPRNBQKBNR";
const CHESS_E4_FEN = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1";

let sharedTargetPromise = null;
let sharedBrowserSessionPromise = null;
let sharedActorPromises = new Map();

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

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

async function withActorContext(target, actor, fn, opts = {}) {
  const shared = await getBrowser(target);
  const context = await shared.browser.newContext({
    ignoreHTTPSErrors: true,
    serviceWorkers: opts.serviceWorkers ?? "block",
    viewport: opts.viewport ?? { width: 1280, height: 800 },
    isMobile: opts.isMobile ?? false,
    hasTouch: opts.hasTouch ?? false,
    reducedMotion: opts.reducedMotion ?? "no-preference",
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
    if (opts.configureContext) await opts.configureContext(context);
    if (opts.initScript) await context.addInitScript(opts.initScript);
    const page = await context.newPage();
    page.setDefaultTimeout(opts.timeoutMs ?? 12000);
    const pageErrors = [];
    page.on("pageerror", (err) => pageErrors.push(err.message));
    const dest = opts.path ?? "/try/super/";
    await page.goto(target.origin + dest, { waitUntil: "domcontentloaded" });
    return await fn(page, context, pageErrors);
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
  const key = crypto.randomUUID();
  ws.sendJson({
    type: "hi",
    key,
    name: extra.name ?? "Tester",
    color: extra.color ?? "#74f3c5",
    batch: 0,
    registry: 1,
    syncState: 1,
    ...(extra.hi ?? {}),
  });
  const welcome = await ws.nextJson("welcome", 8000);
  // Drain the initial join ack emitted by SuperWorld.save
  const initAck = await ws.nextJson("ack", 6000);
  return { ws, welcome, pos: { x: initAck.x, y: initAck.y, n: initAck.n } };
}

const BREAKROOM_SHUTTER = Object.freeze({ x: -72, y: 1310, w: 20, h: 120 });
const BREAKROOM_DOOR_APPROACH_WEST = Object.freeze({ x: -110, y: 1310 });
const BREAKROOM_DOOR_EXIT_EAST = Object.freeze({ x: -10, y: 1310 });
const BREAKROOM_DOOR_APPROACH_EAST = Object.freeze({ x: -34, y: 1310 });
const BREAKROOM_DOOR_EXIT_WEST = Object.freeze({ x: -134, y: 1310 });

function crossesBreakroomShutter(from, to) {
  const minX = BREAKROOM_SHUTTER.x - BREAKROOM_SHUTTER.w / 2;
  const maxX = BREAKROOM_SHUTTER.x + BREAKROOM_SHUTTER.w / 2;
  const minY = BREAKROOM_SHUTTER.y - BREAKROOM_SHUTTER.h / 2 - 15;
  const maxY = BREAKROOM_SHUTTER.y + BREAKROOM_SHUTTER.h / 2 + 15;
  if (Math.max(from.x, to.x) < minX || Math.min(from.x, to.x) > maxX) return false;
  if (Math.abs(to.x - from.x) < 0.01) {
    return Math.max(from.y, to.y) >= minY && Math.min(from.y, to.y) <= maxY;
  }
  for (const edgeX of [minX, BREAKROOM_SHUTTER.x, maxX]) {
    const t = (edgeX - from.x) / (to.x - from.x);
    if (t < 0 || t > 1) continue;
    const yAt = from.y + (to.y - from.y) * t;
    if (yAt >= minY && yAt <= maxY) return true;
  }
  return false;
}

function latestBreakroomState(session) {
  let state = session.welcome?.state?.breakroom ?? { rev: 0, value: false };
  for (const f of session.ws.frames) {
    const m = f.json;
    if (m?.type === "edit" && m.key === "breakroom" && typeof m.rev === "number" && m.error === undefined) {
      if (m.rev >= (state.rev ?? 0)) {
        state = { rev: m.rev, value: m.value };
      }
    }
  }
  return state;
}

async function ensureBreakroomOpen(session) {
  let cur = latestBreakroomState(session);
  for (let attempt = 0; attempt < 3; attempt++) {
    const latest = latestBreakroomState(session);
    if ((latest.rev ?? 0) >= (cur.rev ?? 0)) cur = latest;
    if (cur.value !== true) return;
    const sentAt = performance.now();
    session.ws.sendJson({
      type: "edit",
      key: "breakroom",
      rev: cur.rev ?? 0,
      value: false,
    });
    const frame = await session.ws.nextFrame(
      (f) =>
        f.receivedAt >= sentAt &&
        f.json?.type === "edit" &&
        f.json?.key === "breakroom" &&
        (f.json.error !== undefined || f.json.rev > (cur.rev ?? 0)),
      6000,
    );
    const reply = frame.json;
    if (reply.error === undefined && reply.value === false) return;
    if (reply.error === "Changed by another player") {
      if (reply.value === false) return;
      if (typeof reply.rev === "number" && reply.rev >= (cur.rev ?? 0)) {
        cur = { rev: reply.rev, value: reply.value };
      }
      continue;
    }
    throw new Error(`Failed to open breakroom shutter: ${reply.error ?? JSON.stringify(reply)}`);
  }
  throw new Error("Failed to open breakroom shutter after 3 retries");
}

async function walkSession(session, waypoints, extraFields = {}) {
  let cursor = session.pos;
  let pending = [];
  const flush = async () => {
    if (pending.length === 0) return;
    const { points, totalDist } = buildTrace(session.pos, pending, session.pos.n);
    pending = [];
    if (points.length === 0) return;
    const waitMs = Math.max(0, Math.ceil(((totalDist - 120) / 395) * 1000) + 180);
    if (waitMs > 0) await sleep(waitMs);
    session.ws.sendJson({
      type: "pose",
      name: extraFields.name ?? "Tester",
      color: extraFields.color ?? "#74f3c5",
      points,
      ...extraFields,
    });
    const reply = await session.ws.nextJson((m) => m.type === "ack" || m.type === "recover", 8000);
    if (reply.type !== "ack") {
      throw new Error(`walkSession rejected with recover at (${reply.x}, ${reply.y}, n=${reply.n})`);
    }
    session.pos = { x: reply.x, y: reply.y, n: reply.n };
    cursor = session.pos;
  };
  for (const wp of waypoints) {
    if (crossesBreakroomShutter(cursor, wp)) {
      const eastbound = wp.x >= cursor.x;
      const approach = eastbound ? BREAKROOM_DOOR_APPROACH_WEST : BREAKROOM_DOOR_APPROACH_EAST;
      const exit = eastbound ? BREAKROOM_DOOR_EXIT_EAST : BREAKROOM_DOOR_EXIT_WEST;
      pending.push(approach);
      await flush();
      await ensureBreakroomOpen(session);
      pending.push(exit);
      await flush();
      pending.push(wp);
      cursor = wp;
    } else {
      pending.push(wp);
      cursor = wp;
    }
  }
  await flush();
  return session.pos;
}

async function walkFreshActorTo(target, label, waypoints) {
  const actor = await getActor(target, label);
  const session = await joinWorld(target, actor, { name: label });
  try {
    await walkSession(session, waypoints, { name: label });
    return { actor, pos: session.pos, welcome: session.welcome };
  } finally {
    session.ws.close();
    await session.ws.waitForClose(4000);
  }
}

async function waitOnline(page) {
  await page.waitForFunction(
    () => (document.getElementById("status")?.textContent || "").includes("Online"),
    undefined,
    { timeout: 10000 },
  );
}

async function moveBrowserToward(page, targetX, targetY, timeoutMs = 12000) {
  const deadline = Date.now() + timeoutMs;
  const canvas = page.locator("#world");
  await canvas.focus();
  let heldX = null;
  let heldY = null;
  let holdingShift = false;
  const setKey = async (next, prev) => {
    if (prev === next) return prev;
    if (prev) await page.keyboard.up(prev);
    if (next) await page.keyboard.down(next);
    return next;
  };
  try {
    await page.keyboard.down("ShiftLeft");
    holdingShift = true;
    while (Date.now() < deadline) {
      const pos = await page.evaluate(() => {
        const el = document.getElementById("world");
        return { x: Number(el?.dataset.x), y: Number(el?.dataset.y) };
      });
      const dx = targetX - pos.x;
      const dy = targetY - pos.y;
      if (Math.abs(dx) <= 18 && Math.abs(dy) <= 18) return pos;
      const wantX = Math.abs(dx) > 14 ? (dx > 0 ? "KeyD" : "KeyA") : null;
      const wantY = Math.abs(dy) > 14 ? (dy > 0 ? "KeyS" : "KeyW") : null;
      heldX = await setKey(wantX, heldX);
      heldY = await setKey(wantY, heldY);
      await sleep(60);
    }
    return await page.evaluate(() => {
      const el = document.getElementById("world");
      return { x: Number(el?.dataset.x), y: Number(el?.dataset.y) };
    });
  } finally {
    if (heldX) await page.keyboard.up(heldX);
    if (heldY) await page.keyboard.up(heldY);
    if (holdingShift) await page.keyboard.up("ShiftLeft");
  }
}

async function readHint(page) {
  return (await page.locator("#hint").textContent())?.trim() ?? "";
}

async function waitHint(page, matcher, timeoutMs = 6000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const h = await readHint(page);
    const ok =
      typeof matcher === "function"
        ? matcher(h)
        : typeof matcher === "string"
          ? h === matcher
          : matcher.test(h);
    if (ok) return h;
    await sleep(100);
  }
  return await readHint(page);
}

function boardToFenPlacement(board) {
  const ranks = [];
  for (let r = 0; r < 8; r++) {
    let empty = 0;
    let row = "";
    for (let c = 0; c < 8; c++) {
      const ch = board[r * 8 + c];
      if (ch === ".") empty += 1;
      else {
        if (empty > 0) {
          row += String(empty);
          empty = 0;
        }
        row += ch;
      }
    }
    if (empty > 0) row += String(empty);
    ranks.push(row);
  }
  return ranks.join("/");
}

function stateToFen(s) {
  const ep = s.ep >= 0 ? "abcdefgh"[s.ep % 8] + (8 - (s.ep >> 3)) : "-";
  return `${boardToFenPlacement(s.board)} ${s.turn} ${s.rights || "-"} ${ep} 0 1`;
}

function toOracleBalls(rawBalls) {
  return rawBalls.map((b) => (b === null ? null : { x: b[0], y: b[1] }));
}

function makeRackBalls() {
  const balls = [[190, 190]];
  let n = 1;
  for (let col = 0; col < 5; col++) {
    for (let row = 0; row <= col; row++) {
      const slot = n === 5 ? 8 : n === 8 ? 5 : n;
      balls[slot] = [470 + 21 * col, 190 + 24.1 * (row - col / 2)];
      n += 1;
    }
  }
  return balls;
}

async function fetchServedFloorLayout(target) {
  const res = await httpFetch(target, "/try/super/floor.mjs");
  if (res.status !== 200) {
    throw new Error(`Expected 200 for /try/super/floor.mjs, got ${res.status}`);
  }
  const src = await res.text();
  const num = (v) => Number(v);

  const backroomPlanMatch = /\[\s*['"]Backroom['"]\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*\]/.exec(src);
  if (!backroomPlanMatch) throw new Error("Missing Backroom plan bounds in served floor.mjs");
  const backroomBounds = {
    left: num(backroomPlanMatch[1]),
    top: num(backroomPlanMatch[2]),
    right: num(backroomPlanMatch[3]),
    bottom: num(backroomPlanMatch[4]),
  };

  let arcadeDoor = null;
  for (const m of src.matchAll(/shutter\(\s*['"]breakroom['"]\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)\s*\)/g)) {
    const w = num(m[3]);
    const h = num(m[4]);
    if (w < h) {
      arcadeDoor = { x: num(m[1]), y: num(m[2]) };
      break;
    }
  }
  if (!arcadeDoor) throw new Error("Missing vertical breakroom shutter in served floor.mjs");

  const placed = [];
  for (const m of src.matchAll(/place\(\s*['"]([a-z]+)['"]\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)/g)) {
    placed.push({ kind: m[1], x: num(m[2]), y: num(m[3]), w: num(m[4]), h: num(m[5]) });
  }
  const seats = [];
  for (const m of src.matchAll(/seat\(\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*['"][^'"]+['"](?:\s*,\s*(\{[^}]*\}))?\s*\)/g)) {
    seats.push({ x: num(m[1]), y: num(m[2]), extra: m[3] || "" });
  }

  const findSingle = (kind) => {
    const found = placed.find((o) => o.kind === kind);
    if (!found) throw new Error(`Missing '${kind}' placement in served floor.mjs`);
    return { x: found.x, y: found.y };
  };
  const chessChairs = seats.filter((s) => /activity\s*:\s*['"]chess['"]/.test(s.extra));
  const swOccupied = [...placed, ...seats].some(
    (o) =>
      o.kind !== "wall" &&
      o.kind !== "shutter" &&
      o.x > backroomBounds.left + 10 &&
      o.x < 230 &&
      o.y > 1620 &&
      o.y < backroomBounds.bottom - 10,
  );

  // Parse cabinet rows: for(const [y,groups,count] of [[1450,[-1110,-445],3],[978,[-1210,-785,-360],2]])
  const cabSpecMatch = /for\s*\(\s*const\s*\[\s*y\s*,\s*groups\s*,\s*count\s*\]\s*of\s*(\[\[[\s\S]*?\]\])\s*\)/.exec(src);
  if (!cabSpecMatch) throw new Error("Missing cabinet layout spec in served floor.mjs");
  const dyMatch = /for\s*\(\s*const\s*dy\s*of\s*\[([^\]]+)\]\s*\)/.exec(src);
  const stepMatch = /cx\s*\+\s*(\d+(?:\.\d+)?)\s*\*\s*\(\s*i\s*-\s*\(\s*count\s*-\s*1\s*\)\s*\/\s*2\s*\)/.exec(src);
  if (!dyMatch || !stepMatch) throw new Error("Missing cabinet dy/step spec in served floor.mjs");
  const dys = dyMatch[1].split(",").map((v) => num(v.trim()));
  const stepX = num(stepMatch[1]);
  const rows = [];
  for (const rm of cabSpecMatch[1].matchAll(/\[\s*(-?\d+(?:\.\d+)?)\s*,\s*\[([^\]]+)\]\s*,\s*(\d+)\s*\]/g)) {
    rows.push({
      y: num(rm[1]),
      groups: rm[2].split(",").map((v) => num(v.trim())),
      count: num(rm[3]),
    });
  }
  const cabinets = [];
  for (const row of rows) {
    for (const cx of row.groups) {
      for (const dy of dys) {
        for (let i = 0; i < row.count; i++) {
          cabinets.push({
            x: cx + stepX * (i - (row.count - 1) / 2),
            y: row.y + dy,
            facing: dy ? "south" : "north",
          });
        }
      }
    }
  }

  return {
    backroomBounds,
    arcadeDoor,
    pool: findSingle("pool"),
    chess: findSingle("chess"),
    chessChairs,
    fridge: findSingle("fridge"),
    sink: findSingle("sink"),
    crtDesk: findSingle("crt"),
    swCornerEmpty: !swOccupied,
    cabinets,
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

// Pre-walk shared paths cleanly using valid Waypoints
const WAYPOINTS_ARCADE_BTN = [
  { x: -550, y: 3200 },
  { x: 920, y: 3200 },
  { x: 920, y: 2240 },
  { x: -304, y: 2240 },
  { x: -304, y: 1920 },
];
const WAYPOINTS_ARCADE_CAB = [
  { x: -550, y: 3200 },
  { x: 920, y: 3200 },
  { x: 920, y: 2240 },
  { x: -694, y: 2240 },
  { x: -694, y: 1700 },
  { x: -1110, y: 1700 },
  { x: -1110, y: 1655 },
];
const WAYPOINTS_ARCADE_TO_POOL = [
  { x: -550, y: 3200 },
  { x: 920, y: 3200 },
  { x: 920, y: 2240 },
  { x: -694, y: 2240 },
  { x: -694, y: 1840 },
  { x: -694, y: 1310 },
  { x: 440, y: 1310 },
];

// =========================================================================
// A4-C01: 24 curated arcade cabinets, rally first, embed cabinet=1
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-C01-01",
    feature: "A4-C01",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Store API serves catalog listings eligible for Arcade cabinets",
  },
  async (ctx) => {
    const target = await getTarget();
    const res = await httpFetch(target, "/try/store/api");
    ctx.assert.equal(res.status, 200);
    const body = await res.json();
    ctx.assert.equal(Array.isArray(body.listings), true);
    const eligible = body.listings.filter((x) => x.namespace === "id" && !x.hidden && x.id !== "super");
    ctx.assert.equal(eligible.length >= 24, true, `Expected >= 24 eligible listings, got ${eligible.length}`);
    ctx.assert.equal(eligible.every((g) => typeof g.launch === "string" && g.launch.length > 0), true);
    const a1 = await getActor(target, "arcade-cat-1");
    const a2 = await getActor(target, "arcade-cat-2");
    const s1 = await joinWorld(target, a1, { name: "Cat1" });
    const s2 = await joinWorld(target, a2, { name: "Cat2" });
    try {
      ctx.assertOracle("ORA-WORLD-AUTH", {
        clientStates: [
          { arcadeOpen: s1.welcome.state.arcade?.value ?? false, lineup: s1.welcome.state.arcadeLineup?.value ?? [] },
          { arcadeOpen: s2.welcome.state.arcade?.value ?? false, lineup: s2.welcome.state.arcadeLineup?.value ?? [] },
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
    id: "T1-A4-C01-02",
    feature: "A4-C01",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "/try/player/?embed=cabinet&cabinet=1 renders data-cabinet='1'",
  },
  async (ctx) => {
    const target = await getTarget();
    const res = await httpFetch(target, "/try/player/?embed=cabinet&cabinet=1");
    ctx.assert.equal(res.status, 200);
    const html = await res.text();
    ctx.assert.match(html, /data-cabinet="1"/);
    await withActorContext(
      target,
      null,
      async (page, _c, pageErrors) => {
        const attr = await page.locator("body").getAttribute("data-cabinet");
        ctx.assert.equal(attr, "1");
        ctx.assert.deepEqual(pageErrors, []);
        const visibleCount = await page.evaluate(() => {
          const nodes = [...document.querySelectorAll("button, a, canvas, [role='button'], input, select")];
          return nodes.filter((el) => {
            const r = el.getBoundingClientRect();
            const cs = getComputedStyle(el);
            return (
              r.width > 0 &&
              r.height > 0 &&
              cs.display !== "none" &&
              cs.visibility !== "hidden" &&
              Number(cs.opacity) > 0
            );
          }).length;
        });
        ctx.assert.equal(visibleCount >= 1, true, `Expected >= 1 visible control, got ${visibleCount}`);
        ctx.assertOracle("ORA-A11Y-MOBILE", { controlsVisible: visibleCount >= 1 });
      },
      { path: "/try/player/?embed=cabinet&cabinet=1" },
    );
  },
);

defineSuperCase(
  {
    id: "T1-A4-C01-03",
    feature: "A4-C01",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Cabinet embed query strips chrome on player, realms, and tables routes",
  },
  async (ctx) => {
    const target = await getTarget();
    const paths = [
      "/try/player/?cabinet=1",
      "/try/realms/?cabinet=1",
      "/try/tables/?cabinet=1",
    ];
    let firstVisibleText = "";
    for (const p of paths) {
      const res = await httpFetch(target, p);
      ctx.assert.equal(res.status, 200, `Expected 200 for ${p}`);
      const html = await res.text();
      ctx.assert.match(html, /data-cabinet="1"/, `Missing data-cabinet="1" on ${p}`);
      if (!firstVisibleText) {
        firstVisibleText = html
          .replace(/<script[\s\S]*?<\/script>/gi, " ")
          .replace(/<style[\s\S]*?<\/style>/gi, " ")
          .replace(/<[^>]+>/g, " ")
          .replace(/\s+/g, " ")
          .trim();
      }
    }
    ctx.assert.equal(firstVisibleText.length > 0, true);
    ctx.assertOracle("ORA-FLOORPLAN-TOPO", { arrivalText: firstVisibleText });
  },
);

defineSuperCase(
  {
    id: "T1-A4-C01-04",
    feature: "A4-C01",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "First Arcade cabinet slot presents Rally when approached",
  },
  async (ctx) => {
    const target = await getTarget();
    const { actor } = await walkFreshActorTo(target, "arcade-rally", WAYPOINTS_ARCADE_CAB);
    const screenYBefore = await withActorContext(target, await getActor(target, "arcade-start-check"), async (p) => {
      await waitOnline(p);
      return Number(await p.locator("#world").getAttribute("data-y"));
    });
    await withActorContext(target, actor, async (page) => {
      await waitOnline(page);
      // Front-west bank, leftmost north-facing cabinet (slot 0) is Rally
      await moveBrowserToward(page, -1266, 1490, 8000);
      const hint = await waitHint(page, "X · Rally", 6000);
      ctx.assert.equal(hint, "X · Rally", `Expected 'X · Rally' at slot 0, got '${hint}'`);
      const screenYAfter = Number(await page.locator("#world").getAttribute("data-y"));
      ctx.assert.equal(screenYAfter < screenYBefore, true);
      ctx.assertOracle("ORA-FLOORPLAN-TOPO", {
        movedNorth: screenYAfter < screenYBefore,
        screenYBefore,
        screenYAfter,
      });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-C01-05",
    feature: "A4-C01",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "All 24 Arcade cabinet bays expose interactive labels across front and back rows",
  },
  async (ctx) => {
    const target = await getTarget();
    const layout = await fetchServedFloorLayout(target);
    ctx.assert.equal(layout.cabinets.length, 24, `Expected 24 served cabinets, got ${layout.cabinets.length}`);
    const { actor } = await walkFreshActorTo(target, "arcade-all-24", WAYPOINTS_ARCADE_CAB);
    const byY = new Map();
    for (const cab of layout.cabinets) {
      if (!byY.has(cab.y)) byY.set(cab.y, []);
      byY.get(cab.y).push(cab);
    }
    const orderedYs = [...byY.keys()].sort((a, b) => a - b); // north to south
    const frontNorth = byY.get(orderedYs[2]).sort((a, b) => a.x - b.x);
    const frontSouth = byY.get(orderedYs[3]).sort((a, b) => a.x - b.x);
    const backSouth = byY.get(orderedYs[1]).sort((a, b) => a.x - b.x);
    const backNorth = byY.get(orderedYs[0]).sort((a, b) => a.x - b.x);
    // Keep all row transits on the west aisle (x=-1360) so gap to breakroom shutter (-72, 1310) stays >= 208.89px (> 150px auto-close reach).
    const visitOrder = [
      { x: -1360, y: frontSouth[0].y + 52, transit: true },
      { x: -1360, y: frontNorth[0].y - 52, transit: true },
      ...frontNorth.map((c) => ({ x: c.x, y: c.y - 52 })),
      { x: -1360, y: frontNorth[0].y - 52, transit: true },
      { x: -1360, y: frontSouth[0].y + 52, transit: true },
      ...frontSouth.map((c) => ({ x: c.x, y: c.y + 52 })),
      { x: -1360, y: frontSouth[0].y + 52, transit: true },
      { x: -1360, y: backSouth[0].y + 52, transit: true },
      ...backSouth.map((c) => ({ x: c.x, y: c.y + 52 })),
      { x: -1360, y: backSouth[0].y + 52, transit: true },
      { x: -1360, y: backNorth[0].y - 52, transit: true },
      ...backNorth.map((c) => ({ x: c.x, y: c.y - 52 })),
    ];

    const seenBays = [];
    const seenLabels = new Set();
    await withActorContext(target, actor, async (page) => {
      await waitOnline(page);
      let screenYBefore = null;
      let screenYAfter = null;
      for (const stop of visitOrder) {
        const pos = await moveBrowserToward(page, stop.x, stop.y, 10000);
        if (stop.transit) continue;
        if (stop.y === frontSouth[0].y + 52 && screenYBefore === null) {
          screenYBefore = pos.y;
        }
        if (stop.y === backNorth[0].y - 52) {
          screenYAfter = pos.y;
        }
        const h = await waitHint(page, (s) => s.startsWith("X · "), 4000);
        ctx.assert.equal(h.startsWith("X · "), true, `Missing cabinet hint at (${stop.x}, ${stop.y}), got '${h}'`);
        seenBays.push({ x: stop.x, y: stop.y, label: h.slice(4) });
        seenLabels.add(h.slice(4));
      }
      ctx.assert.equal(seenBays.length, 24, `Expected all 24 bays sampled, got ${seenBays.length}`);
      ctx.assert.equal(seenLabels.has("Rally"), true, `Expected Rally among ${JSON.stringify([...seenLabels])}`);
      ctx.assert.equal(seenLabels.size, 24, `Expected 24 distinct cabinet labels, got ${seenLabels.size}: ${JSON.stringify([...seenLabels])}`);
      ctx.assert.equal(screenYAfter < screenYBefore, true, `Expected north move (${screenYBefore} -> ${screenYAfter})`);
      ctx.assertOracle("ORA-FLOORPLAN-TOPO", {
        movedNorth: screenYAfter < screenYBefore,
        screenYBefore,
        screenYAfter,
      });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-C01-06",
    feature: "A4-C01",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Pressing X at Rally cabinet opens full game overlay with accessible controls",
  },
  async (ctx) => {
    const target = await getTarget();
    const { actor } = await walkFreshActorTo(target, "arcade-rally-panel", WAYPOINTS_ARCADE_CAB);
    await withActorContext(target, actor, async (page) => {
      await waitOnline(page);
      await moveBrowserToward(page, -1266, 1490, 10000);
      const hint = await waitHint(page, "X · Rally", 6000);
      ctx.assert.equal(hint, "X · Rally");
      await page.keyboard.press("KeyX");
      await page.locator("#panel[open]").waitFor({ state: "visible" });
      const title = await page.locator("#title").textContent();
      ctx.assert.equal(title, "Rally");
      const labels = await page.locator("#panel .r-tools button").allTextContents();
      ctx.assert.deepEqual(labels, ["Play Jade", "Practice", "Pause", "Next tick", "Finish", "Replay"]);
      const a11yCheck = await page.evaluate(() => {
        const btns = [...document.querySelectorAll("#panel .r-tools button")];
        const visibleBtns = btns.filter((b) => {
          if (b.hidden) return false;
          const r = b.getBoundingClientRect();
          const cs = getComputedStyle(b);
          return r.width > 0 && r.height > 0 && cs.display !== "none" && cs.visibility !== "hidden";
        });
        const allNamed = btns.length === 6 && btns.every((b) => {
          const name = (b.getAttribute("aria-label") || b.textContent || "").trim();
          return name.length > 0;
        });
        return {
          visibleCount: visibleBtns.length,
          visibleNames: visibleBtns.map((b) => (b.textContent || "").trim()),
          allNamed,
        };
      });
      ctx.assert.equal(a11yCheck.visibleNames.includes("Play Jade"), true);
      ctx.assert.equal(a11yCheck.visibleNames.includes("Practice"), true);
      ctx.assertOracle("ORA-A11Y-MOBILE", {
        controlsVisible: a11yCheck.visibleCount >= 2,
        ariaLabeled: a11yCheck.allNamed,
      });
    });
  },
);

// =========================================================================
// A4-C02: Cabinet overlay, spectate WS game/view, rally/rally-input WS ops
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-C02-01",
    feature: "A4-C02",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "WS edit rally claims a turn and rejects concurrent claim by a second peer",
  },
  async (ctx) => {
    const target = await getTarget();
    const a1 = await getActor(target, "rally-ws-1");
    const a2 = await getActor(target, "rally-ws-2");
    const s1 = await joinWorld(target, a1, { name: "R1" });
    const s2 = await joinWorld(target, a2, { name: "R2" });
    try {
      const base = s1.welcome.state.rally ?? { rev: 0, value: { a: 0, b: 0, side: "a", round: 0, turn: "", until: 0 } };
      const now = Date.now();
      const claim = { ...base.value, turn: s1.welcome.player.id, until: now + 30000 };
      s1.ws.sendJson({ type: "edit", key: "rally", rev: base.rev, value: claim });
      const e1 = await s1.ws.nextJson((m) => m.type === "edit" && m.key === "rally");
      ctx.assert.equal(e1.error, undefined);
      ctx.assert.equal(e1.value.turn, s1.welcome.player.id);
      const e2seen = await s2.ws.nextJson((m) => m.type === "edit" && m.key === "rally");
      ctx.assert.equal(e2seen.value.turn, s1.welcome.player.id);

      // Second peer tries to steal active turn at latest rev
      s2.ws.sendJson({
        type: "edit",
        key: "rally",
        rev: e1.rev,
        value: { ...e1.value, turn: s2.welcome.player.id, until: now + 30000 },
      });
      const denied = await s2.ws.nextJson((m) => m.type === "edit" && m.key === "rally");
      ctx.assert.equal(denied.error, "Turn unavailable");
      ctx.assertOracle("ORA-WORLD-AUTH", {
        clientStates: [
          { turn: e1.value.turn, rev: e1.rev },
          { turn: e2seen.value.turn, rev: e2seen.rev },
        ],
      });
      // Release turn cleanly
      s1.ws.sendJson({
        type: "edit",
        key: "rally",
        rev: e1.rev,
        value: { ...e1.value, turn: "", until: 0, side: e1.value.side === "a" ? "b" : "a", round: e1.value.round + 1 },
      });
      await s1.ws.nextJson((m) => m.type === "edit" && m.key === "rally" && m.value.turn === "");
    } finally {
      s1.ws.close();
      s2.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-C02-02",
    feature: "A4-C02",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-RANK-TRUST"],
    title: "WS rally-input accepts legal batches and rejects invalid control codes",
  },
  async (ctx) => {
    const target = await getTarget();
    const a1 = await getActor(target, "rally-ws-1");
    const s1 = await joinWorld(target, a1, { name: "R1" });
    try {
      const base = s1.welcome.state.rally ?? { rev: 0, value: { a: 0, b: 0, side: "a", round: 0, turn: "", until: 0 } };
      const cleanBase = base.value.round === 6 ? { a: 0, b: 0, side: "a", round: 0, turn: "", until: 0 } : base.value;
      const claim = { ...cleanBase, turn: s1.welcome.player.id, until: Date.now() + 30000 };
      s1.ws.sendJson({ type: "edit", key: "rally", rev: base.rev, value: claim });
      const active = await s1.ws.nextJson((m) => m.type === "edit" && m.key === "rally");
      ctx.assert.equal(active.error, undefined);

      // Valid batch (neutral + right)
      s1.ws.sendJson({
        type: "rally-input",
        until: active.value.until,
        tick: 0,
        controls: [-2, -1, -1],
        paused: false,
        share: false,
      });
      await sleep(120);
      // Invalid control code (999 > 480) triggers rally-error
      s1.ws.sendJson({
        type: "rally-input",
        until: active.value.until,
        tick: 3,
        controls: [999],
        paused: false,
        share: false,
      });
      const errMsg = await s1.ws.nextJson("rally-error", 6000);
      ctx.assert.equal(errMsg.type, "rally-error");
      ctx.assertOracle("ORA-RANK-TRUST", { tampered: true, rejected: errMsg.type === "rally-error" });

      // Release turn cleanly
      s1.ws.sendJson({
        type: "edit",
        key: "rally",
        rev: active.rev,
        value: { ...active.value, turn: "", until: 0, side: active.value.side === "a" ? "b" : "a", round: active.value.round + 1 },
      });
      await s1.ws.nextJson((m) => m.type === "edit" && m.key === "rally");
    } finally {
      s1.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-C02-03",
    feature: "A4-C02",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "WS pose broadcasts server-derived game='rally' and view snapshot to spectators",
  },
  async (ctx) => {
    const target = await getTarget();
    const a1 = await getActor(target, "rally-ws-1");
    const a2 = await getActor(target, "rally-ws-2");
    const s1 = await joinWorld(target, a1, { name: "R1" });
    const s2 = await joinWorld(target, a2, { name: "R2" });
    try {
      const base = s1.welcome.state.rally ?? { rev: 0, value: { a: 0, b: 0, side: "a", round: 0, turn: "", until: 0 } };
      const cleanBase = base.value.round === 6 ? { a: 0, b: 0, side: "a", round: 0, turn: "", until: 0 } : base.value;
      const claim = { ...cleanBase, turn: s1.welcome.player.id, until: Date.now() + 30000 };
      s1.ws.sendJson({ type: "edit", key: "rally", rev: base.rev, value: claim });
      const active = await s1.ws.nextJson((m) => m.type === "edit" && m.key === "rally");
      await s2.ws.nextJson((m) => m.type === "edit" && m.key === "rally");

      // Send 2 legal ticks then broadcast pose attempting to spoof view
      s1.ws.sendJson({
        type: "rally-input",
        until: active.value.until,
        tick: 0,
        controls: [-2, -2],
        paused: false,
        share: false,
      });
      await sleep(80);
      s1.ws.sendJson({ type: "pose", game: "rally", view: "SPOOFED-VIEW", points: [] });
      const seen = await s2.ws.nextJson((m) => m.type === "pose" && m.player?.id === s1.welcome.player.id && m.player?.game === "rally");
      ctx.assert.equal(seen.player.game, "rally");
      ctx.assert.notEqual(seen.player.view, "SPOOFED-VIEW");
      const snap = JSON.parse(seen.player.view);
      ctx.assert.equal(Array.isArray(snap), true);
      ctx.assert.equal(snap.length, 12);
      ctx.assert.equal(snap[2], 2);
      ctx.assertOracle("ORA-WORLD-AUTH", {
        clientStates: [{ game: "rally", tick: 2 }, { game: seen.player.game, tick: snap[2] }],
      });

      s1.ws.sendJson({
        type: "edit",
        key: "rally",
        rev: active.rev,
        value: { ...active.value, turn: "", until: 0, side: active.value.side === "a" ? "b" : "a", round: active.value.round + 1 },
      });
      await s1.ws.nextJson((m) => m.type === "edit" && m.key === "rally");
    } finally {
      s1.ws.close();
      s2.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-C02-04",
    feature: "A4-C02",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Releasing Rally turn advances round and alternates side a to b",
  },
  async (ctx) => {
    const target = await getTarget();
    const a1 = await getActor(target, "rally-ws-1");
    const a2 = await getActor(target, "rally-ws-2");
    const s1 = await joinWorld(target, a1, { name: "R1" });
    const s2 = await joinWorld(target, a2, { name: "R2" });
    try {
      const base = s1.welcome.state.rally ?? { rev: 0, value: { a: 0, b: 0, side: "a", round: 0, turn: "", until: 0 } };
      const cleanBase = base.value.round === 6 ? { a: 0, b: 0, side: "a", round: 0, turn: "", until: 0 } : base.value;
      const beforeSide = cleanBase.side;
      const beforeRound = cleanBase.round;
      s1.ws.sendJson({
        type: "edit",
        key: "rally",
        rev: base.rev,
        value: { ...cleanBase, turn: s1.welcome.player.id, until: Date.now() + 30000 },
      });
      const claimed = await s1.ws.nextJson((m) => m.type === "edit" && m.key === "rally");
      await s2.ws.nextJson((m) => m.type === "edit" && m.key === "rally");
      s1.ws.sendJson({
        type: "edit",
        key: "rally",
        rev: claimed.rev,
        value: {
          ...claimed.value,
          turn: "",
          until: 0,
          side: beforeSide === "a" ? "b" : "a",
          round: beforeRound + 1,
        },
      });
      const done = await s1.ws.nextJson((m) => m.type === "edit" && m.key === "rally");
      const done2 = await s2.ws.nextJson((m) => m.type === "edit" && m.key === "rally");
      ctx.assert.equal(done.value.turn, "");
      ctx.assert.equal(done.value.round, beforeRound + 1);
      ctx.assert.equal(done.value.side, beforeSide === "a" ? "b" : "a");
      ctx.assertOracle("ORA-WORLD-AUTH", {
        clientStates: [
          { round: done.value.round, side: done.value.side },
          { round: done2.value.round, side: done2.value.side },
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
    id: "T1-A4-C02-05",
    feature: "A4-C02",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Stale revision edit on Rally fixture is rejected cleanly",
  },
  async (ctx) => {
    const target = await getTarget();
    const a1 = await getActor(target, "rally-ws-1");
    const s1 = await joinWorld(target, a1, { name: "R1" });
    try {
      const base = s1.welcome.state.rally ?? { rev: 0, value: { a: 0, b: 0, side: "a", round: 0, turn: "", until: 0 } };
      s1.ws.sendJson({
        type: "edit",
        key: "rally",
        rev: base.rev + 99,
        value: { ...base.value, turn: s1.welcome.player.id, until: Date.now() + 30000 },
      });
      const res = await s1.ws.nextJson((m) => m.type === "edit" && m.key === "rally");
      ctx.assert.equal(res.error, "Changed by another player");
      ctx.assertOracle("ORA-WORLD-AUTH", {
        staleRev: true,
        rejected: Boolean(res.error),
        conflictError: res.error,
      });
    } finally {
      s1.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-C02-06",
    feature: "A4-C02",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Rally Practice overlay runs Pause/Next tick distinctly and restores focus on close",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "arcade-rally");
    await withActorContext(target, actor, async (page) => {
      await waitOnline(page);
      await moveBrowserToward(page, -1266, 1490, 6000);
      await waitHint(page, "X · Rally", 5000);
      await page.keyboard.press("KeyX");
      await page.locator("#panel[open]").waitFor({ state: "visible" });
      await page.locator("#panel [data-practice]").click();
      await sleep(200);
      const tickBtn = page.locator("#panel [data-tick]");
      const pauseBtn = page.locator("#panel [data-pause]");
      ctx.assert.equal(await tickBtn.isHidden(), true);
      await pauseBtn.click();
      ctx.assert.equal((await pauseBtn.textContent())?.trim(), "Resume");
      ctx.assert.equal(await tickBtn.isVisible(), true);
      await tickBtn.click();
      ctx.assert.equal((await pauseBtn.textContent())?.trim(), "Resume");
      const pauseBox = await pauseBtn.boundingBox();
      const tickBox = await tickBtn.boundingBox();
      const controlsVisible = Boolean(pauseBox && pauseBox.width > 0 && pauseBox.height > 0 && tickBox && tickBox.width > 0 && tickBox.height > 0);
      await page.locator("#exit").click();
      await page.locator("#panel").waitFor({ state: "hidden" });
      const activeId = await page.evaluate(() => document.activeElement?.id || "");
      ctx.assert.equal(activeId, "world");
      ctx.assertOracle("ORA-A11Y-MOBILE", { focusRestored: activeId === "world", controlsVisible });
    });
  },
);

// =========================================================================
// A4-C03: Empty-room rotation & curation invariants
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-C03-01",
    feature: "A4-C03",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Closing empty Arcade shutter rotates arcadeLineup from recent non-core poses",
  },
  async (ctx) => {
    const target = await getTarget();
    const { actor } = await walkFreshActorTo(target, "arcade-btn", WAYPOINTS_ARCADE_BTN);
    const s = await joinWorld(target, actor, { name: "Curator" });
    try {
      // Emit valid poses playing non-core game 'battleship' and core game 'rally'
      s.ws.sendJson({ type: "pose", game: "battleship", points: [] });
      s.ws.sendJson({ type: "pose", game: "rally", points: [] });
      s.ws.sendJson({ type: "pose", game: "invalid!!id", points: [] });
      await s.ws.nextJson("ack");
      await s.ws.nextJson("ack");
      await s.ws.nextJson("ack");

      const rev = s.welcome.state.arcade?.rev ?? 0;
      s.ws.sendJson({ type: "edit", key: "arcade", rev, value: true });
      const closed = await s.ws.nextJson((m) => m.type === "edit" && m.key === "arcade");
      ctx.assert.equal(closed.error, undefined);
      ctx.assert.equal(closed.value, true);

      const lineup = await s.ws.nextJson((m) => m.type === "edit" && m.key === "arcadeLineup", 6000);
      ctx.assert.equal(Array.isArray(lineup.value), true);
      ctx.assert.equal(lineup.value.includes("battleship"), true);
      ctx.assert.equal(lineup.value.includes("rally"), false, "Core pinned game must not enter rotated shortlist");
      ctx.assert.equal(lineup.value.includes("invalid!!id"), false);
      ctx.assertOracle("ORA-WORLD-AUTH", {
        roomOccupants: 0,
        gateClosed: closed.value,
        rotationApplied: lineup.value.includes("battleship"),
      });
    } finally {
      s.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-C03-02",
    feature: "A4-C03",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Reopening Arcade shutter updates authoritative state for subsequent peers",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "arcade-btn");
    const s = await joinWorld(target, actor, { name: "Curator" });
    try {
      const rev = s.welcome.state.arcade?.rev ?? 0;
      s.ws.sendJson({ type: "edit", key: "arcade", rev, value: false });
      const opened = await s.ws.nextJson((m) => m.type === "edit" && m.key === "arcade");
      ctx.assert.equal(opened.error, undefined);
      ctx.assert.equal(opened.value, false);

      const observer = await joinWorld(target, await getActor(target, "arcade-obs"), { name: "Obs" });
      try {
        ctx.assert.equal(observer.welcome.state.arcade.value, false);
        ctx.assertOracle("ORA-WORLD-AUTH", {
          clientStates: [
            { arcade: opened.value },
            { arcade: observer.welcome.state.arcade.value },
          ],
        });
      } finally {
        observer.ws.close();
      }
    } finally {
      s.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-C03-03",
    feature: "A4-C03",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Single visitor repeating poses does not duplicate a game in arcadeLineup",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "arcade-btn");
    const s = await joinWorld(target, actor, { name: "Curator" });
    try {
      for (let i = 0; i < 4; i++) {
        s.ws.sendJson({ type: "pose", game: "checkers", points: [] });
        await s.ws.nextJson("ack");
      }
      const rev = s.welcome.state.arcade?.rev ?? 0;
      s.ws.sendJson({ type: "edit", key: "arcade", rev, value: true });
      const closed = await s.ws.nextJson((m) => m.type === "edit" && m.key === "arcade");
      ctx.assert.equal(closed.value, true);
      const lineup = await s.ws.nextJson((m) => m.type === "edit" && m.key === "arcadeLineup");
      const count = lineup.value.filter((id) => id === "checkers").length;
      ctx.assert.equal(count, 1, `Expected checkers deduplicated to 1 entry, got ${count}`);
      // Reopen shutter immediately for downstream Arcade tests
      s.ws.sendJson({ type: "edit", key: "arcade", rev: closed.rev, value: false });
      await s.ws.nextJson((m) => m.type === "edit" && m.key === "arcade");
      ctx.assertOracle("ORA-WORLD-AUTH", {
        roomOccupants: 0,
        gateClosed: closed.value === true,
        rotationApplied: count === 1,
      });
    } finally {
      s.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-C03-04",
    feature: "A4-C03",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Rotated arcadeLineup persists across reconnect into fresh welcome state",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "arcade-obs");
    const s = await joinWorld(target, actor, { name: "Obs" });
    try {
      const lineup = s.welcome.state.arcadeLineup;
      ctx.assert.equal(Array.isArray(lineup?.value), true);
      ctx.assert.equal(lineup.value.includes("checkers"), true);
      ctx.assertOracle("ORA-WORLD-AUTH", {
        reconnected: true,
        restoredState: { hasCheckers: lineup.value.includes("checkers") },
        expectedState: { hasCheckers: true },
      });
    } finally {
      s.ws.close();
    }
  },
);

// =========================================================================
// A4-C04: Arcade shutter close occupancy / reach enforcement
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-C04-01",
    feature: "A4-C04",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Arcade shutter close is refused with 'Room in use' when Arcade is occupied",
  },
  async (ctx) => {
    const target = await getTarget();
    const btnActor = await getActor(target, "arcade-btn");
    const occActor = await getActor(target, "arcade-rally");
    const sBtn = await joinWorld(target, btnActor, { name: "Btn" });
    const sOcc = await joinWorld(target, occActor, { name: "Occ" });
    try {
      const revBefore = sBtn.welcome.state.arcade?.rev ?? 0;
      const lineupBefore = sBtn.welcome.state.arcadeLineup?.rev ?? 0;
      sBtn.ws.sendJson({ type: "edit", key: "arcade", rev: revBefore, value: true });
      const refused = await sBtn.ws.nextJson((m) => m.type === "edit" && m.key === "arcade");
      ctx.assert.equal(refused.error, "Room in use");
      ctx.assert.equal(refused.value, false);
      ctx.assert.equal(refused.rev, revBefore);
      const sCheck = await joinWorld(target, btnActor, { name: "BtnCheck" });
      try {
        ctx.assertOracle("ORA-WORLD-AUTH", {
          roomOccupants: 1,
          gateClosed: refused.value === true,
          rotationApplied: (sCheck.welcome.state.arcadeLineup?.rev ?? 0) !== lineupBefore,
        });
      } finally {
        sCheck.ws.close();
      }
    } finally {
      sBtn.ws.close();
      sOcc.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-C04-02",
    feature: "A4-C04",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Arcade shutter close from Reception is refused with 'Move closer to the control'",
  },
  async (ctx) => {
    const target = await getTarget();
    const farActor = await getActor(target, "arcade-far-reception");
    const s = await joinWorld(target, farActor, { name: "Far" });
    try {
      const rev = s.welcome.state.arcade?.rev ?? 0;
      s.ws.sendJson({ type: "edit", key: "arcade", rev, value: true });
      const refused = await s.ws.nextJson((m) => m.type === "edit" && m.key === "arcade");
      ctx.assert.equal(refused.error, "Move closer to the control");
      ctx.assertOracle("ORA-WORLD-AUTH", {
        roomOccupants: 0,
        gateClosed: refused.value === true,
      });
    } finally {
      s.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-C04-03",
    feature: "A4-C04",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Arcade shutter close succeeds once occupant leaves Arcade",
  },
  async (ctx) => {
    const target = await getTarget();
    const btnActor = await getActor(target, "arcade-btn");
    const sBtn = await joinWorld(target, btnActor, { name: "Btn" });
    try {
      const rev = sBtn.welcome.state.arcade?.rev ?? 0;
      sBtn.ws.sendJson({ type: "edit", key: "arcade", rev, value: true });
      const closed = await sBtn.ws.nextJson((m) => m.type === "edit" && m.key === "arcade");
      ctx.assert.equal(closed.error, undefined);
      ctx.assert.equal(closed.value, true);
      // Restore open
      sBtn.ws.sendJson({ type: "edit", key: "arcade", rev: closed.rev, value: false });
      const open = await sBtn.ws.nextJson((m) => m.type === "edit" && m.key === "arcade");
      ctx.assert.equal(open.value, false);
      ctx.assertOracle("ORA-WORLD-AUTH", {
        roomOccupants: 0,
        gateClosed: closed.value,
      });
    } finally {
      sBtn.ws.close();
    }
  },
);

// =========================================================================
// A4-B01: Backroom discovery via East Arcade doorway & ORA-FLOORPLAN-TOPO
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-B01-01",
    feature: "A4-B01",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Reception welcome text hides secret Backroom, Warehouse, and tube spoilers",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "reception-spoiler-check");
    await withActorContext(target, actor, async (page) => {
      await waitOnline(page);
      const hint = await readHint(page);
      await moveBrowserToward(page, -550, 2905, 5000);
      await page.keyboard.press("KeyX");
      await page.locator("#panel[open]").waitFor({ state: "visible" });
      const panelText = ((await page.locator("#content").textContent()) ?? "").trim();
      const combined = `${hint} ${panelText}`;
      ctx.assert.equal(panelText.length > 0, true);
      ctx.assertOracle("ORA-FLOORPLAN-TOPO", { arrivalText: combined });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-B01-02",
    feature: "A4-B01",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Backroom discovery via East Arcade doorway matches ORA-FLOORPLAN-TOPO layout",
  },
  async (ctx) => {
    const target = await getTarget();
    const layout = await fetchServedFloorLayout(target);
    const { actor } = await walkFreshActorTo(target, "backroom-ui", WAYPOINTS_ARCADE_TO_POOL);
    await withActorContext(target, actor, async (page) => {
      await waitOnline(page);
      // Verify live browser encounters every served Backroom fixture & blank SW corner
      const roomLabel = (await page.locator("#room").textContent())?.trim();
      ctx.assert.equal(roomLabel, "Backroom");
      const poolHint = await waitHint(page, "X · Pool", 6000);
      ctx.assert.equal(poolHint, "X · Pool");

      // Check Chess & both chairs along clear west lane (x=440)
      await moveBrowserToward(page, 440, layout.chessChairs[0].y, 6000);
      await moveBrowserToward(page, 505, layout.chessChairs[0].y, 5000);
      const chairNorthHint = await waitHint(page, /Sit|Chess/, 5000);
      ctx.assert.match(chairNorthHint, /Sit|Chess/);
      await moveBrowserToward(page, 440, layout.chessChairs[0].y, 5000);
      await moveBrowserToward(page, 440, layout.chessChairs[1].y, 5000);
      await moveBrowserToward(page, 505, layout.chessChairs[1].y, 5000);
      const chairSouthHint = await waitHint(page, /Sit|Chess/, 5000);
      ctx.assert.match(chairSouthHint, /Sit|Chess/);

      // Walk to Sink & observe hint
      await moveBrowserToward(page, 440, 1710, 5000);
      await moveBrowserToward(page, layout.sink.x, 1720, 5000);
      const sinkHint = await waitHint(page, "X · Sink", 5000);
      ctx.assert.equal(sinkHint, "X · Sink");

      // Walk to South-wall Fridge & observe hint (#28237)
      await moveBrowserToward(page, layout.fridge.x, 1710, 6000);
      const fridgeHint = await waitHint(page, "X · Fridge", 5000);
      ctx.assert.equal(fridgeHint, "X · Fridge");

      // Walk to CRT desk & observe hint via west lane (clears Chess & Pool tables, matching T1-A4-B05-01 / M4-BR-24/25)
      await moveBrowserToward(page, 440, 1000, 7000);
      await moveBrowserToward(page, 645, 1000, 6000);
      await moveBrowserToward(page, 645, 880, 6000);
      const crtHint = await waitHint(page, "X · Computer", 5000);
      ctx.assert.equal(crtHint, "X · Computer");

      // Verify SW corner is blank/empty (clear Pool corner (538, 1200) via (440, 1000))
      await moveBrowserToward(page, 440, 1000, 7000);
      await moveBrowserToward(page, 440, 1200, 6000);
      await moveBrowserToward(page, 100, 1700, 9000);
      const swHint = await waitHint(page, "", 4000);

      // Strict ORA-FLOORPLAN-TOPO check using real served coordinates from GET /try/super/floor.mjs.
      ctx.assertOracle("ORA-FLOORPLAN-TOPO", {
        backroom: {
          arcadeDoor: layout.arcadeDoor,
          pool: layout.pool,
          chess: layout.chess,
          chessChairs: layout.chessChairs.length,
          fridge: layout.fridge,
          sink: layout.sink,
          crtDesk: layout.crtDesk,
          swCornerEmpty: layout.swCornerEmpty && swHint === "",
        },
      });
    });
  },
);

// =========================================================================
// A4-B02: Backroom Pool table persistence, UI buttons, ZERO leaderboard
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-B02-01",
    feature: "A4-B02",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS", "ORA-WORLD-AUTH"],
    title: "Pool table manual ball edit persists across reconnect and converges across 2 peers",
  },
  async (ctx) => {
    const target = await getTarget();
    const { actor: a1 } = await walkFreshActorTo(target, "pool-ws-1", WAYPOINTS_ARCADE_TO_POOL);
    const { actor: a2 } = await walkFreshActorTo(target, "pool-ws-2", WAYPOINTS_ARCADE_TO_POOL);
    const s1 = await joinWorld(target, a1, { name: "P1" });
    const s2 = await joinWorld(target, a2, { name: "P2" });
    try {
      const prev = s1.welcome.state.pool;
      const startBalls = prev?.value?.balls ?? makeRackBalls();
      const movedBalls = startBalls.map((b, i) => (i === 0 ? [b[0] + 15, b[1] + 5] : b));
      const editId = crypto.randomUUID();
      s1.ws.sendJson({
        type: "edit",
        key: "pool",
        rev: prev?.rev ?? 0,
        value: { id: editId, balls: movedBalls },
      });
      const e1 = await s1.ws.nextJson((m) => m.type === "edit" && m.key === "pool");
      const e2 = await s2.ws.nextJson((m) => m.type === "edit" && m.key === "pool");
      ctx.assert.equal(e1.error, undefined);
      ctx.assert.deepEqual(e1.value.balls, e2.value.balls);
      ctx.assertOracle("ORA-BACKROOM-PROPS", { poolBalls: toOracleBalls(e1.value.balls) });

      // Reconnect peer 1 and confirm persistence
      s1.ws.close();
      await s1.ws.waitForClose(4000);
      const s1b = await joinWorld(target, a1, { name: "P1" });
      try {
        ctx.assert.deepEqual(s1b.welcome.state.pool.value.balls, e1.value.balls);
        ctx.assertOracle("ORA-WORLD-AUTH", {
          reconnected: true,
          restoredState: s1b.welcome.state.pool.value.balls,
          expectedState: e1.value.balls,
        });
      } finally {
        s1b.ws.close();
      }
    } finally {
      s1.ws.close();
      s2.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-B02-02",
    feature: "A4-B02",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS", "ORA-WORLD-AUTH"],
    title: "Playwright Pool Strike runs real shot and persists 16-ball outcome to peer WS",
  },
  async (ctx) => {
    const target = await getTarget();
    const uiActor = await getActor(target, "backroom-ui");
    const peerActor = await getActor(target, "pool-ws-2");
    const peer = await joinWorld(target, peerActor, { name: "P2" });
    try {
      await withActorContext(target, uiActor, async (page) => {
        await waitOnline(page);
        await moveBrowserToward(page, 440, 1310, 12000);
        await page.keyboard.press("KeyX");
        await page.locator("#panel[open]").waitFor({ state: "visible" });
        await page.locator("[data-rack]").click();
        const racked = await peer.ws.nextJson((m) => m.type === "edit" && m.key === "pool", 6000);
        ctx.assert.equal(racked.value.balls.length, 16);
        await page.locator("[data-hit]").click({ timeout: 8000 });
        const shotMsg = await peer.ws.nextJson((m) => m.type === "edit" && m.key === "pool" && m.value?.shot, 8000);
        ctx.assert.equal(shotMsg.value.balls.length, 16);
        ctx.assertOracle("ORA-BACKROOM-PROPS", { poolBalls: toOracleBalls(shotMsg.value.balls) });
        const checkPeer = await joinWorld(target, await getActor(target, "pool-ws-check"), { name: "PCheck" });
        try {
          ctx.assertOracle("ORA-WORLD-AUTH", {
            clientStates: [
              { balls: shotMsg.value.balls },
              { balls: checkPeer.welcome.state.pool?.value?.balls },
            ],
          });
        } finally {
          checkPeer.ws.close();
        }
      });
    } finally {
      peer.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-B02-03",
    feature: "A4-B02",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "WS pool edit rejects out-of-reach, illegal multi-ball move, and stale revision",
  },
  async (ctx) => {
    const target = await getTarget();
    const farActor = await getActor(target, "arcade-far-reception");
    const nearActor = await getActor(target, "pool-ws-1");
    const sFar = await joinWorld(target, farActor, { name: "Far" });
    const sNear = await joinWorld(target, nearActor, { name: "P1" });
    try {
      const prev = sNear.welcome.state.pool;
      const cur = prev.value.balls;
      // Out of reach
      sFar.ws.sendJson({ type: "edit", key: "pool", rev: prev.rev, value: { balls: cur } });
      const eFar = await sFar.ws.nextJson((m) => m.type === "edit" && m.key === "pool");
      ctx.assert.equal(eFar.error, "Move closer to the fixture");

      // Illegal pocket/deletion of ball 0
      const deleted = cur.map((b, i) => (i === 0 ? null : b));
      sNear.ws.sendJson({ type: "edit", key: "pool", rev: prev.rev, value: { balls: deleted } });
      const eDel = await sNear.ws.nextJson((m) => m.type === "edit" && m.key === "pool");
      ctx.assert.equal(eDel.error, "Illegal pool update");

      // Stale rev
      sNear.ws.sendJson({ type: "edit", key: "pool", rev: Math.max(0, prev.rev - 1), value: { balls: cur } });
      const eStale = await sNear.ws.nextJson((m) => m.type === "edit" && m.key === "pool");
      ctx.assert.equal(eStale.error, "Changed by another player");
      ctx.assertOracle("ORA-WORLD-AUTH", {
        staleRev: true,
        rejected: Boolean(eStale.error),
        conflictError: eStale.error,
      });
    } finally {
      sFar.ws.close();
      sNear.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-B02-04",
    feature: "A4-B02",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS", "ORA-RANK-TRUST"],
    title: "Playwright Pool UI exposes Edit/Rack/Strike/Power/Ball with zero scoreboard DOM",
  },
  async (ctx) => {
    const target = await getTarget();
    const uiActor = await getActor(target, "backroom-ui");
    await withActorContext(target, uiActor, async (page) => {
      await waitOnline(page);
      await moveBrowserToward(page, 440, 1310, 10000);
      await page.keyboard.press("KeyX");
      await page.locator("#panel[open]").waitFor({ state: "visible" });
      ctx.assert.equal(await page.locator("#title").textContent(), "Pool");
      ctx.assert.equal(await page.locator("[data-edit]").textContent(), "Edit");
      ctx.assert.equal(await page.locator("[data-rack]").textContent(), "Rack");
      ctx.assert.equal(await page.locator("[data-hit]").textContent(), "Strike");
      ctx.assert.equal(await page.locator('input[aria-label="Power"]').isVisible(), true);

      // Toggle Edit mode to verify Ball selector and Done label
      await page.locator("[data-edit]").click();
      ctx.assert.equal(await page.locator("[data-edit]").textContent(), "Done");
      ctx.assert.equal(await page.locator('select[aria-label="Ball"]').isVisible(), true);

      // Verify ZERO scoreboard / leaderboard / score text inside Pool panel
      const scoreboardDomCount = await page.evaluate(() => {
        const panel = document.getElementById("panel");
        const nodes = panel.querySelectorAll("[class*='score'],[class*='leader'],[id*='score'],[id*='leader'],table");
        const txt = (panel.textContent || "").toLowerCase();
        return nodes.length + (/(leaderboard|high score|scoreboard|\bscore\b)/.test(txt) ? 1 : 0);
      });
      ctx.assertOracle("ORA-BACKROOM-PROPS", { poolScoreboardDom: scoreboardDomCount });
      ctx.assertOracle("ORA-RANK-TRUST", { appId: "super-backroom-pool", scoreboardDomCount });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-B02-05",
    feature: "A4-B02",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-RANK-TRUST", "ORA-BACKROOM-PROPS"],
    title: "Pool leaderboard API refuses reads and writes with pool_has_no_score",
  },
  async (ctx) => {
    const target = await getTarget();
    for (const scope of ["super-backroom-pool", "super-backroom-%70ool"]) {
      const getRes = await httpFetch(target, `/try/league/api?scope=${scope}`);
      ctx.assert.equal(getRes.status, 200);
      const getBody = await getRes.json();
      ctx.assert.equal(getBody.disabled, true);
      ctx.assert.equal(getBody.reason, "pool_has_no_score");
      ctx.assert.deepEqual(getBody.rows, []);
      ctx.assertOracle("ORA-RANK-TRUST", {
        appId: scope,
        writeResponse: getBody,
        rows: getBody.rows,
      });
    }
    const postRes = await httpFetch(target, "/try/league/api?scope=super-backroom-pool", {
      method: "POST",
      headers: { "content-type": "application/json", origin: target.origin },
      body: JSON.stringify({ score: 999, scope: "super-backroom-pool" }),
    });
    ctx.assert.equal([400, 401, 403, 405, 409, 422].includes(postRes.status), true);
    const afterRes = await httpFetch(target, "/try/league/api?scope=super-backroom-pool");
    ctx.assert.equal(afterRes.status, 200);
    const afterBody = await afterRes.json();
    ctx.assert.equal(afterBody.disabled, true);
    ctx.assertOracle("ORA-BACKROOM-PROPS", { poolLeaderboardRows: afterBody.rows.length });
  },
);

// =========================================================================
// A4-B03: Backroom Chess table persistence, Flip table, illegal move check
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-B03-01",
    feature: "A4-B03",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "WS chess edit legal move e2-e4 persists and converges across peers",
  },
  async (ctx) => {
    const target = await getTarget();
    const { actor: a1 } = await walkFreshActorTo(target, "chess-ws-1", [
      ...WAYPOINTS_ARCADE_TO_POOL,
      { x: 440, y: 1540 },
    ]);
    const { actor: a2 } = await walkFreshActorTo(target, "chess-ws-2", [
      ...WAYPOINTS_ARCADE_TO_POOL,
      { x: 440, y: 1540 },
    ]);
    const s1 = await joinWorld(target, a1, { name: "C1" });
    const s2 = await joinWorld(target, a2, { name: "C2" });
    try {
      const prev = s1.welcome.state.chess;
      const flipped = prev?.value?.flipped ?? false;
      let rev = prev?.rev ?? 0;
      if (prev && prev.value.board !== CHESS_START) {
        s1.ws.sendJson({
          type: "edit",
          key: "chess",
          rev,
          value: { board: CHESS_START, turn: "w", rights: "KQkq", ep: -1, flipped },
        });
        const resetMsg = await s1.ws.nextJson((m) => m.type === "edit" && m.key === "chess");
        await s2.ws.nextJson((m) => m.type === "edit" && m.key === "chess");
        rev = resetMsg.rev;
      }
      const next = { board: CHESS_E4_BOARD, turn: "b", rights: "KQkq", ep: 44, flipped, last: [52, 36] };
      s1.ws.sendJson({ type: "edit", key: "chess", rev, value: next });
      const e1 = await s1.ws.nextJson((m) => m.type === "edit" && m.key === "chess");
      const e2 = await s2.ws.nextJson((m) => m.type === "edit" && m.key === "chess");
      ctx.assert.equal(e1.error, undefined);
      ctx.assert.equal(stateToFen(e1.value), CHESS_E4_FEN);
      ctx.assert.deepEqual(e1.value, e2.value);
      ctx.assertOracle("ORA-WORLD-AUTH", {
        clientStates: [
          { fen: stateToFen(e1.value), flipped: e1.value.flipped },
          { fen: stateToFen(e2.value), flipped: e2.value.flipped },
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
    id: "T1-A4-B03-02",
    feature: "A4-B03",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "WS chess edit rejects illegal move and leaves persistent FEN unchanged",
  },
  async (ctx) => {
    const target = await getTarget();
    const a1 = await getActor(target, "chess-ws-1");
    const s1 = await joinWorld(target, a1, { name: "C1" });
    try {
      const prev = s1.welcome.state.chess;
      const beforeFen = stateToFen(prev.value);
      // Illegal white move when it is black's turn (or teleport queen)
      const badBoard = "Q" + prev.value.board.slice(1);
      s1.ws.sendJson({
        type: "edit",
        key: "chess",
        rev: prev.rev,
        value: { ...prev.value, board: badBoard, turn: "w", last: [59, 0] },
      });
      const refused = await s1.ws.nextJson((m) => m.type === "edit" && m.key === "chess");
      ctx.assert.equal(refused.error, "Illegal board update");
      const afterFen = stateToFen(refused.value);
      ctx.assertOracle("ORA-BACKROOM-PROPS", {
        illegalChessMove: true,
        illegalChessRejected: refused.error === "Illegal board update",
        chessFenBefore: beforeFen,
        chessFenAfter: afterFen,
      });
    } finally {
      s1.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-B03-03",
    feature: "A4-B03",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS", "ORA-WORLD-AUTH"],
    title: "Playwright Chess Flip table preserves FEN across flip and peer reload",
  },
  async (ctx) => {
    const target = await getTarget();
    const { actor: uiActor } = await walkFreshActorTo(target, "chess-ui", [
      ...WAYPOINTS_ARCADE_TO_POOL,
      { x: 460, y: 1540 },
    ]);
    const peerActor = await getActor(target, "chess-ws-2");
    const peer = await joinWorld(target, peerActor, { name: "C2" });
    try {
      const beforeRaw = peer.welcome.state.chess.value;
      const beforeMode = beforeRaw.mode ?? "chess";
      const beforeChess = beforeRaw.chess ?? beforeRaw;
      const beforeFen = stateToFen(beforeChess);
      const wantMode = beforeMode === "checkers" ? "chess" : "checkers";
      await withActorContext(target, uiActor, async (page) => {
        await waitOnline(page);
        await waitHint(page, "X · Chess", 6000);
        await page.keyboard.press("KeyX");
        await page.locator("#panel[open]").waitFor({ state: "visible" });
        ctx.assert.equal(await page.locator("#title").textContent(), "Chess");
        const count = await page.locator(".br-board [data-coord]").count();
        ctx.assert.equal(count, 64);
        const flipBtn = page.locator("[data-flip]");
        ctx.assert.equal(await flipBtn.getAttribute("aria-pressed"), String(beforeMode === "checkers"));
        await flipBtn.click();
        const flipMsg = await peer.ws.nextJson((m) => m.type === "edit" && m.key === "chess", 6000);
        ctx.assert.equal(flipMsg.value.mode, wantMode);
        ctx.assert.equal(await flipBtn.getAttribute("aria-pressed"), String(wantMode === "checkers"));
        ctx.assert.match((await flipBtn.getAttribute("aria-label")) || "", wantMode === "checkers" ? /to chess/i : /to checkers/i);
        const afterFen = stateToFen(flipMsg.value.chess);
        ctx.assert.equal(afterFen, beforeFen);
        ctx.assertOracle("ORA-BACKROOM-PROPS", {
          flipTablePressed: true,
          flipped: flipMsg.value.mode !== beforeMode,
          chessFenBefore: beforeFen,
          chessFenAfter: afterFen,
        });
        await page.reload({ waitUntil: "domcontentloaded" });
        await waitOnline(page);
        await waitHint(page, "X · Chess", 6000);
        await page.keyboard.press("KeyX");
        await page.locator("#panel[open]").waitFor({ state: "visible" });
        const persistedPressed = await page.locator("[data-flip]").getAttribute("aria-pressed");
        ctx.assert.equal(persistedPressed, String(wantMode === "checkers"));
        ctx.assertOracle("ORA-WORLD-AUTH", {
          reconnected: true,
          restoredState: { mode: persistedPressed === "true" ? "checkers" : "chess" },
          expectedState: { mode: wantMode },
        });
      });
    } finally {
      peer.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-B03-04",
    feature: "A4-B03",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Playwright active chess-mode New game uses 2-step confirmation and restores CHESS_START_FEN",
  },
  async (ctx) => {
    const target = await getTarget();
    const uiActor = await getActor(target, "chess-ui");
    const peerActor = await getActor(target, "chess-ws-2");
    const peer = await joinWorld(target, peerActor, { name: "C2" });
    try {
      const beforeRaw = peer.welcome.state.chess.value;
      const beforeMode = beforeRaw.mode ?? "chess";
      await withActorContext(target, uiActor, async (page) => {
        await waitOnline(page);
        await waitHint(page, "X · Chess", 6000);
        await page.keyboard.press("KeyX");
        await page.locator("#panel[open]").waitFor({ state: "visible" });
        // Ensure Chess mode is active before confirming Chess board reset (#28268).
        if (beforeMode === "checkers") {
          await page.locator("[data-flip]").click();
          const flippedBack = await peer.ws.nextJson((m) => m.type === "edit" && m.key === "chess", 6000);
          ctx.assert.equal(flippedBack.value.mode, "chess");
        }
        const resetBtn = page.locator("[data-reset]");
        ctx.assert.equal(await resetBtn.textContent(), "New game");
        await resetBtn.click();
        ctx.assert.equal(await resetBtn.textContent(), "Reset board?");
        await resetBtn.click();
        const resetMsg = await peer.ws.nextJson((m) => m.type === "edit" && m.key === "chess", 6000);
        ctx.assert.equal(resetMsg.value.mode, "chess");
        ctx.assert.equal(stateToFen(resetMsg.value.chess), CHESS_START_FEN);
        ctx.assertOracle("ORA-WORLD-AUTH", {
          clientStates: [
            { fen: stateToFen(resetMsg.value.chess), mode: resetMsg.value.mode },
            { fen: CHESS_START_FEN, mode: "chess" },
          ],
        });
      });
    } finally {
      peer.ws.close();
    }
  },
);

// =========================================================================
// A4-B04: Backroom Fridge persistence, empty interior, Sink & SW corner
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-B04-01",
    feature: "A4-B04",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "WS fridge edit toggles open/close and persists across reconnect and peer",
  },
  async (ctx) => {
    const target = await getTarget();
    const { actor: a1 } = await walkFreshActorTo(target, "fridge-ws-1", [
      ...WAYPOINTS_ARCADE_TO_POOL,
      { x: 446, y: 1710 },
    ]);
    const a2 = await getActor(target, "pool-ws-2");
    const s1 = await joinWorld(target, a1, { name: "F1" });
    const s2 = await joinWorld(target, a2, { name: "P2" });
    try {
      const rev0 = s1.welcome.state.fridge?.rev ?? 0;
      s1.ws.sendJson({ type: "edit", key: "fridge", rev: rev0, value: { open: true } });
      const e1 = await s1.ws.nextJson((m) => m.type === "edit" && m.key === "fridge");
      const e2 = await s2.ws.nextJson((m) => m.type === "edit" && m.key === "fridge");
      ctx.assert.equal(e1.error, undefined);
      ctx.assert.deepEqual(e1.value, { open: true });
      ctx.assert.deepEqual(e2.value, { open: true });

      // Close back
      s1.ws.sendJson({ type: "edit", key: "fridge", rev: e1.rev, value: { open: false } });
      const c1 = await s1.ws.nextJson((m) => m.type === "edit" && m.key === "fridge");
      const c2 = await s2.ws.nextJson((m) => m.type === "edit" && m.key === "fridge");
      ctx.assert.deepEqual(c1.value, { open: false });
      ctx.assertOracle("ORA-WORLD-AUTH", {
        clientStates: [
          { open: c1.value.open },
          { open: c2.value.open },
        ],
      });
      // Reconnect peer 1 and verify persistence
      s1.ws.close();
      await s1.ws.waitForClose(4000);
      const s1b = await joinWorld(target, a1, { name: "F1" });
      try {
        ctx.assertOracle("ORA-WORLD-AUTH", {
          reconnected: true,
          restoredState: s1b.welcome.state.fridge?.value,
          expectedState: c1.value,
        });
      } finally {
        s1b.ws.close();
      }
    } finally {
      s1.ws.close();
      s2.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-B04-02",
    feature: "A4-B04",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Playwright Fridge UI toggles Open/Close fridge with empty interior",
  },
  async (ctx) => {
    const target = await getTarget();
    const { actor: uiActor } = await walkFreshActorTo(target, "fridge-ui", [
      ...WAYPOINTS_ARCADE_TO_POOL,
      { x: 446, y: 1710 },
    ]);
    await withActorContext(target, uiActor, async (page) => {
      await waitOnline(page);
      await waitHint(page, "X · Fridge", 6000);
      await page.keyboard.press("KeyX");
      await page.locator("#panel[open]").waitFor({ state: "visible" });
      ctx.assert.equal(await page.locator("#title").textContent(), "Fridge");
      const toggle = page.locator("[data-toggle]");
      const beforeText = await toggle.textContent();
      await toggle.click();
      await sleep(120);
      const afterText = await toggle.textContent();
      ctx.assert.notEqual(afterText, beforeText);
      const expanded = await page.locator(".br-cold").getAttribute("aria-expanded");
      ctx.assert.equal(expanded, afterText === "Close fridge" ? "true" : "false");
      const items = await page.locator(".br-cold > *:not(.br-door)").allTextContents();
      ctx.assertOracle("ORA-BACKROOM-PROPS", { fridgeItems: items });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-B04-03",
    feature: "A4-B04",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Sink triggers 'The tap drips.' and unused Backroom SW corner shows no prompt",
  },
  async (ctx) => {
    const target = await getTarget();
    const { actor: uiActor } = await walkFreshActorTo(target, "sink-ui", [
      ...WAYPOINTS_ARCADE_TO_POOL,
      { x: 440, y: 1710 },
      { x: 552, y: 1720 },
    ]);
    await withActorContext(target, uiActor, async (page) => {
      await waitOnline(page);
      ctx.assert.equal(await waitHint(page, "X · Sink", 6000), "X · Sink");
      await page.keyboard.press("KeyX");
      const sinkText = await waitHint(page, "The tap drips.", 3000);
      ctx.assert.equal(sinkText, "The tap drips.");
      await moveBrowserToward(page, 100, 1700, 8000);
      const swHint = await waitHint(page, "", 4000);
      ctx.assert.equal(swHint, "");
      ctx.assertOracle("ORA-FLOORPLAN-TOPO", { arrivalText: sinkText });
    });
  },
);

// =========================================================================
// A4-B05: Backroom CRT desk props, unplugged/no power, keyboard enlarge/keys
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-B05-01",
    feature: "A4-B05",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "CRT desk SVG props report unplugged cord, dark glass monitor, and cream tower",
  },
  async (ctx) => {
    const target = await getTarget();
    const { actor: uiActor } = await walkFreshActorTo(target, "crt-ui", [
      ...WAYPOINTS_ARCADE_TO_POOL,
      { x: 440, y: 1000 },
      { x: 645, y: 1000 },
      { x: 645, y: 880 },
    ]);
    await withActorContext(target, uiActor, async (page) => {
      await waitOnline(page);
      ctx.assert.equal(await waitHint(page, "X · Computer", 6000), "X · Computer");
      await page.keyboard.press("KeyX");
      await page.locator("#panel[open]").waitFor({ state: "visible" });
      ctx.assert.equal(await page.locator("#title").textContent(), "Computer");
      const propIds = ["outlet", "cord", "trash", "monitor", "tower", "desk", "pad", "chair"];
      const notes = {};
      for (const id of propIds) {
        const el = page.locator(`[data-prop="${id}"]`);
        await el.focus();
        await page.keyboard.press("Enter");
        notes[id] = ((await page.locator(".br-prop-note").textContent()) ?? "").trim();
        ctx.assert.equal(notes[id].length > 0, true, `Empty note for prop ${id}`);
      }
      ctx.assert.match(notes.cord, /Unplugged/i);
      ctx.assert.match(notes.monitor, /No power/i);
      ctx.assert.match(notes.tower, /unplugged/i);
      ctx.assertOracle("ORA-BACKROOM-PROPS", {
        crtPluggedIn: !/unplugged/i.test(notes.cord),
        crtPoweredOn: !/no power/i.test(notes.monitor),
      });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-B05-02",
    feature: "A4-B05",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "CRT desk exposes Ball mouse, Enlarge/Restore keyboard toggle, and clickable keys",
  },
  async (ctx) => {
    const target = await getTarget();
    const uiActor = await getActor(target, "crt-ui");
    await withActorContext(target, uiActor, async (page) => {
      await waitOnline(page);
      ctx.assert.equal(await waitHint(page, "X · Computer", 6000), "X · Computer");
      await page.keyboard.press("KeyX");
      await page.locator("#panel[open]").waitFor({ state: "visible" });
      const mouse = page.locator('button[aria-label="Ball mouse"]');
      ctx.assert.equal(await mouse.isVisible(), true);
      await mouse.click();

      const zoomBtn = page.locator(".br-tools button");
      ctx.assert.equal(await zoomBtn.textContent(), "Enlarge keyboard");
      await zoomBtn.click();
      ctx.assert.equal(await zoomBtn.textContent(), "Restore keyboard");
      ctx.assert.equal(await zoomBtn.getAttribute("aria-pressed"), "true");
      ctx.assert.equal(await page.locator(".br-keys.br-large").isVisible(), true);

      const keyCount = await page.locator(".br-keys button").count();
      ctx.assert.equal(keyCount >= 60, true, `Expected >= 60 keyboard keys, got ${keyCount}`);
      let keysPressed = 0;
      for (const idx of [0, 15, 30]) {
        const keyBtn = page.locator(".br-keys button").nth(idx);
        await keyBtn.click();
        const animated = await keyBtn.evaluate((el) => (el.getAnimations ? el.getAnimations().length > 0 : false));
        if (animated) keysPressed += 1;
      }
      await zoomBtn.click();
      ctx.assert.equal(await zoomBtn.textContent(), "Enlarge keyboard");
      ctx.assertOracle("ORA-BACKROOM-PROPS", {
        keysDepressed: keysPressed,
      });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-B05-03",
    feature: "A4-B05",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-PORT-CAP"],
    title: "CRT desk carries no shared server fixture state",
  },
  async (ctx) => {
    const target = await getTarget();
    const a1 = await getActor(target, "pool-ws-1");
    const s = await joinWorld(target, a1, { name: "CRT" });
    try {
      ctx.assert.equal(s.welcome.state.crt, undefined);
      s.ws.sendJson({ type: "edit", key: "crt", rev: 0, value: { power: true } });
      const reply = await s.ws.nextJson((m) => m.type === "edit" && m.key === "crt");
      ctx.assert.equal(reply.error, "Invalid fixture");
      ctx.assertOracle("ORA-PORT-CAP", {
        errorCode: reply.error,
      });
    } finally {
      s.ws.close();
    }
  },
);// Observe the real camera transform at the overscanned scene clear without
// replacing any drawing. The later exact-viewport lighting fills do not match.
function observeSceneTransform() {
  const nativeFill = CanvasRenderingContext2D.prototype.fillRect;
  CanvasRenderingContext2D.prototype.fillRect = function (x, y, w, h) {
    if (this.canvas.id === "world") {
      const { a, b, c, d, e, f } = this.getTransform();
      if (a > 0 && d > 0 && b === 0 && c === 0 &&
          x * a + e < -1 && y * d + f < -1 &&
          (x + w) * a + e > this.canvas.width + 1 &&
          (y + h) * d + f > this.canvas.height + 1) {
        window.__superTestSceneTransform = { a, d, e, f };
      }
    }
    return Reflect.apply(nativeFill, this, [x, y, w, h]);
  };
}

async function readBackroomFloorPixels(page, room) {
  // The same world-space floor positions in both views, away from the door.
  const points = [[24, 1412], [38, 1476], [52, 1536]];
  const result = await page.waitForFunction(({ room, points }) => {
    if (document.getElementById("room")?.textContent.trim() !== room) return false;
    const canvas = document.getElementById("world");
    const camera = window.__superTestSceneTransform;
    if (!canvas || !camera) return false;
    const pixels = points.map(([x, y]) => [
      Math.round(x * camera.a + camera.e), Math.round(y * camera.d + camera.f),
    ]);
    if (pixels.some(([x, y]) => x < 1 || y < 1 || x >= canvas.width - 1 || y >= canvas.height - 1)) return false;
    const ctx = canvas.getContext("2d");
    return pixels.map(([x, y]) => Array.from(ctx.getImageData(x, y, 1, 1).data).slice(0, 3));
  }, { room, points }, { timeout: 5000 });
  try {
    return await result.jsonValue();
  } finally {
    await result.dispose();
  }
}

defineSuperCase(
  {
    id: "T1-A4-B01-03",
    feature: "A4-B01",
    tier: 1,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Chromium Backroom exterior mask hides the same pixels that the cutaway reveals",
  },
  async (ctx) => {
    const target = await getTarget();
    const mask = [19, 14, 34];
    const approach = WAYPOINTS_ARCADE_TO_POOL.slice(0, -1);
    const { actor: outside } = await walkFreshActorTo(target, "backroom-mask-outside", [
      ...approach, { x: -155, y: 1310 },
    ]);
    const { actor: inside } = await walkFreshActorTo(target, "backroom-mask-inside", [
      ...approach, { x: 112, y: 1310 },
    ]);
    const opts = {
      reducedMotion: "reduce",
      viewport: { width: 960, height: 720 },
      initScript: observeSceneTransform,
      // The isolated fixture's asset allowlist predates the notices imports.
      // Supply only the two checked-in modules, and never intercept live assets.
      configureContext: async (context) => {
        if (target.kind !== "miniflare") return;
        for (const filename of ["notices-panel.mjs", "system-registry.mjs"]) {
          const body = await readFile(new URL("../../../platforms/" + filename, import.meta.url));
          await context.route(target.origin + "/try/platforms/" + filename, (route) =>
            route.fulfill({ contentType: "text/javascript; charset=utf-8", body }));
        }
      },
    };
    await withActorContext(target, outside, async (page, _context, pageErrors) => {
      await waitOnline(page);
      const pixels = await readBackroomFloorPixels(page, "Arcade");
      ctx.assert.deepEqual(pixels, [mask, mask, mask], "the exterior must look like the unpainted void");
      ctx.assert.deepEqual(pageErrors, []);
    }, opts);
    await withActorContext(target, inside, async (page, _context, pageErrors) => {
      await waitOnline(page);
      const pixels = await readBackroomFloorPixels(page, "Backroom");
      for (const rgb of pixels) {
        const distance = rgb.reduce((sum, value, i) => sum + Math.abs(value - mask[i]), 0);
        ctx.assert.ok(distance > 25, "the cutaway floor must differ from the exterior mask: " + rgb);
      }
      ctx.assert.deepEqual(pageErrors, []);
    }, opts);
  },
);


