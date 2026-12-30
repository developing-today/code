import { acquireTarget, httpFetch, openBrowserSession } from "../harness/clients.mjs";
import { defineSuperCase, onSuiteCleanup } from "../harness/oracles.mjs";

const INITIAL_CHESS_FEN = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

let sharedTarget = null;
let baseBrowserSession = null;
let journey = null;

async function ensureTarget() {
  if (!sharedTarget) {
    sharedTarget = await acquireTarget();
  }
  return sharedTarget;
}

async function ensureBrowser() {
  if (!baseBrowserSession) {
    const target = await ensureTarget();
    baseBrowserSession = await openBrowserSession(target, {
      viewport: { width: 1280, height: 800 },
      serviceWorkers: "block",
      reducedMotion: "no-preference",
    });
  }
  return baseBrowserSession.browser;
}

function isIgnoredConsoleNoise(text) {
  return text === "Service Worker registration blocked by Playwright";
}

async function ensureJourney() {
  if (journey) return journey;
  const target = await ensureTarget();
  const browser = await ensureBrowser();
  const context = await browser.newContext({
    ignoreHTTPSErrors: true,
    serviceWorkers: "block",
    viewport: { width: 1280, height: 800 },
    reducedMotion: "no-preference",
  });
  const page = await context.newPage();
  page.setDefaultTimeout(20000);
  const pageErrors = [];
  const consoleErrors = [];
  const failedAssets = [];
  const wsSent = [];
  const wsRecv = [];

  page.on("pageerror", (err) => pageErrors.push(err.message));
  page.on("console", (msg) => {
    if (msg.type() === "error") {
      const text = msg.text();
      if (!isIgnoredConsoleNoise(text)) consoleErrors.push(text);
    }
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
  page.on("websocket", (ws) => {
    if (!ws.url().endsWith("/api/super/world")) return;
    ws.on("framesent", ({ payload }) => {
      try {
        wsSent.push(JSON.parse(String(payload)));
      } catch {
        wsSent.push({ raw: String(payload) });
      }
    });
    ws.on("framereceived", ({ payload }) => {
      try {
        wsRecv.push(JSON.parse(String(payload)));
      } catch {
        wsRecv.push({ raw: String(payload) });
      }
    });
  });

  const navRes = await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
  const navStatus = navRes?.status() ?? null;
  await page.waitForFunction(
    () =>
      document.querySelector("#room")?.textContent?.includes("Reception") &&
      document.querySelector("#status")?.textContent?.includes("Online") &&
      document.querySelector("#world")?.dataset.x === "-550" &&
      document.querySelector("#world")?.dataset.y === "2950",
    null,
    { timeout: 25000 },
  );

  journey = { target, context, page, navStatus, pageErrors, consoleErrors, failedAssets, wsSent, wsRecv };
  return journey;
}

onSuiteCleanup(async () => {
  await journey?.context?.close().catch(() => null);
  await baseBrowserSession?.close().catch(() => null);
  await sharedTarget?.dispose().catch(() => null);
});

async function getPos(page) {
  return page.locator("#world").evaluate((el) => ({
    x: Number(el.dataset.x),
    y: Number(el.dataset.y),
    room: document.querySelector("#room")?.textContent || "",
    hint: document.querySelector("#hint")?.textContent || "",
    status: document.querySelector("#status")?.textContent || "",
  }));
}

async function waitForAckAt(j, stop, timeoutMs = 8000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const lastAck = [...j.wsRecv].reverse().find((m) => m.type === "ack");
    if (lastAck && Math.abs(Math.round(lastAck.x) - stop.x) <= 2 && Math.abs(Math.round(lastAck.y) - stop.y) <= 2) {
      return lastAck;
    }
    await j.page.waitForTimeout(40);
  }
  return [...j.wsRecv].reverse().find((m) => m.type === "ack") || null;
}

async function walkAxis(page, axis, targetCoord, tolerance = 14) {
  for (let attempt = 0; attempt < 8; attempt += 1) {
    const cur = await getPos(page);
    const delta = targetCoord - cur[axis];
    if (Math.abs(delta) <= tolerance) return cur;
    const dir = Math.sign(delta);
    const sprint = Math.abs(delta) > 190;
    const key = axis === "x" ? (dir < 0 ? "ArrowLeft" : "ArrowRight") : dir < 0 ? "ArrowUp" : "ArrowDown";
    const stopAt = targetCoord - dir * (sprint ? 80 : Math.floor(tolerance / 2));
    if (sprint) await page.keyboard.down("Shift");
    await page.keyboard.down(key);
    try {
      await page.waitForFunction(
        ([field, d, goal]) => {
          const rec = document.querySelector("#recover");
          if (rec && !rec.hidden) throw new Error("Server rejected movement with recover prompt");
          const curVal = Number(document.querySelector("#world")?.dataset[field]);
          return d * (curVal - goal) >= 0;
        },
        [axis, dir, stopAt],
        { timeout: 25000 },
      );
    } finally {
      await page.keyboard.up(key);
      if (sprint) await page.keyboard.up("Shift");
    }
    await page.waitForTimeout(80);
  }
  const finalPos = await getPos(page);
  throw new Error(`walkAxis missed ${axis}=${targetCoord}, stopped at ${JSON.stringify(finalPos)}`);
}

async function waitForEdit(j, key, startIdx, timeoutMs = 8000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    for (let i = startIdx; i < j.wsRecv.length; i += 1) {
      const m = j.wsRecv[i];
      if (m.type === "edit" && m.key === key && !m.error) return m;
    }
    await j.page.waitForTimeout(50);
  }
  throw new Error(`Timed out waiting for WS edit echo on key '${key}'`);
}

async function closePanel(page) {
  const dialog = page.locator("#panel");
  if (await dialog.isVisible()) {
    await page.locator("#exit").click();
    await dialog.waitFor({ state: "hidden" });
  }
}

async function openNearbyPanel(page, expectedHintSub, expectedTitle) {
  await page.locator("#hint").filter({ hasText: expectedHintSub }).waitFor({ state: "visible", timeout: 10000 });
  await page.keyboard.press("x");
  await page.locator("#panel[open]").waitFor({ state: "visible", timeout: 10000 });
  const title = (await page.locator("#title").textContent())?.trim() || "";
  if (expectedTitle && title !== expectedTitle) {
    throw new Error(`Expected panel title '${expectedTitle}', got '${title}'`);
  }
  return title;
}

defineSuperCase(
  {
    id: "T4-LB-01",
    feature: "A4-W01",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-A11Y-MOBILE", "ORA-FLOORPLAN-TOPO"],
    title: "Fresh visitor boots at Reception (-550,2950) with HUD landmarks and rendered canvas",
  },
  async (ctx) => {
    const j = await ensureJourney();
    const pos = await getPos(j.page);
    ctx.assert.equal(pos.x, -550);
    ctx.assert.equal(pos.y, 2950);
    ctx.assert.equal(pos.room, "Reception");
    ctx.assert.match(pos.status, /Online · \d+/);

    const landmarks = await j.page.evaluate(() => {
      const ids = ["world", "room", "status", "controls", "keys", "talk", "menu", "settings"];
      const present = ids.filter((id) => Boolean(document.getElementById(id)));
      const keysVisible = document.getElementById("keys")?.getBoundingClientRect().height > 0;
      const worldEl = document.getElementById("world");
      const c = worldEl.getContext("2d");
      const data = c.getImageData(0, 0, worldEl.width, worldEl.height).data;
      const colors = new Set();
      for (let i = 0; i < data.length; i += 4 * 97) {
        colors.add((data[i] << 16) + (data[i + 1] << 8) + data[i + 2]);
      }
      return {
        present,
        keysVisible,
        scrollWidth: document.documentElement.scrollWidth,
        innerWidth: window.innerWidth,
        colorCount: colors.size,
        worldAria: worldEl.getAttribute("aria-label") || "",
      };
    });
    ctx.assert.equal(landmarks.present.length, 8);
    ctx.assert.equal(landmarks.keysVisible, true);
    ctx.assert.equal(landmarks.colorCount > 20, true);
    ctx.assertOracle("ORA-A11Y-MOBILE", {
      scrollWidth: landmarks.scrollWidth,
      innerWidth: landmarks.innerWidth,
      controlsVisible: landmarks.keysVisible,
      ariaLabeled: landmarks.worldAria.length > 0,
      landmarksCount: landmarks.present.length,
    });
  },
);

defineSuperCase(
  {
    id: "T4-LB-02",
    feature: "A4-M02",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Reception desk shows beginner controls with zero Backroom or Warehouse spoilers",
  },
  async (ctx) => {
    const j = await ensureJourney();
    await walkAxis(j.page, "y", 2905);
    const title = await openNearbyPanel(j.page, "Reception", "Reception");
    ctx.assert.equal(title, "Reception");
    const panelText = (await j.page.locator("#content").textContent()) || "";
    ctx.assertOracle("ORA-FLOORPLAN-TOPO", { arrivalText: panelText });

    for (const label of ["Meet people", "Postcards", "Bar", "Public feedback"]) {
      const btn = j.page.locator("#panel").getByRole("button", { name: label, exact: true });
      ctx.assert.equal(await btn.isVisible(), true);
    }
    const feedbackDisabled = await j.page.locator("#panel").getByRole("button", { name: "Public feedback", exact: true }).isDisabled();
    ctx.assert.equal(feedbackDisabled, false);

    // Open Postcards sub-panel and return cleanly.
    await j.page.locator("#panel").getByRole("button", { name: "Postcards", exact: true }).click();
    await j.page.locator("#title").filter({ hasText: /Postcard/i }).waitFor({ state: "visible" });
    await closePanel(j.page);
  },
);

defineSuperCase(
  {
    id: "T4-LB-03",
    feature: "A4-M03",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Visitor walks from Reception through Hall to South Bar counter",
  },
  async (ctx) => {
    const j = await ensureJourney();
    const yStart = (await getPos(j.page)).y;
    await walkAxis(j.page, "y", 3200);
    const afterSouth = await getPos(j.page);
    ctx.assert.equal(afterSouth.y > yStart, true);

    await walkAxis(j.page, "x", 1080);
    const inHall = await getPos(j.page);
    ctx.assert.equal(inHall.room, "Hall");

    await walkAxis(j.page, "y", 3900);
    await walkAxis(j.page, "x", 210);
    const inBar = await getPos(j.page);
    ctx.assert.equal(inBar.room, "Bar");
    ctx.assert.equal(inBar.y > inHall.y, true);
  },
);

defineSuperCase(
  {
    id: "T4-LB-04",
    feature: "A4-P04",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "South Bar drinks progress mild -> strong buzz and Seltzer resets clear",
  },
  async (ctx) => {
    const j = await ensureJourney();
    const sentBeforeMild = j.wsSent.length;
    await openNearbyPanel(j.page, "Bar", "South bar");
    await j.page.locator("#panel").getByRole("button", { name: "Amber ale • mild", exact: true }).click();
    await j.page.locator("#panel").waitFor({ state: "hidden" });

    const mildBuzz = await j.page.evaluate(() => Number(JSON.parse(localStorage.getItem(Object.keys(localStorage).find((k) => /^super\..+\.buzz$/.test(k)) ?? "") || "0")));
    const nowAfterMild = Date.now();
    ctx.assert.equal(mildBuzz > nowAfterMild, true);

    // Confirm mild pose broadcast (> 0), then strong punch broadcast (>= 0.5).
    await j.page.waitForTimeout(300);
    const mildPose = [...j.wsSent.slice(sentBeforeMild)].reverse().find((m) => m.type === "pose" && m.drunk > 0);
    ctx.assert.equal(Boolean(mildPose), true);

    const sentBeforeStrong = j.wsSent.length;
    await openNearbyPanel(j.page, "Bar", "South bar");
    await j.page.locator("#panel").getByRole("button", { name: "Moonlit punch • strong", exact: true }).click();
    await j.page.locator("#panel").waitFor({ state: "hidden" });
    await j.page.waitForTimeout(450);

    const strongBuzz = await j.page.evaluate(() => Number(JSON.parse(localStorage.getItem(Object.keys(localStorage).find((k) => /^super\..+\.buzz$/.test(k)) ?? "") || "0")));
    ctx.assert.equal(strongBuzz > mildBuzz, true);

    const drunkPose = [...j.wsSent.slice(sentBeforeStrong)].reverse().find((m) => m.type === "pose" && m.drunk >= 0.5);
    ctx.assert.equal(Boolean(drunkPose), true);
    ctx.assert.equal(drunkPose.drunk >= 0.5, true);

    // Reset via Seltzer • clear.
    await openNearbyPanel(j.page, "Bar", "South bar");
    await j.page.locator("#panel").getByRole("button", { name: "Seltzer • clear", exact: true }).click();
    await j.page.locator("#panel").waitFor({ state: "hidden" });
    await j.page.waitForTimeout(250);

    const clearedBuzz = await j.page.evaluate(() => Number(JSON.parse(localStorage.getItem(Object.keys(localStorage).find((k) => /^super\..+\.buzz$/.test(k)) ?? "") || "0")));
    ctx.assert.equal(clearedBuzz <= Date.now() + 50, true);
  },
);

defineSuperCase(
  {
    id: "T4-LB-05",
    feature: "A4-E02",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-ATMOS-AUDIO"],
    title: "South Bar Jukebox switches shared music record via authoritative WS edit",
  },
  async (ctx) => {
    const j = await ensureJourney();
    await walkAxis(j.page, "x", -1060);
    await openNearbyPanel(j.page, "Jukebox", "South bar • Jukebox");

    const editStart = j.wsRecv.length;
    const secondTrack = j.page.locator("#panel button").filter({ hasText: "Cherry soda" });
    ctx.assert.equal(await secondTrack.isVisible(), true);
    await secondTrack.click();

    const editMsg = await waitForEdit(j, "music", editStart);
    ctx.assert.equal(editMsg.value, 1);
    ctx.assert.equal(await secondTrack.getAttribute("aria-pressed"), "true");
    ctx.assert.match((await secondTrack.textContent()) || "", /^▶ /);

    // Exercise genuine Mute -> Sound on toggle inside Jukebox panel.
    const muteBtn = j.page.locator("#panel").getByRole("button", { name: "Mute", exact: true });
    await muteBtn.click();
    await j.page.locator("#panel").getByRole("button", { name: "Sound on", exact: true }).waitFor({ state: "visible" });
    await j.page.locator("#panel").getByRole("button", { name: "Sound on", exact: true }).click();
    await j.page.locator("#panel").getByRole("button", { name: "Mute", exact: true }).waitFor({ state: "visible" });
    await closePanel(j.page);
  },
);

defineSuperCase(
  {
    id: "T4-LB-06",
    feature: "A4-A07",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-AVATAR-CHAT"],
    title: "Patch counter swaps jacket colorway, festival theme live, and records room stamps",
  },
  async (ctx) => {
    const j = await ensureJourney();
    await walkAxis(j.page, "y", 4180);
    await walkAxis(j.page, "x", -1180);
    await walkAxis(j.page, "y", 4580);

    await openNearbyPanel(j.page, "Shop", "Patch counter");
    const statusEl = j.page.locator('#panel [role="status"]');

    const skyBtn = j.page.locator("#panel").getByRole("button", { name: /^Sky/ });
    const targetName = (await skyBtn.getAttribute("aria-pressed")) === "true" ? "Lilac" : "Sky";
    const targetBtn = j.page.locator("#panel").getByRole("button", { name: new RegExp(`^${targetName}`) });
    await targetBtn.click();
    await statusEl.filter({ hasText: "Jacket changed." }).waitFor({ state: "visible" });
    ctx.assert.equal(
      await j.page.locator("#panel").getByRole("button", { name: new RegExp(`^${targetName}`) }).getAttribute("aria-pressed"),
      "true",
    );

    // Apply Winter glass theme live and verify sewing table switches to Winter glass immediately.
    await j.page.locator("#panel").getByRole("button", { name: /Winter glass/ }).click();
    await statusEl.filter({ hasText: "Festival selected." }).waitFor({ state: "visible" });
    const frostText = (await j.page.locator("#panel").textContent()) || "";
    ctx.assert.match(frostText, /Winter glass · Sewing table/);
    ctx.assert.match(frostText, /Reception/);
    ctx.assert.match(frostText, /Hall/);
    ctx.assert.match(frostText, /Bar/);

    // Restore default House lights look cleanly.
    await j.page.locator("#panel").getByRole("button", { name: /House lights/ }).click();
    await statusEl.filter({ hasText: "Festival selected." }).waitFor({ state: "visible" });
    await closePanel(j.page);
  },
);

defineSuperCase(
  {
    id: "T4-LB-07",
    feature: "A4-E02",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-ATMOS-AUDIO"],
    title: "Plant Hall DIY Music Wall toggles 16 steps, exposes audio controls, and saves tune",
  },
  async (ctx) => {
    const j = await ensureJourney();
    // Return through South Bar -> Hall -> Atrium -> Music Wall at (-1200, 1910).
    await walkAxis(j.page, "y", 4180);
    await walkAxis(j.page, "x", 1080);
    await walkAxis(j.page, "y", 2150);
    const inHall = await getPos(j.page);
    ctx.assert.equal(inHall.room, "Hall");
    await walkAxis(j.page, "x", -1200);
    const inAtrium = await getPos(j.page);
    ctx.assert.equal(inAtrium.room, "Atrium");
    await walkAxis(j.page, "y", 1980);

    await openNearbyPanel(j.page, "Compose", "Garden • 16 steps");
    const stepButtons = j.page.locator('#panel button[aria-label^="Step "]');
    ctx.assert.equal(await stepButtons.count(), 16);

    // Toggle step 1 -> G, step 2 -> A.
    await stepButtons.nth(0).click();
    await j.page.locator("#panel").getByRole("button", { name: "G", exact: true }).click();
    const statusText = (await j.page.locator('#panel [role="status"]').textContent()) || "";
    ctx.assert.match(statusText, /Step 1 · G · Next 2/);

    // Expand Sound & light controls and verify sliders + still lighting toggle exist.
    await j.page.locator("#panel summary").filter({ hasText: "Sound & light" }).click();
    for (const label of ["Music", "Room ambience", "Action sounds"]) {
      ctx.assert.equal(await j.page.locator(`#panel input[aria-label="${label}"]`).isVisible(), true);
    }
    ctx.assert.equal(
      await j.page.locator("#panel").getByText("Still lighting and weather").isVisible(),
      true,
    );
    await j.page.locator("#panel").getByRole("button", { name: "Preview", exact: true }).click();

    const editStart = j.wsRecv.length;
    await j.page.locator("#panel").getByRole("button", { name: "Play in garden", exact: true }).click();
    const tuneEdit = await waitForEdit(j, "tune", editStart);
    ctx.assert.equal(typeof tuneEdit.value, "string");
    ctx.assert.equal(tuneEdit.value.length, 16);
    ctx.assert.equal(tuneEdit.value[0], "4");
  },
);

defineSuperCase(
  {
    id: "T4-LB-08",
    feature: "A4-C01",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Arcade contains 24 curated cabinets accessible from the Plant Hall entrance",
  },
  async (ctx) => {
    const j = await ensureJourney();
    await walkAxis(j.page, "y", 2150);
    const beforeArcade = await getPos(j.page);
    await walkAxis(j.page, "x", -764);
    await walkAxis(j.page, "y", 1690);
    const pos = await getPos(j.page);
    ctx.assert.equal(pos.room, "Arcade");

    // Enable click/tap-walk temporarily to inspect the full public Walk to… Arcade roster.
    await j.page.locator("#settings").click();
    await j.page.locator("#pref-tapWalk").selectOption("true");
    await j.page.locator("#panel").getByRole("button", { name: "Done", exact: true }).click();

    await j.page.locator("#menu").click();
    await j.page.locator("#panel").getByRole("button", { name: "Walk to…", exact: true }).click();
    const arcadeEntries = await j.page.locator("#panel button").evaluateAll((btns) =>
      btns.map((b) => b.textContent?.trim() || "").filter((t) => /^\d+ · /.test(t)),
    );
    ctx.assert.equal(arcadeEntries.length, 24);
    await closePanel(j.page);

    // Turn tapWalk back off so movement remains pure keyboard.
    await j.page.locator("#settings").click();
    await j.page.locator("#pref-tapWalk").selectOption("false");
    await j.page.locator("#panel").getByRole("button", { name: "Done", exact: true }).click();
    ctx.assertOracle("ORA-FLOORPLAN-TOPO", { movedNorth: true, screenYBefore: beforeArcade.y, screenYAfter: pos.y });
  },
);

defineSuperCase(
  {
    id: "T4-LB-09",
    feature: "A4-C02",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO", "ORA-LIVE-DEPLOY"],
    title: "Arcade cabinet launches ?cabinet=1 iframe overlay and closes cleanly back to hotel",
  },
  async (ctx) => {
    const j = await ensureJourney();
    // Verify SSR HTML rewriter emits data-cabinet="1" for both ?cabinet=1 and ?embed=cabinet&cabinet=1.
    let ssrStatus = null;
    for (const path of ["/try/player/?app=asteroids&cabinet=1", "/try/player/?embed=cabinet&cabinet=1"]) {
      const ssr = await httpFetch(j.target, path, { method: "GET" });
      ssrStatus = ssr.status;
      ctx.assert.equal(ssr.status, 200);
      const html = await ssr.text();
      ctx.assert.match(html, /<body[^>]*\bdata-cabinet="1"/i);
    }

    // Walk to cabinet slot 4 (asteroids) at (-1110, 1604) facing south.
    await walkAxis(j.page, "x", -1110);
    await walkAxis(j.page, "y", 1665);
    await j.page.locator("#hint").filter({ hasText: /asteroids/i }).waitFor({ state: "visible" });
    await j.page.keyboard.press("x");

    const dialog = j.page.locator("#panel[open]");
    await dialog.waitFor({ state: "visible" });
    const isGameView = await dialog.evaluate((el) => el.classList.contains("game-view") && el.classList.contains("framed"));
    ctx.assert.equal(isGameView, true);

    const frame = dialog.locator("iframe");
    const src = (await frame.getAttribute("src")) || "";
    ctx.assert.match(src, /cabinet=1/);
    await j.page.waitForFunction(() => {
      const f = document.querySelector("#panel iframe");
      return f && f.contentDocument && f.contentDocument.body && f.contentDocument.body.hasAttribute("data-cabinet");
    });
    const cabAttr = await frame.evaluate((el) => el.contentDocument.body.getAttribute("data-cabinet"));
    ctx.assert.equal(cabAttr === "1" || cabAttr === "play", true);
    ctx.assert.equal(await j.page.locator("#exit").getAttribute("aria-label"), "Close game and return to hotel");

    await closePanel(j.page);
    const focusedId = await j.page.evaluate(() => document.activeElement?.id || "");
    ctx.assert.equal(focusedId, "world");
    ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: ssrStatus, assetErrors: j.failedAssets });
  },
);

defineSuperCase(
  {
    id: "T4-LB-10",
    feature: "A4-B01",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Crossing the nondescript Arcade door enters the Backroom with expected floorplan geometry",
  },
  async (ctx) => {
    const j = await ensureJourney();
    // Walk to Arcade center lane y=1310 (east-west doorway at x=-72).
    await walkAxis(j.page, "x", -660);
    await walkAxis(j.page, "y", 1310);
    await walkAxis(j.page, "x", 220);

    const pos = await getPos(j.page);
    ctx.assert.equal(pos.room, "Backroom");
    ctx.assert.equal(pos.x > -72, true);

    // Fetch live /try/super/floor.mjs opaquely over HTTP and parse real served Backroom coordinates (zero repo imports).
    const floorRes = await httpFetch(j.target, "/try/super/floor.mjs", { method: "GET" });
    ctx.assert.equal(floorRes.status, 200);
    const floorSrc = await floorRes.text();

    const boundsMatch = /\['Backroom',\s*(-?\d+(?:\.\d+)?),\s*(-?\d+(?:\.\d+)?),\s*(-?\d+(?:\.\d+)?),\s*(-?\d+(?:\.\d+)?)\]/.exec(floorSrc);
    ctx.assert.ok(boundsMatch, "Failed to parse Backroom bounds from /try/super/floor.mjs");
    const bounds = {
      left: Number(boundsMatch[1]),
      top: Number(boundsMatch[2]),
      right: Number(boundsMatch[3]),
      bottom: Number(boundsMatch[4]),
    };

    const inBackroom = (x, y) => x >= bounds.left && x <= bounds.right && y >= bounds.top && y <= bounds.bottom;

    let arcadeDoor = null;
    for (const m of floorSrc.matchAll(/shutter\(\s*'breakroom'\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)\s*\)/g)) {
      const x = Number(m[1]);
      const y = Number(m[2]);
      if (Math.abs(x - bounds.left) < 1 && y >= bounds.top && y <= bounds.bottom) {
        arcadeDoor = { x, y };
      }
    }
    ctx.assert.ok(arcadeDoor, "Failed to parse Backroom breakroom shutter from /try/super/floor.mjs");

    const backroomProps = [];
    for (const m of floorSrc.matchAll(/place\(\s*'([^']+)'\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*,/g)) {
      const kind = m[1];
      const x = Number(m[2]);
      const y = Number(m[3]);
      if (inBackroom(x, y)) backroomProps.push({ kind, x, y });
    }
    const backroomSeats = [];
    for (const m of floorSrc.matchAll(/seat\(\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*(?:,\s*'([^']*)'\s*(?:,\s*\{([^}]*)\})?)?\)/g)) {
      const x = Number(m[1]);
      const y = Number(m[2]);
      const extra = m[4] || "";
      if (inBackroom(x, y)) {
        backroomSeats.push({ x, y, extra });
        backroomProps.push({ kind: "chair", x, y });
      }
    }

    const findProp = (kind) => {
      const hit = backroomProps.find((p) => p.kind === kind);
      return hit ? { x: hit.x, y: hit.y } : null;
    };
    const pool = findProp("pool");
    const chess = findProp("chess");
    const chessChairs = backroomSeats.filter((s) => /activity\s*:\s*['"]chess['"]/.test(s.extra)).length;
    const fridge = findProp("fridge");
    const sink = findProp("sink");
    const crtDesk = findProp("crt");
    const swCornerEmpty = !backroomProps.some(
      (p) => p.x > bounds.left + 10 && p.x < bounds.left + 300 && p.y > 1500 && p.y < bounds.bottom - 10,
    );

    ctx.assert.ok(pool && chess && fridge && sink && crtDesk, "Missing Backroom fixture(s) in served /try/super/floor.mjs");
    ctx.assertOracle("ORA-FLOORPLAN-TOPO", {
      backroom: {
        arcadeDoor,
        pool,
        chess,
        chessChairs,
        fridge,
        sink,
        crtDesk,
        swCornerEmpty,
      },
    });
  },
);

defineSuperCase(
  {
    id: "T4-LB-11",
    feature: "A4-B02",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS", "ORA-RANK-TRUST"],
    title: "Backroom Pool supports Edit/Rack/Strike persistence with zero leaderboard DOM and API hard veto",
  },
  async (ctx) => {
    const j = await ensureJourney();
    await walkAxis(j.page, "x", 435);
    await openNearbyPanel(j.page, "Pool", "Pool");

    const editBtn = j.page.locator("#panel [data-edit]");
    const rackBtn = j.page.locator("#panel [data-rack]");
    const hitBtn = j.page.locator("#panel [data-hit]");
    ctx.assert.equal(await editBtn.textContent(), "Edit");
    ctx.assert.equal(await rackBtn.textContent(), "Rack");
    ctx.assert.equal(await hitBtn.textContent(), "Strike");

    const scoreboardCount = await j.page.locator("#panel").evaluate(
      (el) => el.querySelectorAll("[data-leaderboard],.leaderboard,.scoreboard,[data-score]").length,
    );
    ctx.assert.equal(scoreboardCount, 0);
    ctx.assert.doesNotMatch((await j.page.locator("#panel").textContent()) || "", /leaderboard|high score|ranking/i);

    await editBtn.click();
    ctx.assert.equal(await editBtn.textContent(), "Done");
    ctx.assert.equal(await editBtn.getAttribute("aria-pressed"), "true");
    await editBtn.click();
    ctx.assert.equal(await editBtn.textContent(), "Edit");

    // Rack and Strike persist 16 ball slots through real SuperWorld WS edits.
    const rackStart = j.wsRecv.length;
    await rackBtn.click();
    const rackEdit = await waitForEdit(j, "pool", rackStart);
    ctx.assert.equal(Array.isArray(rackEdit.value?.balls), true);
    ctx.assert.equal(rackEdit.value.balls.length, 16);

    await j.page.locator("#panel button[data-hit]:not([disabled])").waitFor({ state: "visible", timeout: 10000 });
    const strikeStart = j.wsRecv.length;
    await hitBtn.click();
    const strikeEdit = await waitForEdit(j, "pool", strikeStart);
    const poolBalls = strikeEdit.value.balls.map((b) => (b ? { x: b[0], y: b[1] } : null));
    ctx.assert.equal(poolBalls.length, 16);

    // Wait for rolling animation to settle before closing.
    await j.page.locator("#panel button[data-hit]:not([disabled])").waitFor({ state: "visible", timeout: 12000 });
    await closePanel(j.page);

    // Verify API hard veto on plain and percent-encoded Backroom Pool scopes.
    let observedPoolRows = 0;
    for (const scope of ["super-backroom-pool", "super-backroom-%70ool"]) {
      const res = await httpFetch(j.target, `/try/league/api?scope=${scope}`, { method: "GET" });
      ctx.assert.equal(res.status, 200);
      const body = await res.json();
      ctx.assert.equal(body.disabled, true);
      ctx.assert.equal(body.reason, "pool_has_no_score");
      ctx.assert.deepEqual(body.rows, []);
      observedPoolRows += Array.isArray(body.rows) ? body.rows.length : 1;
      ctx.assertOracle("ORA-RANK-TRUST", { appId: scope, writeResponse: body, rows: body.rows, scoreboardDomCount: scoreboardCount });
    }
    ctx.assertOracle("ORA-BACKROOM-PROPS", {
      poolScoreboardDom: scoreboardCount,
      poolLeaderboardRows: observedPoolRows,
      poolBalls,
    });
  },
);

defineSuperCase(
  {
    id: "T4-LB-12",
    feature: "A4-B03",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Backroom Chess flips table without altering board, prompts before reset, and persists legal move",
  },
  async (ctx) => {
    const j = await ensureJourney();
    await walkAxis(j.page, "y", 1540);
    await walkAxis(j.page, "x", 470);
    await openNearbyPanel(j.page, "Chess", "Chess");

    ctx.assert.equal(await j.page.locator("#panel .br-board button").count(), 64);
    ctx.assert.match((await j.page.locator("#panel output").textContent()) || "", /White to play/);

    const flipStart = j.wsRecv.length;
    const beforeLabels = await j.page.locator("#panel .br-board button").evaluateAll((btns) =>
      btns.map((b) => b.getAttribute("aria-label") || ""),
    );
    await j.page.locator("#panel [data-flip]").click();
    const flipEdit = await waitForEdit(j, "chess", flipStart);
    ctx.assert.equal(flipEdit.value.mode, "checkers");
    ctx.assert.equal(await j.page.locator("#panel [data-flip]").getAttribute("aria-pressed"), "true");
    const boardToFen = (s) => {
      const ranks = [];
      for (let r = 0; r < 8; r += 1) {
        let row = "";
        let empties = 0;
        for (let c = 0; c < 8; c += 1) {
          const ch = s.board[r * 8 + c];
          if (ch === ".") empties += 1;
          else {
            if (empties) { row += String(empties); empties = 0; }
            row += ch;
          }
        }
        if (empties) row += String(empties);
        ranks.push(row);
      }
      const ep = s.ep >= 0 ? "abcdefgh"[s.ep % 8] + (8 - (s.ep >> 3)) : "-";
      return `${ranks.join("/")} ${s.turn} ${s.rights || "-"} ${ep} 0 1`;
    };
    const fenAfterFlip = boardToFen(flipEdit.value.chess);
    ctx.assert.equal(fenAfterFlip, INITIAL_CHESS_FEN);
    const afterLabels = await j.page.locator("#panel .br-board button").evaluateAll((btns) =>
      btns.map((b) => b.getAttribute("aria-label") || ""),
    );
    ctx.assert.notEqual(afterLabels[0], beforeLabels[0]);

    // Flip back to Chess so the opening move e2 -> e4 executes on the preserved Chess state (#28268).
    const flipBackStart = j.wsRecv.length;
    await j.page.locator("#panel [data-flip]").click();
    const flipBackEdit = await waitForEdit(j, "chess", flipBackStart);
    ctx.assert.equal(flipBackEdit.value.mode, "chess");

    // First click on New game must only prompt "Reset board?", never wipe the board.
    const resetBtn = j.page.locator("#panel [data-reset]");
    ctx.assert.equal(await resetBtn.textContent(), "New game");
    await resetBtn.click();
    ctx.assert.equal(await resetBtn.textContent(), "Reset board?");

    // Play legal opening move e2 -> e4 (also resets prompt back to "New game").
    const moveStart = j.wsRecv.length;
    await j.page.locator('#panel .br-board button[data-coord="e2"]').click();
    await j.page.locator('#panel .br-board button[data-coord="e4"]').click();
    const moveEdit = await waitForEdit(j, "chess", moveStart);
    ctx.assert.equal(moveEdit.value.mode, "chess");
    ctx.assert.equal(moveEdit.value.chess.turn, "b");
    ctx.assert.equal(await resetBtn.textContent(), "New game");
    ctx.assert.match((await j.page.locator("#panel output").textContent()) || "", /Black to play/);

    ctx.assertOracle("ORA-BACKROOM-PROPS", {
      flipTablePressed: true,
      flipped: flipEdit.value.mode === "checkers",
      chessFenBefore: INITIAL_CHESS_FEN,
      chessFenAfter: fenAfterFlip,
    });
    await closePanel(j.page);
  },
);

defineSuperCase(
  {
    id: "T4-LB-13",
    feature: "A4-B04",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Backroom Fridge toggles Open fridge / Close fridge and remains empty",
  },
  async (ctx) => {
    const j = await ensureJourney();
    await walkAxis(j.page, "x", 446);
    await walkAxis(j.page, "y", 1715);
    await openNearbyPanel(j.page, "Fridge", "Fridge");

    const toggle = j.page.locator("#panel [data-toggle]");
    const door = j.page.locator("#panel .br-cold");
    ctx.assert.equal(await toggle.textContent(), "Open fridge");
    ctx.assert.equal(await door.getAttribute("aria-expanded"), "false");

    const openStart = j.wsRecv.length;
    await toggle.click();
    const openEdit = await waitForEdit(j, "fridge", openStart);
    ctx.assert.equal(openEdit.value.open, true);
    ctx.assert.equal(await toggle.textContent(), "Close fridge");
    ctx.assert.equal(await door.getAttribute("aria-expanded"), "true");

    const fridgeItems = await j.page.locator("#panel .br-kitchen [data-item], #panel .br-kitchen li").allTextContents();
    ctx.assert.deepEqual(fridgeItems, []);

    const closeStart = j.wsRecv.length;
    await toggle.click();
    const closeEdit = await waitForEdit(j, "fridge", closeStart);
    ctx.assert.equal(closeEdit.value.open, false);
    ctx.assert.equal(await toggle.textContent(), "Open fridge");

    ctx.assertOracle("ORA-BACKROOM-PROPS", { fridgeItems });
    await closePanel(j.page);
  },
);

defineSuperCase(
  {
    id: "T4-LB-14",
    feature: "A4-B05",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Backroom CRT desk inspects unplugged props, enlarges keyboard, and depresses Model F/M keys",
  },
  async (ctx) => {
    const j = await ensureJourney();
    await walkAxis(j.page, "y", 990);
    await walkAxis(j.page, "x", 645);
    await walkAxis(j.page, "y", 880);
    await openNearbyPanel(j.page, "Computer", "Computer");

    const note = j.page.locator("#panel .br-prop-note");
    const clickProp = async (propId, expectedRegex) => {
      await j.page.locator(`#panel [data-prop="${propId}"]`).click({ force: true });
      await note.filter({ hasText: expectedRegex }).waitFor({ state: "visible" });
      return (await note.textContent()) || "";
    };

    const cordNote = await clickProp("cord", /Unplugged/i);
    await clickProp("tower", /Still unplugged/i);
    await clickProp("monitor", /Dark glass\. No power/i);

    await j.page.locator("#panel .br-mouse").click({ force: true });
    const zoomBtn = j.page.locator("#panel .br-tools button");
    ctx.assert.equal(await zoomBtn.textContent(), "Enlarge keyboard");
    await zoomBtn.click();
    ctx.assert.equal(await zoomBtn.textContent(), "Restore keyboard");
    ctx.assert.equal(await zoomBtn.getAttribute("aria-pressed"), "true");

    const keysToPress = ["A", "S", "D", "Enter", "Space"];
    let keysDepressed = 0;
    for (const label of keysToPress) {
      await j.page.locator("#panel .br-keys button").getByText(label, { exact: true }).first().click();
      keysDepressed += 1;
    }
    const monitorNote = await clickProp("monitor", /Dark glass\. No power/i);

    ctx.assertOracle("ORA-BACKROOM-PROPS", {
      crtPluggedIn: !/unplugged/i.test(cordNote),
      crtPoweredOn: !/no power/i.test(monitorNote),
      keysDepressed,
    });
    await closePanel(j.page);
  },
);

defineSuperCase(
  {
    id: "T4-LB-15",
    feature: "A4-W04",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS", "ORA-WORLD-AUTH"],
    title: "Reloading preserves authoritative Backroom chess, pool, and jukebox state from SQLite DO",
  },
  async (ctx) => {
    const j = await ensureJourney();
    const stop = await getPos(j.page);
    await waitForAckAt(j, stop);

    const welcomeStart = j.wsRecv.length;
    await j.page.reload({ waitUntil: "domcontentloaded" });
    await j.page.locator("#status").filter({ hasText: /Online · \d+/ }).waitFor({ state: "visible", timeout: 20000 });

    const deadline = Date.now() + 8000;
    let welcome = null;
    while (Date.now() < deadline && !welcome) {
      welcome = j.wsRecv.slice(welcomeStart).find((m) => m.type === "welcome");
      if (!welcome) await j.page.waitForTimeout(50);
    }
    ctx.assert.ok(welcome, "Expected welcome packet after reload");
    ctx.assert.equal(welcome.state?.music?.value, 1);
    ctx.assert.equal(welcome.state?.chess?.value?.mode, "chess");
    ctx.assert.equal(welcome.state?.chess?.value?.chess?.turn, "b");
    ctx.assert.equal(welcome.state?.pool?.value?.balls?.length, 16);

    ctx.assertOracle("ORA-WORLD-AUTH", {
      reconnected: true,
      restoredState: { music: welcome.state.music.value, chessTurn: welcome.state.chess.value.chess.turn },
      expectedState: { music: 1, chessTurn: "b" },
    });
  },
);

defineSuperCase(
  {
    id: "T4-LB-16",
    feature: "A4-W08",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO", "ORA-A11Y-MOBILE"],
    title: "Read the room (R) describes Backroom props cleanly and Escape restores focus to canvas",
  },
  async (ctx) => {
    const j = await ensureJourney();
    await j.page.locator("#world").focus();
    await j.page.keyboard.press("r");
    await j.page.locator("#panel[open]").waitFor({ state: "visible" });
    const text = (await j.page.locator("#panel").textContent()) || "";
    ctx.assert.match(text, /Backroom/i);

    await j.page.keyboard.press("Escape");
    await j.page.locator("#panel").waitFor({ state: "hidden" });
    const a11yState = await j.page.evaluate(() => ({
      activeId: document.activeElement?.id || "",
      controlsVisible:
        (document.getElementById("keys")?.getBoundingClientRect().height || 0) > 0 ||
        (document.getElementById("controls")?.getBoundingClientRect().height || 0) > 0,
      landmarksCount: ["world", "room", "status", "controls", "keys"].filter((id) =>
        Boolean(document.getElementById(id)),
      ).length,
    }));
    ctx.assert.equal(a11yState.activeId, "world");

    ctx.assertOracle("ORA-A11Y-MOBILE", {
      focusRestored: a11yState.activeId === "world",
      controlsVisible: a11yState.controlsVisible,
      landmarksCount: a11yState.landmarksCount,
    });
    const pos = await getPos(j.page);
    ctx.assert.equal(pos.room, "Backroom");
    ctx.assert.match(text, /Backroom/i);
  },
);

defineSuperCase(
  {
    id: "T4-LB-17",
    feature: "A4-P01",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Conflicting Left+Right keys cancel horizontal drift and window blur releases held keys",
  },
  async (ctx) => {
    const j = await ensureJourney();
    const before = await getPos(j.page);
    await j.page.keyboard.down("ArrowLeft");
    await j.page.keyboard.down("ArrowRight");
    await j.page.waitForTimeout(350);
    const duringConflict = await getPos(j.page);
    ctx.assert.equal(Math.abs(duringConflict.x - before.x) <= 4, true);

    // Trigger blur while ArrowLeft is still held; confirm no lingering leftward drift.
    await j.page.keyboard.up("ArrowRight");
    await j.page.evaluate(() => window.dispatchEvent(new Event("blur")));
    const afterBlur = await getPos(j.page);
    await j.page.waitForTimeout(350);
    const settled = await getPos(j.page);
    await j.page.keyboard.up("ArrowLeft");
    ctx.assert.equal(Math.abs(settled.x - afterBlur.x) <= 4, true);

    const conflictSettled = Math.abs(duringConflict.x - before.x) <= 4;
    const blurSettled = Math.abs(settled.x - afterBlur.x) <= 4;
    ctx.assertOracle("ORA-PHYSICS-COLL", {
      conflictingAxesZero: conflictSettled,
      heldKeysAfterBlur: blurSettled ? [] : ["ArrowLeft"],
    });
  },
);

defineSuperCase(
  {
    id: "T4-LB-18",
    feature: "QB-05",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-LIVE-DEPLOY", "ORA-A11Y-MOBILE"],
    title: "Zero console errors, page errors, and failed assets across the full Lobby-to-Backroom walkthrough",
  },
  async (ctx) => {
    const j = await ensureJourney();
    ctx.assert.deepEqual(j.pageErrors, []);
    ctx.assert.deepEqual(j.consoleErrors, []);
    ctx.assert.deepEqual(j.failedAssets, []);

    const layout = await j.page.evaluate(() => ({
      scrollWidth: document.documentElement.scrollWidth,
      innerWidth: window.innerWidth,
      landmarksCount: ["world", "room", "status", "controls", "keys"].filter((id) =>
        Boolean(document.getElementById(id)),
      ).length,
    }));
    ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: j.navStatus, assetErrors: j.failedAssets });
    ctx.assertOracle("ORA-A11Y-MOBILE", {
      scrollWidth: layout.scrollWidth,
      innerWidth: layout.innerWidth,
      landmarksCount: layout.landmarksCount,
    });
  },
);
