import { acquireTarget, openBrowserSession, openWebSocket, signInLaunchpad } from "../harness/clients.mjs";
import { defineSuperCase, onSuiteCleanup } from "../harness/oracles.mjs";

let sharedTarget = null;
let baseBrowserSession = null;
let aliceAuth = null;
let journey = null;
let secondActor = null;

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
  aliceAuth = await signInLaunchpad(target);
  const context = await browser.newContext({
    ignoreHTTPSErrors: true,
    serviceWorkers: "block",
    viewport: { width: 1280, height: 800 },
    reducedMotion: "no-preference",
    permissions: ["clipboard-read", "clipboard-write"],
  });
  const eq = aliceAuth.cookie.indexOf("=");
  await context.addCookies([
    {
      name: aliceAuth.cookie.slice(0, eq),
      value: aliceAuth.cookie.slice(eq + 1),
      url: `${target.origin}/`,
      secure: target.origin.startsWith("https://"),
      httpOnly: true,
      sameSite: "Strict",
    },
  ]);

  const page = await context.newPage();
  page.setDefaultTimeout(25000);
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

  journey = {
    target,
    auth: aliceAuth,
    context,
    page,
    navStatus,
    pageErrors,
    consoleErrors,
    failedAssets,
    wsSent,
    wsRecv,
    banners: [],
    seenIrisLabels: new Set(),
    greatDistanceWarnCount: 0,
  };
  return journey;
}

onSuiteCleanup(async () => {
  secondActor?.ws?.close(1000, "cleanup");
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

async function closePanel(page) {
  const dialog = page.locator("#panel");
  if (await dialog.isVisible()) {
    await page.locator("#exit").click();
    await dialog.waitFor({ state: "hidden" });
  }
}

async function waitForFreightMsg(j, startIdx, timeoutMs = 6000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    for (let i = startIdx; i < j.wsRecv.length; i += 1) {
      if (j.wsRecv[i].type === "freight") return j.wsRecv[i];
    }
    await j.page.waitForTimeout(40);
  }
  return null;
}

async function waitForAck(j, startIdx, timeoutMs = 6000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    for (let i = startIdx; i < j.wsRecv.length; i += 1) {
      if (j.wsRecv[i].type === "ack") return j.wsRecv[i];
    }
    await j.page.waitForTimeout(40);
  }
  return null;
}

async function stepPoints(ws, from, to, startN, opts = {}) {
  const totalDist = Math.hypot(to.x - from.x, to.y - from.y);
  const segments = Math.max(1, Math.ceil(totalDist / 80));
  const points = [];
  let n = startN;
  for (let i = 1; i <= segments; i += 1) {
    n += 1;
    points.push({
      x: from.x + ((to.x - from.x) * i) / segments,
      y: from.y + ((to.y - from.y) * i) / segments,
      n,
      ms: 350,
    });
  }
  // Wait long enough for server speed budget (400 px/s) to cover the path.
  const waitMs = Math.max(300, Math.ceil((totalDist / 380) * 1000) + 120);
  await new Promise((r) => setTimeout(r, waitMs));
  ws.sendJson({
    type: "pose",
    name: opts.name || "Courier",
    scaleClass: opts.scaleClass || "medium",
    points,
  });
  const targetN = n;
  return ws.nextJson((m) => m.type === "recover" || (m.type === "ack" && m.n >= targetN), 10000);
}

defineSuperCase(
  {
    id: "T4-WT-01",
    feature: "A4-T01",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO"],
    title: "Visitor navigates from Reception through Backroom NW corridor past y=220 passage into (0,0) Warehouse",
  },
  async (ctx) => {
    const j = await ensureJourney();
    const startPos = await getPos(j.page);
    // Reception -> Hall (east past closed y=2640 wall) -> Atrium -> Arcade -> Backroom doorway -> NW corridor -> north passage (y=220, |x|<=60) -> (0,0).
    await walkAxis(j.page, "y", 3200);
    await walkAxis(j.page, "x", 920);
    await walkAxis(j.page, "y", 2240);
    await walkAxis(j.page, "x", -795);
    await walkAxis(j.page, "y", 1310);
    await walkAxis(j.page, "x", -10);
    await walkAxis(j.page, "y", 10);

    const pos = await getPos(j.page);
    ctx.assert.equal(pos.room, "Warehouse");
    ctx.assert.equal(pos.y <= 220, true);
    ctx.assert.equal(Math.abs(pos.x) <= 60, true);

    const crossedPassage = j.wsSent.some(
      (m) => m.type === "pose" && Array.isArray(m.points) && m.points.some((q) => Math.abs(q.x) <= 60 && q.y < 1100 && q.y > 220),
    );
    ctx.assert.equal(crossedPassage, true);
    ctx.assertOracle("ORA-FLOORPLAN-TOPO", { movedNorth: true, screenYBefore: startPos.y, screenYAfter: pos.y });
  },
);

defineSuperCase(
  {
    id: "T4-WT-02",
    feature: "A4-T03",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Single Action press on uninitialized (0,0) oval walk-in tube is completely inert",
  },
  async (ctx) => {
    const j = await ensureJourney();
    await j.page.locator("#hint").filter({ hasText: "Tube" }).waitFor({ state: "visible" });
    await j.page.keyboard.press("x");
    await j.page.waitForTimeout(250);
    const panelVisible = await j.page.locator("#panel").isVisible();
    ctx.assert.equal(panelVisible, false);
    ctx.assertOracle("ORA-WAREHOUSE-TUBE", { uninitSingleAction: true, singleActionInertOnUninit: !panelVisible });
  },
);

defineSuperCase(
  {
    id: "T4-WT-03",
    feature: "A4-T03",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE", "ORA-FLOORPLAN-TOPO"],
    title: "Opening SE vector map pillar at (0,0) emits exact uppercase INITIALIZED once",
  },
  async (ctx) => {
    const j = await ensureJourney();
    await walkAxis(j.page, "x", 108);
    await walkAxis(j.page, "y", 34);
    await j.page.locator("#hint").filter({ hasText: "Map" }).waitFor({ state: "visible" });

    const freightStart = j.wsRecv.length;
    await j.page.keyboard.press("x");
    await j.page.locator("#panel[open] .freight").waitFor({ state: "visible" });

    const map = j.page.locator("#panel .freight");
    const mapAtOrigin = {
      heading: await j.page.locator("#title").textContent(),
      x: await map.getByLabel("X", { exact: true }).inputValue(),
      y: await map.getByLabel("Y", { exact: true }).inputValue(),
      searchVisible: await map.getByRole("searchbox", { name: "Find" }).isVisible(),
      canvasVisible: await map.getByLabel("Cabinet and visitor positions").isVisible(),
    };
    const receipt = await waitForFreightMsg(j, freightStart);
    ctx.assert.ok(receipt, "Expected server freight receipt on first pillar open");
    ctx.assert.equal(receipt.greeting, "INITIALIZED");

    const status = (await j.page.locator('.freight [role="status"]').textContent())?.trim() || "";
    ctx.assert.equal(status, "INITIALIZED");
    j.banners.push(status);

    // The Map heading is a coordinate pair; the Iris label belongs
    // to an actual stop row. Temporarily bookmark the origin to read it.
    const bookmark = map.getByRole("button", { name: "Bookmark", exact: true });
    ctx.assert.equal((await bookmark.textContent())?.trim(), "☆");
    await bookmark.click();
    const row = map.locator("nav").getByRole("button", { name: "★ 0. 0.", exact: true });
    await row.waitFor({ state: "visible" });
    const irisLabel = (await row.textContent()).trim().replace(/^★\s+/, "");
    j.seenIrisLabels.add(irisLabel);
    await bookmark.click();
    ctx.assert.equal((await bookmark.textContent())?.trim(), "☆");
    ctx.assertOracle("ORA-WAREHOUSE-TUBE", { banner: status, mapAtOrigin, irisLabel });
    ctx.assertOracle("ORA-FLOORPLAN-TOPO", { irisLabels: [...j.seenIrisLabels] });
  },
);

defineSuperCase(
  {
    id: "T4-WT-04",
    feature: "A4-T04",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Vector map supports Find search, Copy coordinate feedback (COPIED), and Bookmark toggle (☆ -> ★)",
  },
  async (ctx) => {
    const j = await ensureJourney();
    const map = j.page.locator("#panel .freight");
    await map.getByLabel("Find").fill("Rally");
    await map.locator("nav button").filter({ hasText: "Rally" }).first().click();
    ctx.assert.equal((await map.getByRole("status").textContent())?.trim(), "Rally");

    const x = await map.getByLabel("X", { exact: true }).inputValue();
    const y = await map.getByLabel("Y", { exact: true }).inputValue();
    const coordinate = `${x},${y}`;
    const copyBtn = map.getByRole("button", { name: "Copy", exact: true });
    await copyBtn.click();
    await j.page.waitForFunction((expected) => {
      const status = document.querySelector('.freight [role="status"]')?.textContent?.trim();
      return status === "COPIED" || status === expected;
    }, coordinate);
    const copyText = (await map.getByRole("status").textContent())?.trim();
    ctx.assert.equal(copyText === "COPIED" || copyText === coordinate, true);
    if (copyText === "COPIED") {
      ctx.assert.equal(await j.page.evaluate(() => navigator.clipboard.readText()), coordinate);
    }
    const bookmarkBtn = map.getByRole("button", { name: "Bookmark", exact: true });
    ctx.assert.equal((await bookmarkBtn.textContent())?.trim(), "☆");
    await bookmarkBtn.click();
    ctx.assert.equal((await bookmarkBtn.textContent())?.trim(), "★");
    const address = (await map.getByRole("status").textContent())?.trim();
    ctx.assert.ok(address, "A bookmark reports the selected address");
    await map.getByRole("searchbox", { name: "Find" }).fill("");
    const bookmarkRow = map.locator("nav").getByRole("button", { name: `★ ${address}`, exact: true });
    await bookmarkRow.waitFor({ state: "visible" });
    ctx.assertOracle("ORA-WAREHOUSE-TUBE", { viewportEntities: await map.locator("nav button").count() });
  },
);

defineSuperCase(
  {
    id: "T4-WT-05",
    feature: "A4-T03",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Reopening the initialized (0,0) pillar shows exact uppercase WELCOME instead of INITIALIZED",
  },
  async (ctx) => {
    const j = await ensureJourney();
    await closePanel(j.page);
    const freightStart = j.wsRecv.length;
    await j.page.keyboard.press("x");
    await j.page.locator("#panel[open] .freight").waitFor({ state: "visible" });

    const receipt = await waitForFreightMsg(j, freightStart);
    ctx.assert.ok(receipt, "Expected freight receipt on repeat visit");
    ctx.assert.equal(receipt.greeting, "WELCOME");

    const status = (await j.page.locator('.freight [role="status"]').textContent())?.trim() || "";
    ctx.assert.equal(status, "WELCOME");
    j.banners.push(status);

    ctx.assertOracle("ORA-WAREHOUSE-TUBE", { bannerSequence: j.banners });
  },
);

defineSuperCase(
  {
    id: "T4-WT-06",
    feature: "A4-T09",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Negative coordinates (-1, 0) and missing iris cell (3, 3) return NOT FOUND",
  },
  async (ctx) => {
    const j = await ensureJourney();
    const map = j.page.locator("#panel .freight");
    for (const [cx, cy] of [
      [-1, 0],
      [3, 3],
    ]) {
      await map.getByLabel("X", { exact: true }).fill(String(cx));
      await map.getByLabel("Y", { exact: true }).fill(String(cy));
      await map.getByRole("button", { name: "Go", exact: true }).click();
      const resp = (await map.getByRole("status").textContent())?.trim() || "";
      ctx.assert.equal(resp, "NOT FOUND");
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", { negativeOrMissingCoord: true, responseText: resp });
    }
  },
);

defineSuperCase(
  {
    id: "T4-WT-07",
    feature: "A4-T09",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "First entry of 150 / 0 shows compact 2-digit boxes and Great distance. warning with OK and Cancel",
  },
  async (ctx) => {
    const j = await ensureJourney();
    const map = j.page.locator("#panel .freight");
    const boxWidth = await map.getByLabel("X", { exact: true }).evaluate((el) => el.getBoundingClientRect().width);
    ctx.assert.equal(boxWidth > 0 && boxWidth <= 64, true);

    const tripsBefore = j.wsSent.filter((m) => m.type === "trip").length;
    await map.getByLabel("X", { exact: true }).fill("150");
    await map.getByLabel("Y", { exact: true }).fill("0");
    await map.getByRole("button", { name: "Go", exact: true }).click();

    const warn = map.locator("aside");
    await warn.waitFor({ state: "visible" });
    j.greatDistanceWarnCount += 1;
    ctx.assert.match((await warn.textContent()) || "", /Great distance\./);
    ctx.assert.equal(await warn.getByRole("button", { name: "OK", exact: true }).isVisible(), true);
    ctx.assert.equal(await warn.getByRole("button", { name: "Cancel", exact: true }).isVisible(), true);
    ctx.assert.equal(j.wsSent.filter((m) => m.type === "trip").length, tripsBefore);

    await warn.getByRole("button", { name: "Cancel", exact: true }).click();
    await warn.waitFor({ state: "hidden" });
  },
);

defineSuperCase(
  {
    id: "T4-WT-08",
    feature: "A4-T09",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Repeat entry of 150 / 0 suppresses warning, flashes Alrighty, and starts Go autopilot",
  },
  async (ctx) => {
    const j = await ensureJourney();
    // Move slightly farther SE around the pillar so approach walk gives deterministic time to observe Alrighty & cancel autopilot.
    await closePanel(j.page);
    await walkAxis(j.page, "x", 162);
    await walkAxis(j.page, "y", 95);
    await j.page.locator("#hint").filter({ hasText: "Map" }).waitFor({ state: "visible" });
    await j.page.keyboard.press("x");

    const map = j.page.locator("#panel .freight");
    await map.waitFor({ state: "visible" });
    const tripStartIdx = j.wsSent.length;
    await map.getByLabel("X", { exact: true }).fill("150");
    await map.getByLabel("Y", { exact: true }).fill("0");
    await map.getByRole("button", { name: "Go", exact: true }).click();

    await j.page.locator("#panel").waitFor({ state: "hidden" });
    if (await map.locator("aside").isVisible()) j.greatDistanceWarnCount += 1;
    await j.page.locator("#hint").filter({ hasText: /Alrighty/ }).waitFor({ state: "visible", timeout: 4000 });
    const hintText = (await j.page.locator("#hint").textContent()) || "";
    ctx.assert.match(hintText, /Alrighty/);

    const startedTrip = j.wsSent.slice(tripStartIdx).find((m) => m.type === "trip" && m.phase === "start");
    ctx.assert.ok(startedTrip, "Expected autopilot trip start packet");

    ctx.assertOracle("ORA-WAREHOUSE-TUBE", {
      repeatGreatDistance: true,
      responseText: hintText,
      greatDistanceWarnCount: j.greatDistanceWarnCount,
    });
  },
);

defineSuperCase(
  {
    id: "T4-WT-09",
    feature: "A4-T06",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Holding opposite direction cancels Go autopilot cleanly before tube suction begins",
  },
  async (ctx) => {
    const j = await ensureJourney();
    const cancelStart = j.wsSent.length;
    await j.page.keyboard.down("ArrowRight");
    await j.page.waitForTimeout(300);
    await j.page.keyboard.up("ArrowRight");
    await j.page.waitForTimeout(250);

    const cancelPacket = j.wsSent.slice(cancelStart).find((m) => m.type === "trip" && m.phase === "cancel");
    const pos = await getPos(j.page);
    ctx.assert.ok(cancelPacket, "Expected autopilot cancel trip packet after holding ArrowRight");
    ctx.assert.equal(pos.x < 1000, true);
    ctx.assertOracle("ORA-WAREHOUSE-TUBE", { autopilotCancelled: Boolean(cancelPacket) && pos.x < 1000 });
  },
);

defineSuperCase(
  {
    id: "T4-WT-10",
    feature: "A4-T07",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE", "ORA-FLOORPLAN-TOPO"],
    title: "Unobstructed Go ride travels across warehouse to Arcade Siberia iris 150. 0.",
  },
  async (ctx) => {
    const j = await ensureJourney();
    await walkAxis(j.page, "x", 162);
    await walkAxis(j.page, "y", 34);
    await walkAxis(j.page, "x", 108);
    await j.page.locator("#hint").filter({ hasText: "Map" }).waitFor({ state: "visible" });
    await j.page.keyboard.press("x");

    const map = j.page.locator("#panel .freight");
    await map.waitFor({ state: "visible" });
    await map.getByLabel("X", { exact: true }).fill("150");
    await map.getByLabel("Y", { exact: true }).fill("0");
    await map.getByRole("button", { name: "Go", exact: true }).click();
    await j.page.locator("#panel").waitFor({ state: "hidden" });

    // Confirm real intermediate horizontal flight position before arrival.
    await j.page.waitForFunction(() => Number(document.querySelector("#world")?.dataset.x) > 15000, null, {
      timeout: 12000,
    });
    const mid = await getPos(j.page);
    ctx.assert.equal(mid.x > 0 && mid.x < 150 * 2176, true);

    await j.page.locator("#hint").filter({ hasText: "150. 0." }).waitFor({ state: "visible", timeout: 15000 });
    const arrived = await getPos(j.page);
    ctx.assert.equal(arrived.x, 150 * 2176);
    ctx.assert.equal(arrived.y, 0);
    const arrivedIris = arrived.hint.match(/\d+\. \d+\./)?.[0] || "";
    if (arrivedIris) j.seenIrisLabels.add(arrivedIris);

    ctx.assertOracle("ORA-FLOORPLAN-TOPO", { irisLabels: [...j.seenIrisLabels] });
    ctx.assertOracle("ORA-WAREHOUSE-TUBE", { irisLabel: arrivedIris });
  },
);

defineSuperCase(
  {
    id: "T4-WT-11",
    feature: "A4-T09",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Server issues verified warehouse_cartographer, tube_commuter, and siberia_pioneer achievements",
  },
  async (ctx) => {
    const j = await ensureJourney();
    // Wait for finish receipt ack from server.
    await waitForAck(j, Math.max(0, j.wsRecv.length - 10), 4000);
    const welcome = j.wsRecv.find((m) => m.type === "welcome");
    const actorId = welcome?.player?.id;
    ctx.assert.match(actorId, /^u-[a-f0-9]{32}$/);

    // Query achievements via a fresh authenticated WS bound to Alice's profile?
    // Wait: opening a second WS on official-v1 closes the first with 4001; read via second temp socket
    // after closing page later would interrupt reload, so send achievements-list on an isolated check
    // OR check server-issued achievements cleanly using Alice's separate WS session right after saving stop.
    // Let's keep journey page alive for T4-WT-12..13 and perform the WS achievements check cleanly in T4-WT-11
    // by opening Alice's socket ONLY after checking? No, better: reload reconnects seamlessly after WS close!
    const aliceWs = await openWebSocket(j.target, "/api/super/world", { cookie: j.auth.cookie });
    try {
      aliceWs.sendJson({ type: "hi", registry: 1, key: "00000000-0000-4000-8000-000000000001", expected: actorId });
      await aliceWs.nextJson("welcome");
      aliceWs.sendJson({ type: "achievements-list" });
      const achMsg = await aliceWs.nextJson("achievements");
      const ids = new Set((achMsg.items || []).map((a) => a.id));
      ctx.assert.equal(ids.has("warehouse_cartographer"), true);
      ctx.assert.equal(ids.has("tube_commuter"), true);
      ctx.assert.equal(ids.has("siberia_pioneer"), true);
    } finally {
      aliceWs.close(1000, "done");
    }

    // Reopen page so Alice continues cleanly at 150. 0. from her persisted anchor.
    await j.page.reload({ waitUntil: "domcontentloaded" });
    await j.page.locator("#status").filter({ hasText: /Online · \d+/ }).waitFor({ state: "visible", timeout: 20000 });
    await j.page.waitForFunction(() => Number(document.querySelector("#world")?.dataset.x) === 150 * 2176, null, {
      timeout: 15000,
    });
  },
);

defineSuperCase(
  {
    id: "T4-WT-12",
    feature: "A4-T08",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Return iris 150. 0. denies unvisited walk-in (4,0) and returns player to registered 0,0",
  },
  async (ctx) => {
    const j = await ensureJourney();
    await j.page.locator("#hint").filter({ hasText: "150. 0." }).waitFor({ state: "visible" });
    await j.page.keyboard.press("x");

    const map = j.page.locator("#panel .freight");
    await map.waitFor({ state: "visible" });

    // Attempt unvisited walk-in (4, 0) -> strictly NOT FOUND.
    await map.getByLabel("X", { exact: true }).fill("4");
    await map.getByLabel("Y", { exact: true }).fill("0");
    await map.getByRole("button", { name: "Go", exact: true }).click();
    const deniedText = (await map.getByRole("status").textContent())?.trim() || "";
    ctx.assert.equal(deniedText, "NOT FOUND");
    ctx.assertOracle("ORA-WAREHOUSE-TUBE", { returningToUnvisitedWalkin: true, returnAllowed: !/not found/i.test(deniedText) });

    const nav = map.locator("nav");
    ctx.assert.equal(await nav.locator("button").count(), 1);
    // A registered walk-in on this return list uses comma notation,
    // unlike the dotted Iris we physically entered above.
    await nav.getByRole("button", { name: "↩ 0,0", exact: true }).click();
    ctx.assert.equal(await map.getByLabel("X", { exact: true }).inputValue(), "0");
    ctx.assert.equal(await map.getByLabel("Y", { exact: true }).inputValue(), "0");
    await map.getByRole("button", { name: "Go", exact: true }).click();

    await j.page.waitForFunction(() => {
      const position = document.querySelector("#world")?.dataset;
      const hint = document.querySelector("#hint")?.textContent;
      return position?.x === "0" && position?.y === "0" && hint?.includes("Tube");
    }, null, { timeout: 15000 });
    const home = await getPos(j.page);
    ctx.assert.equal(home.x, 0);
    ctx.assert.equal(home.y, 0);
  },
);

defineSuperCase(
  {
    id: "T4-WT-13",
    feature: "A4-T04",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE", "ORA-WORLD-AUTH"],
    title: "Reload at (0,0) persists registered stop (WELCOME) and already-warned Siberia preference",
  },
  async (ctx) => {
    const j = await ensureJourney();
    await j.page.waitForTimeout(400);
    await j.page.reload({ waitUntil: "domcontentloaded" });
    await j.page.locator("#status").filter({ hasText: /Online · \d+/ }).waitFor({ state: "visible", timeout: 20000 });

    await walkAxis(j.page, "x", 108);
    await walkAxis(j.page, "y", 34);
    await j.page.locator("#hint").filter({ hasText: "Map" }).waitFor({ state: "visible" });
    const freightStart = j.wsRecv.length;
    await j.page.keyboard.press("x");
    const map = j.page.locator("#panel .freight");
    await map.waitFor({ state: "visible" });
    const receipt = await waitForFreightMsg(j, freightStart);
    ctx.assert.equal(receipt.greeting, "WELCOME");
    ctx.assert.equal((await map.getByRole("status").textContent())?.trim(), "WELCOME");
    ctx.assert.equal(receipt.data?.warned, true);

    ctx.assertOracle("ORA-WAREHOUSE-TUBE", { banner: receipt.greeting });
    ctx.assertOracle("ORA-WORLD-AUTH", {
      reconnected: true,
      restoredState: { warned: receipt.data?.warned, greeting: receipt.greeting },
      expectedState: { warned: true, greeting: "WELCOME" },
    });
    await closePanel(j.page);
  },
);

defineSuperCase(
  {
    id: "T4-WT-14",
    feature: "A4-T03",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Second walk-in (4,0) emits REGISTERED once and WELCOME on repeat via real WS freight + trip",
  },
  async (ctx) => {
    const target = await ensureTarget();
    const bobAuth = await signInLaunchpad(target);
    const bobWs = await openWebSocket(target, "/api/super/world", { cookie: bobAuth.cookie });
    secondActor = { auth: bobAuth, ws: bobWs, scaleClass: "large" };

    bobWs.sendJson({
      type: "hi",
      batch: 1,
      registry: 1,
      key: "00000000-0000-4000-8000-000000000002",
      name: "BobLarge",
      scaleClass: "large",
    });
    const welcome = await bobWs.nextJson("welcome");
    // Drain the initial join ack emitted immediately after welcome.
    await bobWs.nextJson((m) => m.type === "ack" && m.n === welcome.n);
    const bobId = welcome.player.id;
    let n = welcome.n;
    secondActor.id = bobId;

    // Walk Bob from Reception (-550,2950) east past closed y=2640 wall -> Arcade (-764,1310) -> Backroom (-10,1310) -> Warehouse (0,0).
    const preBreakroom = [
      { x: -550, y: 2950 },
      { x: -550, y: 3200 },
      { x: 920, y: 3200 },
      { x: 920, y: 2240 },
      { x: -764, y: 2240 },
      { x: -764, y: 1310 },
    ];
    for (let i = 1; i < preBreakroom.length; i += 1) {
      const ack = await stepPoints(bobWs, preBreakroom[i - 1], preBreakroom[i], n, { name: "BobLarge", scaleClass: "large" });
      ctx.assert.equal(ack.type, "ack", `Expected ack on leg ${i}, got ${JSON.stringify(ack)}`);
      n = ack.n;
    }
    let postPos = preBreakroom[preBreakroom.length - 1];
    // stepAutoClose() (atmosphere.mjs:1101) may have closed the breakroom shutter after T4-WT-01 passed through.
    if (welcome.state?.breakroom?.value === true) {
      const doorApproach = { x: -110, y: 1310 };
      const approachAck = await stepPoints(bobWs, postPos, doorApproach, n, { name: "BobLarge", scaleClass: "large" });
      ctx.assert.equal(approachAck.type, "ack", `Expected ack approaching breakroom door, got ${JSON.stringify(approachAck)}`);
      n = approachAck.n;
      postPos = doorApproach;
      bobWs.sendJson({ type: "edit", key: "breakroom", rev: welcome.state.breakroom.rev ?? 0, value: false });
      const openAck = await bobWs.nextJson((m) => m.type === "edit" && m.key === "breakroom");
      ctx.assert.equal(openAck.error, undefined, `Failed to open breakroom shutter: ${openAck.error}`);
    }
    const postBreakroom = [postPos, { x: -10, y: 1310 }, { x: 0, y: 0 }];
    for (let i = 1; i < postBreakroom.length; i += 1) {
      const ack = await stepPoints(bobWs, postBreakroom[i - 1], postBreakroom[i], n, { name: "BobLarge", scaleClass: "large" });
      ctx.assert.equal(ack.type, "ack", `Expected ack on post-door leg ${i}, got ${JSON.stringify(ack)}`);
      n = ack.n;
    }

    // First pillar open at (0,0) -> INITIALIZED.
    bobWs.sendJson({ type: "freight", actor: bobId, point: { x: 0, y: 0 }, request: 1 });
    const f0 = await bobWs.nextJson("freight");
    ctx.assert.equal(f0.greeting, "INITIALIZED");

    // Trip from (0,0) to second walk-in (4,0) with real >= 3800ms duration.
    bobWs.sendJson({ type: "trip", phase: "start", source: { x: 0, y: 0 }, target: { x: 4, y: 0 }, returning: false });
    const startAck = await bobWs.nextJson("ack");
    ctx.assert.equal(startAck.type, "ack");
    await new Promise((r) => setTimeout(r, 4000));
    bobWs.sendJson({ type: "trip", phase: "finish", source: { x: 0, y: 0 }, target: { x: 4, y: 0 }, returning: false });
    const finAck = await bobWs.nextJson("ack");
    ctx.assert.equal(finAck.x, 4 * 2176 - 112);
    ctx.assert.equal(finAck.y, 0);

    // Move onto walk-in pillar area at (4,0) and register -> REGISTERED once, WELCOME second time.
    bobWs.sendJson({ type: "freight", actor: bobId, point: { x: 4, y: 0 }, request: 2 });
    const f4First = await bobWs.nextJson("freight");
    ctx.assert.equal(f4First.greeting, "REGISTERED");

    bobWs.sendJson({ type: "freight", actor: bobId, point: { x: 4, y: 0 }, request: 3 });
    const f4Second = await bobWs.nextJson("freight");
    ctx.assert.equal(f4Second.greeting, "WELCOME");

    secondActor.n = finAck.n;
    ctx.assertOracle("ORA-WAREHOUSE-TUBE", {
      bannerSequence: [f0.greeting, f4First.greeting, f4Second.greeting],
    });
  },
);

defineSuperCase(
  {
    id: "T4-WT-15",
    feature: "A4-T07",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Early trip finish (<3800ms) triggers recover; valid cancelled trip keeps origin intact",
  },
  async (ctx) => {
    ctx.assert.ok(secondActor?.ws, "Second WS actor must be initialized");
    const ws = secondActor.ws;

    // Start returning trip from (4,0) to (0,0) and attempt premature finish after 200ms.
    ws.sendJson({ type: "trip", phase: "start", source: { x: 4, y: 0 }, target: { x: 0, y: 0 }, returning: true });
    await ws.nextJson("ack");
    await new Promise((r) => setTimeout(r, 200));
    ws.sendJson({ type: "trip", phase: "finish", source: { x: 4, y: 0 }, target: { x: 0, y: 0 }, returning: true });
    const rec = await ws.nextJson("recover");
    ctx.assert.equal(rec.x, 4 * 2176 - 112);
    ctx.assert.equal(rec.y, 0);

    // Start another trip and cleanly cancel it.
    ws.sendJson({ type: "trip", phase: "start", source: { x: 4, y: 0 }, target: { x: 0, y: 0 }, returning: true });
    await ws.nextJson("ack");
    await new Promise((r) => setTimeout(r, 250));
    ws.sendJson({ type: "trip", phase: "cancel", source: { x: 4, y: 0 }, target: { x: 0, y: 0 }, returning: true });
    const cancelAck = await ws.nextJson("ack");
    ctx.assert.equal(cancelAck.x, 4 * 2176 - 112);
    ctx.assert.equal(cancelAck.y, 0);

    ctx.assertOracle("ORA-WAREHOUSE-TUBE", {
      autopilotCancelled: cancelAck.type === "ack" && cancelAck.x === 4 * 2176 - 112 && cancelAck.y === 0,
    });
  },
);

defineSuperCase(
  {
    id: "T4-WT-16",
    feature: "A4-A06",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Large avatar scaleClass persists through completed >=3800ms return trip and WS broadcast",
  },
  async (ctx) => {
    ctx.assert.ok(secondActor?.ws, "Second WS actor must be initialized");
    const j = await ensureJourney();
    const ws = secondActor.ws;
    const poseStart = j.wsRecv.length;

    // Broadcast pose as large avatar then ride back to (0,0) and confirm Alice sees scaleClass='large'.
    ws.sendJson({ type: "pose", name: "BobLarge", scaleClass: "large", points: [] });
    await ws.nextJson("ack");

    ws.sendJson({ type: "trip", phase: "start", source: { x: 4, y: 0 }, target: { x: 0, y: 0 }, returning: true });
    await ws.nextJson("ack");
    await new Promise((r) => setTimeout(r, 4000));
    ws.sendJson({ type: "trip", phase: "finish", source: { x: 4, y: 0 }, target: { x: 0, y: 0 }, returning: true });
    const finAck = await ws.nextJson("ack");
    ctx.assert.equal(finAck.x, 0);
    ctx.assert.equal(finAck.y, 0);

    const deadline = Date.now() + 6000;
    let seenBob = null;
    while (Date.now() < deadline && !seenBob) {
      for (let i = poseStart; i < j.wsRecv.length; i += 1) {
        const m = j.wsRecv[i];
        if (m.type === "pose" && m.player?.id === secondActor.id && m.player?.scaleClass === "large") {
          seenBob = m.player;
        } else if (m.type === "poses" && Array.isArray(m.players)) {
          const hit = m.players.find((p) => p.id === secondActor.id && p.scaleClass === "large");
          if (hit) seenBob = hit;
        }
      }
      if (!seenBob) await j.page.waitForTimeout(40);
    }
    ctx.assert.ok(seenBob, "Alice must observe BobLarge with scaleClass='large'");
    ctx.assert.equal(seenBob.scaleClass, "large");
  },
);

defineSuperCase(
  {
    id: "T4-WT-17",
    feature: "A4-T01",
    tier: 4,
    milestone: "m4",
    oracle: ["ORA-FLOORPLAN-TOPO", "ORA-LIVE-DEPLOY"],
    title: "Warehouse, tubes, and Siberia walkthrough finishes with zero errors and valid X. Y. dot labels",
  },
  async (ctx) => {
    const j = await ensureJourney();
    ctx.assert.deepEqual(j.pageErrors, []);
    ctx.assert.deepEqual(j.consoleErrors, []);
    ctx.assert.deepEqual(j.failedAssets, []);
    ctx.assert.equal(j.seenIrisLabels.size >= 2, true);
    ctx.assertOracle("ORA-FLOORPLAN-TOPO", { irisLabels: [...j.seenIrisLabels] });
    ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: j.navStatus, assetErrors: j.failedAssets });
  },
);
