import { readFileSync } from "node:fs";
import { resolve } from "node:path";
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
    const page = await context.newPage();
    page.setDefaultTimeout(opts.timeoutMs ?? 12000);
    await page.goto(target.origin + (opts.path ?? "/try/super/"), {
      waitUntil: opts.waitUntil ?? "domcontentloaded",
    });
    if (opts.waitOnline !== false) {
      await page.waitForFunction(
        () => (document.getElementById("status")?.textContent || "").includes("Online"),
        undefined,
        { timeout: 10000 },
      );
    }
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
    name: extra.name ?? "SyncUser",
    color: extra.color ?? "#ffba68",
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
    name: extraFields.name ?? "SyncUser",
    color: extraFields.color ?? "#ffba68",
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

async function openJournal(page) {
  await page.locator("#menu").click();
  await page.locator('#panel button:has-text("Route journal")').click();
  await page.locator('#panel input[aria-label="Retention days"]').waitFor({ state: "visible", timeout: 8000 });
}

function parseSwFiles(swSource) {
  const match = /const\s+files\s*=\s*\[([^\]]+)\]/.exec(swSource);
  if (!match) throw new Error("Could not find files array in sw.mjs");
  return [...match[1].matchAll(/['"]([^'"]+)['"]/g)].map((m) => m[1]);
}

function parseCsp(header) {
  const map = new Map();
  for (const part of String(header || "").split(";")) {
    const tokens = part.trim().split(/\s+/).filter(Boolean);
    if (tokens.length > 0) map.set(tokens[0].toLowerCase(), tokens.slice(1));
  }
  return map;
}

async function moveBrowserToward(page, targetX, targetY, timeoutMs = 8000) {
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
// A4-O01: Route journal retention, clear flows & Personal records
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-O01-01",
    feature: "A4-O01",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Route journal saves Retention days and Maximum local pages across reopen",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "m5-journal");
    await withActorContext(target, actor, async (page) => {
      await openJournal(page);
      const retDays = page.locator('#panel input[aria-label="Retention days"]');
      const retPages = page.locator('#panel input[aria-label="Maximum local pages"]');
      await retDays.fill("14");
      await retPages.fill("64");
      await page.locator('#panel button:has-text("Save retention")').click();
      await page.waitForFunction(
        () => (document.querySelector("#panel p")?.textContent || "").includes("Retention saved (64 pages, 14d)"),
        undefined,
        { timeout: 6000 },
      );
      await page.locator("#exit").click();
      await page.locator("#panel").waitFor({ state: "hidden" });
      await openJournal(page);
      const restoredDays = await page.locator('#panel input[aria-label="Retention days"]').inputValue();
      const restoredPages = await page.locator('#panel input[aria-label="Maximum local pages"]').inputValue();
      ctx.assert.equal(restoredDays, "14");
      ctx.assert.equal(restoredPages, "64");
      ctx.assertOracle("ORA-WORLD-AUTH", {
        reconnected: true,
        restoredState: { days: restoredDays, pages: restoredPages },
        expectedState: { days: "14", pages: "64" },
      });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-O01-02",
    feature: "A4-O01",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Route journal clamps out-of-range retention values to [0..365] and [1..2048]",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "m5-journal");
    await withActorContext(target, actor, async (page) => {
      await openJournal(page);
      const retDays = page.locator('#panel input[aria-label="Retention days"]');
      const retPages = page.locator('#panel input[aria-label="Maximum local pages"]');
      await retDays.fill("-5");
      await retPages.fill("9999");
      await page.locator('#panel button:has-text("Save retention")').click();
      await page.waitForFunction(
        () => (document.querySelector("#panel p")?.textContent || "").includes("Retention saved (2048 pages, 0d)"),
        undefined,
        { timeout: 6000 },
      );
      await page.locator("#exit").click();
      await page.locator("#panel").waitFor({ state: "hidden" });
      await openJournal(page);
      const clampedDays = await page.locator('#panel input[aria-label="Retention days"]').inputValue();
      const clampedPages = await page.locator('#panel input[aria-label="Maximum local pages"]').inputValue();
      ctx.assert.equal(clampedDays, "0");
      ctx.assert.equal(clampedPages, "2048");
      ctx.assertOracle("ORA-WORLD-AUTH", {
        reconnected: true,
        restoredState: { days: clampedDays, pages: clampedPages },
        expectedState: { days: "0", pages: "2048" },
      });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-O01-03",
    feature: "A4-O01",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Clear local journal requires two-step confirm and reports archive untouched",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "m5-journal");
    await withActorContext(target, actor, async (page) => {
      await openJournal(page);
      const btn = page.locator('#panel button:has-text("Clear local journal")');
      await btn.click();
      const confirmBtn = page.locator('#panel button:has-text("Confirm local clear")');
      await confirmBtn.waitFor({ state: "visible", timeout: 4000 });
      const confirmBox = await confirmBtn.boundingBox();
      ctx.assert.equal((await confirmBtn.textContent())?.trim(), "Confirm local clear");
      await confirmBtn.click();
      await page.waitForFunction(
        () => (document.querySelector("#panel p")?.textContent || "").includes("Private archive, contacts and blocks unchanged"),
        undefined,
        { timeout: 6000 },
      );
      const resetBox = await btn.boundingBox();
      ctx.assert.equal((await btn.textContent())?.trim(), "Clear local journal");
      ctx.assertOracle("ORA-A11Y-MOBILE", {
        controlsVisible: Boolean(
          confirmBox && confirmBox.width > 0 && confirmBox.height > 0 &&
          resetBox && resetBox.width > 0 && resetBox.height > 0,
        ),
      });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-O01-04",
    feature: "A4-O01",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Clear local cache & journal warns backup pause before clearing",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "m5-journal");
    await withActorContext(target, actor, async (page) => {
      await openJournal(page);
      const btn = page.locator('#panel button:has-text("Clear local cache & journal")');
      await btn.click();
      const confirmBtn = page.locator('#panel button:has-text("Confirm cache & journal clear (pauses backup)")');
      await confirmBtn.waitFor({ state: "visible", timeout: 4000 });
      const confirmLabel = (await confirmBtn.textContent())?.trim() ?? "";
      const confirmBox = await confirmBtn.boundingBox();
      ctx.assert.equal(confirmLabel, "Confirm cache & journal clear (pauses backup)");
      await confirmBtn.click();
      await page.waitForFunction(
        () => (document.querySelector("#panel p")?.textContent || "").includes("automatic cloud backup paused"),
        undefined,
        { timeout: 6000 },
      );
      const resetBox = await btn.boundingBox();
      ctx.assert.equal((await btn.textContent())?.trim(), "Clear local cache & journal");
      ctx.assertOracle("ORA-A11Y-MOBILE", {
        controlsVisible: Boolean(
          confirmBox && confirmBox.width > 0 && confirmBox.height > 0 &&
          resetBox && resetBox.width > 0 && resetBox.height > 0,
        ),
        ariaLabeled: confirmLabel.includes("pauses backup"),
      });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-O01-05",
    feature: "A4-O01",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Personal records defaults to saving and hides Clear records when empty",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "m5-journal");
    await withActorContext(target, actor, async (page) => {
      await page.locator("#menu").click();
      await page.locator('#panel button:has-text("Personal records")').click();
      await page.locator("#panel[open]").waitFor({ state: "visible" });
      ctx.assert.equal(await page.locator("#title").textContent(), "Personal records");
      const controls = page.locator("#panel .br-records");
      const pause = controls.getByRole("button", { name: "Pause recording", exact: true });
      await pause.waitFor({ state: "visible" });
      const clearBtn = controls.locator('button:has-text("Clear records")');
      ctx.assert.equal(await clearBtn.isHidden(), true);

      // This live region belongs to the personal records controls,
      // not the independent signed-standing text in the same panel.
      const recordingStatus = page.locator('#panel .br-records + p[role="status"]');
      await pause.click();
      const resume = controls.getByRole("button", { name: "Resume recording", exact: true });
      await resume.waitFor({ state: "visible" });
      ctx.assert.equal((await recordingStatus.textContent())?.trim(), "Saving paused. Existing records are unchanged.");
      await resume.click();
      await pause.waitFor({ state: "visible" });
      ctx.assert.equal((await recordingStatus.textContent())?.trim(), "Completed rounds save automatically.");
      const toggleBox = await pause.boundingBox();
      ctx.assertOracle("ORA-A11Y-MOBILE", {
        controlsVisible: Boolean(toggleBox && toggleBox.width > 0 && toggleBox.height > 0),
        ariaLabeled: (await pause.textContent())?.trim() === "Pause recording",
      });
    });
  },
);

// =========================================================================
// A4-O02: Offline status indicator, frozen peer & Hide/Show frozen players
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-O02-01",
    feature: "A4-O02",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "Playwright setOffline(true) switches #status to '○ Offline *'",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "m5-offline-ui");
    await withActorContext(target, actor, async (page, context) => {
      await context.setOffline(true);
      await page.waitForFunction(
        () => document.getElementById("status")?.textContent?.trim() === "○ Offline *",
        undefined,
        { timeout: 8000 },
      );
      const text = (await page.locator("#status").textContent())?.trim() ?? "";
      ctx.assert.equal(text, "○ Offline *");
      ctx.assertOracle("ORA-OFFLINE-SYNC", { offlinePlayBadge: text });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-O02-02",
    feature: "A4-O02",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "Remote peer freezes while offline and menu toggles Hide/Show frozen players",
  },
  async (ctx) => {
    const target = await getTarget();
    const uiActor = await getActor(target, "m5-offline-ui-freeze");
    const peerActor = await getActor(target, "m5-peer-freeze");
    const peer = await joinWorld(target, peerActor, { name: "FrozenBuddy", color: "#ff3366" });
    const captureWorldPatch = async (page, xLeftFrac = 0.52, yTopFrac = 0.30, wFrac = 0.25, hFrac = 0.28) =>
      page.evaluate(
        ({ xf, yf, wf, hf }) => {
          const canvas = document.getElementById("world");
          const x0 = Math.max(0, Math.floor(canvas.width * xf));
          const y0 = Math.max(0, Math.floor(canvas.height * yf));
          const w = Math.max(1, Math.min(canvas.width - x0, Math.floor(canvas.width * wf)));
          const h = Math.max(1, Math.min(canvas.height - y0, Math.floor(canvas.height * hf)));
          const off = document.createElement("canvas");
          off.width = w;
          off.height = h;
          const octx = off.getContext("2d");
          octx.drawImage(canvas, x0, y0, w, h, 0, 0, w, h);
          return { w, h, data: [...octx.getImageData(0, 0, w, h).data] };
        },
        { xf: xLeftFrac, yf: yTopFrac, wf: wFrac, hf: hFrac },
      );
    const analyzeRegion = (sample, base, minY = 0, maxY = sample.h) => {
      let diffPixels = 0;
      let chromaSum = 0;
      let loY = sample.h;
      let hiY = -1;
      for (let y = minY; y < maxY; y++) {
        for (let x = 0; x < sample.w; x++) {
          const i = (y * sample.w + x) * 4;
          const dr = Math.abs(sample.data[i] - base.data[i]);
          const dg = Math.abs(sample.data[i + 1] - base.data[i + 1]);
          const db = Math.abs(sample.data[i + 2] - base.data[i + 2]);
          if (dr + dg + db > 24) {
            diffPixels += 1;
            if (y < loY) loY = y;
            if (y > hiY) hiY = y;
            chromaSum += Math.max(
              Math.abs(sample.data[i] - sample.data[i + 1]),
              Math.abs(sample.data[i + 1] - sample.data[i + 2]),
              Math.abs(sample.data[i] - sample.data[i + 2]),
            );
          }
        }
      }
      return {
        diffPixels,
        loY,
        hiY,
        meanChroma: diffPixels > 0 ? chromaSum / diffPixels : 0,
      };
    };
    try {
      await withActorContext(
        target,
        uiActor,
        async (page, context) => {
          await page.waitForFunction(
            () => (document.getElementById("status")?.textContent || "").includes("2"),
            undefined,
            { timeout: 8000 },
          );
          await sleep(200);
          const myPos = await page.evaluate(() => {
            const el = document.getElementById("world");
            return { x: Number(el?.dataset.x), y: Number(el?.dataset.y) };
          });
          // Capture empty-floor baseline east of spawn BEFORE peer walks into the strip
          const baselinePatch = await captureWorldPatch(page);

          // Move peer 110px east into view & confirm peer renders in color online
          await walkSession(peer, [{ x: myPos.x + 110, y: myPos.y }], { name: "FrozenBuddy", color: "#ff3366" });
          await sleep(300);
          const onlinePatch = await captureWorldPatch(page);

          // Locate the peer sprite vertical span opaquely and sample the body (lower 65%, below name tag)
          const fullOnline = analyzeRegion(onlinePatch, baselinePatch);
          ctx.assert.equal(fullOnline.diffPixels > 200, true, `Peer sprite not visible in east strip (diff=${fullOnline.diffPixels})`);
          const bodyTop = fullOnline.loY + Math.floor((fullOnline.hiY - fullOnline.loY) * 0.35);
          const bodyBottom = fullOnline.hiY + 1;

          // Disconnect browser -> status switches to '○ Offline *' and peer renders frozen grayscale
          await context.setOffline(true);
          await page.waitForFunction(
            () => document.getElementById("status")?.textContent?.trim() === "○ Offline *",
            undefined,
            { timeout: 8000 },
          );
          await sleep(250);
          const offlinePatchBeforeMove = await captureWorldPatch(page);

          // Send a real WS move from peer while UI is offline -> frozen peer must NOT move on UI canvas
          await walkSession(peer, [{ x: peer.pos.x + 90, y: peer.pos.y }], { name: "FrozenBuddy", color: "#ff3366" });
          await sleep(400);
          const offlinePatchAfterMove = await captureWorldPatch(page);

          // Toggle Hide frozen players and verify peer pixels disappear from canvas vs baselinePatch
          await page.locator("#menu").click();
          const hideBtn = page.locator('#panel button:has-text("Hide frozen players")');
          ctx.assert.equal(await hideBtn.isVisible(), true);
          const peerInMenu = await page.locator('#panel .people:has-text("FrozenBuddy")').count();
          ctx.assert.equal(peerInMenu, 1);
          await hideBtn.click();
          const showBtn = page.locator('#panel button:has-text("Show frozen players")');
          const showVisible = await showBtn.isVisible();
          ctx.assert.equal(showVisible, true);
          await page.locator("#exit").click();
          await page.locator("#panel").waitFor({ state: "hidden" });
          await sleep(250);
          const hiddenPatch = await captureWorldPatch(page);

          const onlineStats = analyzeRegion(onlinePatch, baselinePatch, bodyTop, bodyBottom);
          const offlineStats = analyzeRegion(offlinePatchBeforeMove, baselinePatch, bodyTop, bodyBottom);
          const moveDelta = analyzeRegion(offlinePatchAfterMove, offlinePatchBeforeMove, bodyTop, bodyBottom);
          const hiddenVsBase = analyzeRegion(hiddenPatch, baselinePatch, bodyTop, bodyBottom);
          const peersFrozen = offlineStats.diffPixels > 100 && moveDelta.diffPixels < offlineStats.diffPixels * 0.05;
          const peersGreyscale = onlineStats.diffPixels > 100 && offlineStats.diffPixels > 100 && offlineStats.meanChroma < onlineStats.meanChroma * 0.65;
          const visibleOfflinePeers = hiddenVsBase.diffPixels > offlineStats.diffPixels * 0.1 ? 1 : 0;

          ctx.assert.equal(peersFrozen, true, `Expected frozen peer (offlineDiff=${offlineStats.diffPixels}, moveDelta=${moveDelta.diffPixels})`);
          ctx.assert.equal(peersGreyscale, true, `Expected grayscale drop (onlineChroma=${onlineStats.meanChroma.toFixed(1)}, offlineChroma=${offlineStats.meanChroma.toFixed(1)})`);
          ctx.assert.equal(visibleOfflinePeers, 0, `Expected hidden peer removed (hiddenDiff=${hiddenVsBase.diffPixels}, offlineDiff=${offlineStats.diffPixels})`);
          ctx.assertOracle("ORA-OFFLINE-SYNC", {
            disconnectedPeers: true,
            peersFrozen,
            peersGreyscale,
            hideOfflineActive: showVisible && offlineStats.diffPixels > 100,
            visibleOfflinePeers,
          });
        },
        { reducedMotion: "reduce" },
      );
    } finally {
      peer.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-O02-03",
    feature: "A4-O02",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Hide frozen players toggle persists across browser reload",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "m5-offline-hide-persist");
    await withActorContext(target, actor, async (page) => {
      await page.locator("#menu").click();
      await page.locator('#panel button:has-text("Hide frozen players")').click();
      await page.locator('#panel button:has-text("Show frozen players")').waitFor({ state: "visible" });
      await page.reload({ waitUntil: "domcontentloaded" });
      await page.waitForFunction(
        () => (document.getElementById("status")?.textContent || "").includes("Online"),
        undefined,
        { timeout: 10000 },
      );
      await page.locator("#menu").click();
      const restored = await page.locator('#panel button:has-text("Show frozen players")').isVisible();
      ctx.assert.equal(restored, true);
      ctx.assertOracle("ORA-WORLD-AUTH", {
        reconnected: true,
        restoredState: { hideFrozen: restored },
        expectedState: { hideFrozen: true },
      });
    });
  },
);

// =========================================================================
// A4-O03: Offline tube MAINTENANCE, offline chat refused, syncState: 1 '*'
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-O03-01",
    feature: "A4-O03",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "Offline tube map Go attempt shows MAINTENANCE and does not teleport",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await ensureWalkedActor(target, "m5-wh-offline", WAYPOINTS_WAREHOUSE_ORIGIN);
    await withActorContext(target, actor, async (page, context) => {
      await moveBrowserToward(page, 114, 105, 8000);
      await page.keyboard.press("KeyX");
      await page.locator(".freight").waitFor({ state: "visible" });
      await context.setOffline(true);
      await page.waitForFunction(
        () => document.getElementById("status")?.textContent?.trim() === "○ Offline *",
        undefined,
        { timeout: 8000 },
      );
      await page.locator('.freight input[aria-label="X"]').fill("1");
      await page.locator('.freight input[aria-label="Y"]').fill("0");
      await page.locator('.freight form button:has-text("Go")').click();
      const banner = (await page.locator('.freight [role="status"]').textContent())?.trim() ?? "";
      ctx.assert.equal(banner, "MAINTENANCE");
      const xAfter = Number(await page.locator("#world").getAttribute("data-x"));
      ctx.assert.equal(xAfter < 400, true);
      ctx.assertOracle("ORA-OFFLINE-SYNC", {
        offlineTubeAttempt: true,
        tubeBanner: banner,
        teleported: xAfter >= 400,
      });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-O03-02",
    feature: "A4-O03",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "Offline chat submission is refused with 'Offline · message not sent'",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "m5-offline-ui");
    await withActorContext(target, actor, async (page, context) => {
      await context.setOffline(true);
      await page.waitForFunction(
        () => document.getElementById("status")?.textContent?.trim() === "○ Offline *",
        undefined,
        { timeout: 8000 },
      );
      await page.locator("#talk").click();
      await page.locator("#compose input").fill("hello offline");
      await page.locator('#compose button:has-text("Send")').click();
      const alertText = (await page.locator('#compose [role="alert"]').textContent())?.trim() ?? "";
      ctx.assert.equal(alertText, "Offline · message not sent");
      const statusText = (await page.locator("#status").textContent())?.trim() ?? "";
      ctx.assertOracle("ORA-OFFLINE-SYNC", { offlinePlayBadge: statusText });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-O03-03",
    feature: "A4-O03",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "WS catchUp: true pose stamps syncState 'offline-authored*' for syncState=1 peers",
  },
  async (ctx) => {
    const target = await getTarget();
    const aSender = await getActor(target, "m5-catchup-sender");
    const aWatch = await getActor(target, "m5-catchup-watcher");
    const sSend = await joinWorld(target, aSender, { name: "CatchSender", hi: { syncState: 1 } });
    const sWatch = await joinWorld(target, aWatch, { name: "CatchWatch", hi: { syncState: 1, batch: 1 } });
    try {
      const targetX = sSend.pos.x + 20;
      const targetY = sSend.pos.y;
      sSend.ws.sendJson({
        type: "pose",
        name: "CatchSender",
        catchUp: true,
        points: [{ x: targetX, y: targetY, n: sSend.pos.n + 1, ms: 300 }],
      });
      await sSend.ws.nextJson("ack", 6000);
      const frame = await sWatch.ws.nextJson(
        (m) =>
          (m.type === "poses" && m.players?.some((q) => q.id === sSend.welcome.player.id)) ||
          (m.type === "pose" && m.player?.id === sSend.welcome.player.id),
        6000,
      );
      const stamped =
        frame.type === "poses"
          ? frame.players.find((q) => q.id === sSend.welcome.player.id)
          : frame.player;
      ctx.assert.equal(stamped.syncState, "offline-authored*");
      ctx.assertOracle("ORA-OFFLINE-SYNC", { offlinePlayBadge: stamped.syncState });
    } finally {
      sSend.ws.close();
      sWatch.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-O03-04",
    feature: "A4-O03",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-WORLD-AUTH"],
    title: "WS normal live pose cannot spoof syncState 'offline-authored*' without catchUp",
  },
  async (ctx) => {
    const target = await getTarget();
    const aSender = await getActor(target, "m5-catchup-sender");
    const aWatch = await getActor(target, "m5-catchup-watcher");
    const aWatch2 = await getActor(target, "m5-catchup-watcher2");
    const sSend = await joinWorld(target, aSender, { name: "SpoofTry", hi: { syncState: 1 } });
    const sWatch = await joinWorld(target, aWatch, { name: "CatchWatch", hi: { syncState: 1, batch: 1 } });
    const sWatch2 = await joinWorld(target, aWatch2, { name: "CatchWatch2", hi: { syncState: 1, batch: 1 } });
    try {
      sSend.ws.sendJson({
        type: "pose",
        name: "SpoofTry",
        syncState: "offline-authored*",
        points: [{ x: sSend.pos.x + 15, y: sSend.pos.y, n: sSend.pos.n + 1, ms: 300 }],
      });
      await sSend.ws.nextJson("ack", 6000);
      const readStamped = async (w) => {
        const frame = await w.ws.nextJson(
          (m) =>
            (m.type === "poses" && m.players?.some((q) => q.id === sSend.welcome.player.id)) ||
            (m.type === "pose" && m.player?.id === sSend.welcome.player.id),
          6000,
        );
        return frame.type === "poses"
          ? frame.players.find((q) => q.id === sSend.welcome.player.id)
          : frame.player;
      };
      const stamped1 = await readStamped(sWatch);
      const stamped2 = await readStamped(sWatch2);
      ctx.assert.equal(stamped1.syncState, "live");
      ctx.assert.equal(stamped2.syncState, "live");
      ctx.assertOracle("ORA-WORLD-AUTH", {
        clientStates: [
          { syncState: stamped1.syncState },
          { syncState: stamped2.syncState },
        ],
      });
    } finally {
      sSend.ws.close();
      sWatch.ws.close();
      sWatch2.ws.close();
    }
  },
);

// =========================================================================
// A4-O04: WS catchUp trace validation/recover & Playwright #recover dialog
// =========================================================================

defineSuperCase(
  {
    id: "T1-A4-O04-01",
    feature: "A4-O04",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-WORLD-AUTH"],
    title: "WS pose catchUp: true with legal bounded trace returns ack",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "m5-trace-ok");
    const s = await joinWorld(target, actor, { name: "ValidTrace" });
    try {
      await sleep(300);
      const p1 = { x: s.pos.x + 30, y: s.pos.y, n: s.pos.n + 1, ms: 200 };
      const p2 = { x: s.pos.x + 60, y: s.pos.y, n: s.pos.n + 2, ms: 200 };
      s.ws.sendJson({ type: "pose", catchUp: true, points: [p1, p2] });
      const ack = await s.ws.nextJson("ack", 6000);
      ctx.assert.equal(ack.x, p2.x);
      ctx.assert.equal(ack.y, p2.y);
      ctx.assert.equal(ack.n, p2.n);
      ctx.assertOracle("ORA-WORLD-AUTH", {
        reconnected: true,
        restoredState: { x: ack.x, y: ack.y, n: ack.n },
        expectedState: { x: p2.x, y: p2.y, n: p2.n },
      });
    } finally {
      s.ws.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-A4-O04-02",
    feature: "A4-O04",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-WORLD-AUTH"],
    title: "WS pose catchUp: true with illegal speed-hack trace returns recover",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "m5-trace-bad");
    const s = await joinWorld(target, actor, { name: "BadTrace" });
    try {
      // Teleport 900px in 50ms -> violates SPEED=400 px/s
      s.ws.sendJson({
        type: "pose",
        catchUp: true,
        points: [{ x: s.pos.x + 900, y: s.pos.y, n: s.pos.n + 1, ms: 50 }],
      });
      const rec = await s.ws.nextJson("recover", 6000);
      ctx.assert.equal(rec.type, "recover");
      ctx.assert.equal(rec.x, s.pos.x);
      ctx.assert.equal(rec.y, s.pos.y);
      ctx.assert.equal(rec.n, s.pos.n);
      const s2 = await joinWorld(target, actor, { name: "BadTraceCheck" });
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
    id: "T1-A4-O04-03",
    feature: "A4-O04",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "Divergent offline walk triggers #recover button and Reconnect dialog",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "m5-recover-ui");
    await withActorContext(target, actor, async (page, context) => {
      // Go offline and walk left locally (creates pending unacked points)
      await context.setOffline(true);
      await page.waitForFunction(
        () => document.getElementById("status")?.textContent?.trim() === "○ Offline *",
        undefined,
        { timeout: 8000 },
      );
      await page.locator("#world").focus();
      await page.keyboard.down("KeyA");
      await sleep(450);
      await page.keyboard.up("KeyA");

      // Advance authoritative anchor via separate WS for same actor so anchors diverge
      const ws = await joinWorld(target, actor, { name: "ServerMoved" });
      try {
        await walkSession(ws, [{ x: ws.pos.x + 50, y: ws.pos.y }]);
      } finally {
        ws.ws.close();
        await ws.ws.waitForClose(4000);
      }

      // Reconnect browser -> welcome anchor mismatches pending -> #recover becomes visible
      await context.setOffline(false);
      await page.locator("#recover").waitFor({ state: "visible", timeout: 12000 });
      const recoverVisible = await page.locator("#recover").isVisible();
      const btnText = (await page.locator("#recover").textContent())?.trim() ?? "";
      ctx.assert.equal(btnText, "Go back online");
      await page.locator("#recover").click();
      const dialogTitle = (await page.locator("#title").textContent())?.trim() ?? "";
      ctx.assert.equal(dialogTitle, "Reconnect");
      const returnVisible = await page.locator('#panel button:has-text("Return online")').isVisible();
      const stayVisible = await page.locator('#panel button:has-text("Stay offline")').isVisible();
      ctx.assert.equal(returnVisible, true);
      ctx.assert.equal(stayVisible, true);
      ctx.assertOracle("ORA-OFFLINE-SYNC", {
        illegalOfflinePath: true,
        reconcileStatus: recoverVisible && dialogTitle === "Reconnect" && returnVisible && stayVisible ? "conflict" : "ok",
        resetPromptText: btnText,
      });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A4-O04-04",
    feature: "A4-O04",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Reconnect dialog Stay offline keeps prompt and Return online restores live sync",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "m5-recover-ui2");
    await withActorContext(target, actor, async (page, context) => {
      await context.setOffline(true);
      await page.waitForFunction(
        () => document.getElementById("status")?.textContent?.trim() === "○ Offline *",
        undefined,
        { timeout: 8000 },
      );
      await page.locator("#world").focus();
      await page.keyboard.down("KeyA");
      await sleep(450);
      await page.keyboard.up("KeyA");

      let serverPos = null;
      const ws = await joinWorld(target, actor, { name: "ServerMoved2" });
      try {
        serverPos = await walkSession(ws, [{ x: ws.pos.x + 60, y: ws.pos.y }]);
      } finally {
        ws.ws.close();
        await ws.ws.waitForClose(4000);
      }

      await context.setOffline(false);
      await page.locator("#recover").waitFor({ state: "visible", timeout: 12000 });
      await page.locator("#recover").click();
      await page.locator('#panel button:has-text("Stay offline")').click();
      await page.locator("#panel").waitFor({ state: "hidden" });
      ctx.assert.equal(await page.locator("#recover").isVisible(), true);

      await page.locator("#recover").click();
      await page.locator('#panel button:has-text("Return online")').click();
      await page.locator("#recover").waitFor({ state: "hidden", timeout: 8000 });
      await page.waitForFunction(
        () => (document.getElementById("status")?.textContent || "").includes("Online"),
        undefined,
        { timeout: 8000 },
      );
      const clientPos = await page.evaluate(() => {
        const el = document.getElementById("world");
        return { x: Number(el?.dataset.x), y: Number(el?.dataset.y) };
      });
      ctx.assertOracle("ORA-WORLD-AUTH", {
        reconnected: true,
        restoredState: clientPos,
        expectedState: { x: serverPos.x, y: serverPos.y },
      });
    });
  },
);

// =========================================================================
// A1-08: sw.mjs cache generation, strict CSP, blocked server modules
// =========================================================================

defineSuperCase(
  {
    id: "T1-A1-08-01",
    feature: "A1-08",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-LIVE-DEPLOY"],
    title: "/try/super/sw.mjs serves JS with cacheName 'id-super-shell-N' (N >= 18, matching disk)",
  },
  async (ctx) => {
    const target = await getTarget();
    const res = await httpFetch(target, "/try/super/sw.mjs");
    ctx.assert.equal(res.status, 200);
    ctx.assert.match(res.headers.get("content-type") || "", /^(application|text)\/javascript/i);
    const body = await res.text();
    const servedMatch = /const\s+cacheName\s*=\s*['"](id-super-shell-(\d+))['"]/.exec(body);
    ctx.assert.ok(servedMatch, "Expected const cacheName = 'id-super-shell-N' in served /try/super/sw.mjs");
    ctx.assert.equal(Number(servedMatch[2]) >= 18, true, `Expected shell cache >= 18, got ${servedMatch[1]}`);
    const diskPath = resolve(new URL("../../../super/sw.mjs", import.meta.url).pathname);
    const diskBody = readFileSync(diskPath, "utf8");
    const diskMatch = /const\s+cacheName\s*=\s*['"](id-super-shell-(\d+))['"]/.exec(diskBody);
    ctx.assert.ok(diskMatch, "Expected const cacheName = 'id-super-shell-N' in on-disk super/sw.mjs");
    ctx.assert.equal(servedMatch[1], diskMatch[1], "Served sw.mjs cacheName must match on-disk super/sw.mjs");
    ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: res.status });
  },
);

defineSuperCase(
  {
    id: "T1-A1-08-02",
    feature: "A1-08",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-PORT-CAP"],
    title: "/try/super/ enforces strict Content-Security-Policy directives",
  },
  async (ctx) => {
    const target = await getTarget();
    const res = await httpFetch(target, "/try/super/");
    ctx.assert.equal(res.status, 200);
    const csp = parseCsp(res.headers.get("content-security-policy"));
    ctx.assert.deepEqual(csp.get("default-src"), ["'none'"]);
    ctx.assert.deepEqual(csp.get("script-src"), ["'self'", "'wasm-unsafe-eval'"]);
    ctx.assert.deepEqual(csp.get("worker-src"), ["'self'"]);
    ctx.assert.deepEqual(csp.get("base-uri"), ["'none'"]);
    ctx.assert.deepEqual(csp.get("form-action"), ["'none'"]);
    ctx.assert.deepEqual(csp.get("frame-ancestors"), ["'self'"]);
    const connectSrc = csp.get("connect-src") || [];
    ctx.assert.equal(connectSrc.includes("'self'"), true);
    ctx.assert.equal(connectSrc.some((t) => /\/api\/super\/world$/.test(t)), true);
    const hasWildcardOrUnsafe = (list) => list.some((t) => t === "*" || t === "'unsafe-inline'" || t === "'unsafe-eval'");
    const cspAllowsUnauthorized =
      (csp.get("default-src") || []).join(" ") !== "'none'" ||
      hasWildcardOrUnsafe(csp.get("script-src") || []) ||
      hasWildcardOrUnsafe(connectSrc) ||
      (csp.get("base-uri") || []).join(" ") !== "'none'" ||
      (csp.get("form-action") || []).join(" ") !== "'none'";
    ctx.assertOracle("ORA-PORT-CAP", { unauthorizedAllowed: cspAllowsUnauthorized });
  },
);

defineSuperCase(
  {
    id: "T1-A1-08-03",
    feature: "A1-08",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-PORT-CAP"],
    title: "Server authority modules world.mjs, shop-server.mjs, places-server.mjs return 404",
  },
  async (ctx) => {
    const target = await getTarget();
    const blockedStatuses = [];
    for (const path of [
      "/try/super/world.mjs",
      "/try/super/shop-server.mjs",
      "/try/super/places-server.mjs",
    ]) {
      const res = await httpFetch(target, path);
      blockedStatuses.push(res.status);
      ctx.assert.equal(res.status, 404, `Expected 404 for ${path}, got ${res.status}`);
    }
    ctx.assertOracle("ORA-PORT-CAP", { unauthorizedAllowed: blockedStatuses.some((s) => s !== 404) });
  },
);

defineSuperCase(
  {
    id: "T1-A1-08-04",
    feature: "A1-08",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-LIVE-DEPLOY"],
    title: "Super shell registers ./sw.mjs when service workers are enabled",
  },
  async (ctx) => {
    const target = await getTarget();
    const swRes = await httpFetch(target, "/try/super/sw.mjs");
    ctx.assert.equal(swRes.status, 200);
    ctx.assert.match(swRes.headers.get("content-type") || "", /^(application|text)\/javascript/i);
    const swText = await swRes.text();
    const swFiles = parseSwFiles(swText);
    ctx.assert.equal(swFiles.length > 0, true);
    ctx.assert.match(swText, /const\s+cacheName\s*=\s*['"]id-super-shell-\d+['"]/);

    await withActorContext(
      target,
      null,
      async (page) => {
        const result = await page.evaluate(async () => {
          if (!("serviceWorker" in navigator)) return { supported: false, scope: null, error: "no-sw" };
          try {
            const reg = await navigator.serviceWorker.register("./sw.mjs", { scope: "./" });
            return { supported: true, scope: reg.scope, error: null };
          } catch (err) {
            return { supported: true, scope: null, error: String(err?.message || err) };
          }
        });
        ctx.assert.equal(result.supported, true);
        ctx.assert.equal(result.error, null, `SW registration failed: ${result.error}`);
        ctx.assert.equal(result.scope, `${target.origin}/try/super/`);
        ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: swRes.status });
      },
      { serviceWorkers: "allow" },
    );
  },
);

// =========================================================================
// A1-10: no-store/nosniff/no-referrer & runtime CSP enforcement
// =========================================================================

defineSuperCase(
  {
    id: "T1-A1-10-01",
    feature: "A1-10",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-LIVE-DEPLOY"],
    title: "/try/super/ sets private no-store, nosniff, and no-referrer headers",
  },
  async (ctx) => {
    const target = await getTarget();
    const res = await httpFetch(target, "/try/super/");
    ctx.assert.equal(res.status, 200);
    ctx.assert.equal(res.headers.get("cache-control"), "private, no-store");
    ctx.assert.equal(res.headers.get("x-content-type-options"), "nosniff");
    ctx.assert.equal(res.headers.get("referrer-policy"), "no-referrer");
    ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: res.status });
  },
);

defineSuperCase(
  {
    id: "T1-A1-10-02",
    feature: "A1-10",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-PORT-CAP"],
    title: "Runtime CSP blocks inline <script> execution on /try/super/",
  },
  async (ctx) => {
    const target = await getTarget();
    await withActorContext(target, null, async (page) => {
      const outcome = await page.evaluate(
        () =>
          new Promise((resolve) => {
            let violated = false;
            const onViol = (ev) => {
              if (ev.violatedDirective.startsWith("script-src")) violated = true;
            };
            document.addEventListener("securitypolicyviolation", onViol, { once: true });
            const el = document.createElement("script");
            el.textContent = "window.__cspProbeRan = true;";
            document.head.appendChild(el);
            setTimeout(() => {
              document.removeEventListener("securitypolicyviolation", onViol);
              resolve({ ran: Boolean(window.__cspProbeRan), violated });
            }, 150);
          }),
      );
      ctx.assert.equal(outcome.ran, false);
      ctx.assert.equal(outcome.violated, true);
      ctx.assertOracle("ORA-PORT-CAP", { unauthorizedAllowed: outcome.ran });
    });
  },
);

defineSuperCase(
  {
    id: "T1-A1-10-03",
    feature: "A1-10",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-PORT-CAP"],
    title: "Runtime CSP connect-src blocks foreign-origin fetch on /try/super/",
  },
  async (ctx) => {
    const target = await getTarget();
    await withActorContext(target, null, async (page) => {
      const outcome = await page.evaluate(
        () =>
          new Promise((resolve) => {
            let violatedDirective = "";
            const onViol = (ev) => {
              if (ev.violatedDirective.startsWith("connect-src")) violatedDirective = ev.violatedDirective;
            };
            document.addEventListener("securitypolicyviolation", onViol);
            fetch("https://example.invalid/csp-check")
              .then(() => resolve({ blocked: false, violatedDirective }))
              .catch(() => {
                setTimeout(() => {
                  document.removeEventListener("securitypolicyviolation", onViol);
                  resolve({ blocked: true, violatedDirective });
                }, 80);
              });
          }),
      );
      ctx.assert.equal(outcome.blocked, true);
      ctx.assert.match(outcome.violatedDirective, /^connect-src/);
      ctx.assertOracle("ORA-PORT-CAP", { unauthorizedAllowed: !outcome.blocked });
    });
  },
);

// =========================================================================
// QB-04: Mobile 390x844, touch controls, #keys, aria-labels, reduced-motion, blur
// =========================================================================

defineSuperCase(
  {
    id: "T1-QB-04-01",
    feature: "QB-05",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Mobile 390x844 viewport has zero horizontal overflow",
  },
  async (ctx) => {
    const target = await getTarget();
    await withActorContext(
      target,
      null,
      async (page) => {
        const dims = await page.evaluate(() => ({
          scrollWidth: document.documentElement.scrollWidth,
          innerWidth: window.innerWidth,
        }));
        ctx.assertOracle("ORA-A11Y-MOBILE", dims);
      },
      { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true },
    );
  },
);

defineSuperCase(
  {
    id: "T1-QB-04-02",
    feature: "QB-05",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Mobile touch viewport shows #stick, #run, #jump, and #act with >=44px targets",
  },
  async (ctx) => {
    const target = await getTarget();
    await withActorContext(
      target,
      null,
      async (page) => {
        // Ensure touch pad is enabled via Settings if browser reports fine hover
        const visibleInitially = await page.locator("#stick").isVisible();
        if (!visibleInitially) {
          await page.locator("#settings").click();
          await page.locator('#panel select').nth(2).waitFor({ state: "visible" });
          await page.evaluate(() => {
            const selects = [...document.querySelectorAll("#panel select")];
            const padSel = selects.find((s) => [...s.options].some((o) => o.value === "on"));
            if (padSel) {
              padSel.value = "on";
              padSel.dispatchEvent(new Event("change", { bubbles: true }));
            }
          });
          await page.locator("#panel").getByRole("button", { name: "Done", exact: true }).click();
          await page.locator("#panel").waitFor({ state: "hidden" });
        }
        // Verify default 'edge' mode (#stick/#jump/#act >= 44px, #run hidden, rim sprint advertised).
        ctx.assert.equal(await page.locator("#controls").getAttribute("data-mode"), "edge");
        ctx.assert.equal(await page.locator("#run").isVisible(), false);
        ctx.assert.match(await page.locator("#stick").getAttribute("aria-label") || "", /outer rim to run/i);
        let allOk = true;
        for (const id of ["#stick", "#jump", "#act"]) {
          const box = await page.locator(id).boundingBox();
          if (!box || box.width < 44 || box.height < 44) allOk = false;
        }
        ctx.assert.equal(allOk, true);
        // Switch Run mode to 'hold' and confirm #run is also >= 44px.
        await page.locator("#settings").click();
        await page.locator("#pref-runMode").selectOption("hold");
        await page.locator("#panel").getByRole("button", { name: "Done", exact: true }).click();
        await page.locator("#panel").waitFor({ state: "hidden" });
        ctx.assert.equal(await page.locator("#controls").getAttribute("data-mode"), "hold");
        const ids = ["#stick", "#run", "#jump", "#act"];
        for (const id of ids) {
          const box = await page.locator(id).boundingBox();
          if (!box || box.width < 44 || box.height < 44) allOk = false;
        }
        ctx.assert.equal(allOk, true);
        ctx.assertOracle("ORA-A11Y-MOBILE", { controlsVisible: allOk });
      },
      { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true },
    );
  },
);

defineSuperCase(
  {
    id: "T1-QB-04-03",
    feature: "QB-05",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Desktop viewport exposes #keys legend and accessible aria-label landmarks",
  },
  async (ctx) => {
    const target = await getTarget();
    await withActorContext(target, null, async (page) => {
      ctx.assert.equal(await page.locator("#keys").isVisible(), true);
      const labels = await page.evaluate(() => {
        const selectors = [
          "#world",
          "#talk",
          "#settings",
          "#menu",
          "#controls",
          "#stick",
          "#commands",
          "#compose input",
        ];
        return selectors
          .map((sel) => document.querySelector(sel)?.getAttribute("aria-label") || "")
          .filter((v) => v.trim().length > 0);
      });
      ctx.assert.equal(labels.length, 8);
      ctx.assertOracle("ORA-A11Y-MOBILE", {
        ariaLabeled: labels.length === 8,
        landmarksCount: labels.length,
      });
    });
  },
);

defineSuperCase(
  {
    id: "T1-QB-04-04",
    feature: "QB-05",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "prefers-reduced-motion: reduce matches media query and disables button transforms",
  },
  async (ctx) => {
    const target = await getTarget();
    await withActorContext(
      target,
      null,
      async (page) => {
        const check = await page.evaluate(() => {
          const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
          const styleSheets = [...document.styleSheets];
          let hasRule = false;
          for (const sheet of styleSheets) {
            for (const rule of sheet.cssRules || []) {
              if (
                rule.conditionText &&
                rule.conditionText.includes("prefers-reduced-motion") &&
                rule.cssText.includes("transform: none")
              ) {
                hasRule = true;
              }
            }
          }
          return { reduced, hasRule };
        });
        ctx.assert.equal(check.reduced, true);
        ctx.assert.equal(check.hasRule, true);
        ctx.assertOracle("ORA-A11Y-MOBILE", { reducedMotionStatic: check.reduced && check.hasRule });
      },
      { reducedMotion: "reduce" },
    );
  },
);

defineSuperCase(
  {
    id: "T1-QB-04-05",
    feature: "QB-05",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-A11Y-MOBILE", "ORA-PHYSICS-COLL"],
    title: "Window blur releases held movement keys so avatar stops drifting",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "m5-blur-keys");
    await withActorContext(target, actor, async (page) => {
      await page.locator("#world").focus();
      const x0 = Number(await page.locator("#world").getAttribute("data-x"));
      await page.keyboard.down("KeyD");
      await sleep(300);
      await page.evaluate(() => window.dispatchEvent(new Event("blur")));
      await sleep(150);
      const xAfterBlur = Number(await page.locator("#world").getAttribute("data-x"));
      await sleep(450);
      const xLater = Number(await page.locator("#world").getAttribute("data-x"));
      await page.keyboard.up("KeyD");
      ctx.assert.equal(xAfterBlur > x0, true, `Expected movement before blur (${x0} -> ${xAfterBlur})`);
      ctx.assert.equal(xLater, xAfterBlur, `Expected zero drift after blur (${xAfterBlur} -> ${xLater})`);
      ctx.assertOracle("ORA-A11Y-MOBILE", { blurReleasedKeys: xLater === xAfterBlur });
      ctx.assertOracle("ORA-PHYSICS-COLL", { heldKeysAfterBlur: xLater === xAfterBlur ? [] : ["KeyD"] });
    });
  },
);

// =========================================================================
// QB-05: sw.mjs pre-cache URL integrity on Miniflare
// =========================================================================

defineSuperCase(
  {
    id: "T1-QB-05-01",
    feature: "A1-08",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-LIVE-DEPLOY"],
    title: "Every URL in /try/super/sw.mjs pre-cache manifest returns 200 with valid MIME and Vary",
  },
  async (ctx) => {
    const target = await getTarget();
    const swRes = await httpFetch(target, "/try/super/sw.mjs");
    ctx.assert.equal(swRes.status, 200);
    const swText = await swRes.text();
    const files = parseSwFiles(swText);
    ctx.assert.equal(files.length >= 30, true, `Expected >= 30 sw.mjs entries, got ${files.length}`);
    const base = new URL("/try/super/sw.mjs", target.origin);
    const errors = [];
    for (const rel of files) {
      const resolved = new URL(rel, base);
      const res = await httpFetch(target, resolved.pathname);
      const ct = (res.headers.get("content-type") || "").split(";")[0].trim().toLowerCase();
      const vary = res.headers.get("vary") || "";
      const badVary = vary.split(",").some((k) => /^(cookie|authorization|\*)$/i.test(k.trim()));
      const expectedOk = resolved.pathname.endsWith(".mjs")
        ? /^(application|text)\/(java|ecma)script$/.test(ct)
        : resolved.pathname.endsWith(".css")
          ? ct === "text/css"
          : ct === "text/html";
      if (res.status !== 200 || !expectedOk || badVary) {
        errors.push({ path: resolved.pathname, status: res.status, ct, vary });
      }
    }
    const pageRes = await httpFetch(target, "/try/super/");
    ctx.assert.equal(pageRes.status, 200);
    ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: pageRes.status, assetErrors: errors });
  },
);

defineSuperCase(
  {
    id: "T1-QB-05-02",
    feature: "A1-08",
    tier: 1,
    milestone: "m5",
    oracle: ["ORA-LIVE-DEPLOY"],
    title: "Super shell HTML satisfies sw.mjs install checks and excludes server modules",
  },
  async (ctx) => {
    const target = await getTarget();
    const [htmlRes, swRes] = await Promise.all([
      httpFetch(target, "/try/super/"),
      httpFetch(target, "/try/super/sw.mjs"),
    ]);
    ctx.assert.equal(htmlRes.status, 200);
    ctx.assert.equal(swRes.status, 200);
    const html = await htmlRes.text();
    const swText = await swRes.text();
    const files = parseSwFiles(swText);
    ctx.assert.equal(html.includes('id="world"'), true);
    ctx.assert.equal(html.includes('src="./main.mjs"'), true);
    ctx.assert.equal(html.includes('href="./hotel.css"'), true);
    const forbidden = ["world.mjs", "shop-server.mjs", "places-server.mjs"];
    const leaked = files.filter((f) => forbidden.some((bad) => f.includes(bad)));
    ctx.assert.deepEqual(leaked, []);
    ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: htmlRes.status, assetErrors: leaked });
  },
);
