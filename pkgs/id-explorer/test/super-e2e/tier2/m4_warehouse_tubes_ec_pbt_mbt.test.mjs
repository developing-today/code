import {
  acquireTarget,
  openBrowserSession,
  openWebSocket,
  signInLaunchpad,
} from "../harness/clients.mjs";
import { createSeededRng } from "../harness/env.mjs";
import { defineSuperCase, onSuiteCleanup } from "../harness/oracles.mjs";

const SPEED_PX_PER_SEC = 390;
const W = 2176;
const H = 1792;

let targetPromise = null;
let sharedBrowserPromise = null;
let poolAuthsPromise = null;

function getTarget() {
  if (!targetPromise) targetPromise = acquireTarget();
  return targetPromise;
}

async function getSharedBrowser() {
  if (!sharedBrowserPromise) {
    const target = await getTarget();
    sharedBrowserPromise = openBrowserSession(target, {
      viewport: { width: 1280, height: 800 },
    permissions: options.permissions ?? [],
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
    name: opts.name || "m4-wh",
    batch: 0,
    syncState: 1,
    registry: opts.registry === false ? 0 : 1,
    ...(opts.scaleClass ? { scaleClass: opts.scaleClass } : {}),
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

async function walkToWarehouseOrigin(client, endX = 0, endY = 0) {
  for (const [wx, wy] of [
    [-550, 3200],
    [920, 3200],
    [920, 2240],
    [-650, 2240],
    [-650, 1310],
    [0, 1310],
    [0, 240],
    [0, 0],
    ...(endX !== 0 || endY !== 0 ? [[endX, endY]] : []),
  ]) {
    await stepTo(client, wx, wy);
  }
}

async function closeClient(client) {
  client.ws.close(1000, "done");
  await client.ws.waitForClose(5000);
}

async function sendFreight(client, payload, reqId = 1) {
  client.ws.sendJson({
    type: "freight",
    actor: payload.actor ?? client.welcome.player.id,
    request: reqId,
    point: payload.point,
    ...(payload.target !== undefined ? { target: payload.target } : {}),
  });
  return client.ws.nextJson((m) => m.type === "freight" && m.request === reqId, 8000);
}

// Pre-walk all needed distinct Warehouse origin accounts concurrently in ~12 seconds total!
async function getPool() {
  if (!poolAuthsPromise) {
    poolAuthsPromise = (async () => {
      const target = await getTarget();
      const specs = [
        ["shared", 0, 0],
        ["mbtUi", 0, 0],
        ["mbtWs", 0, 0],
        ["ec2Ui", 0, 0],
        ["ec3Ui", 0, 0],
        ["siberia", 0, 0],
        ["early", 0, 0],
        ["forge", 0, 0],
        ["retIris", 0, 0],
        ["cancel", 0, 0],
        ["goHold", 160, 73],
        ["goJiggle", 160, 73],
        ["bigScale", 0, 0],
        ["pbt8Map", 114, 105],
      ];
      const auths = await Promise.all(specs.map(() => signInLaunchpad(target)));
      const clients = await Promise.all(
        auths.map((a, idx) => connectClient({ cookie: a.cookie, name: `wh-${specs[idx][0]}` })),
      );
      await Promise.all(clients.map((c, idx) => walkToWarehouseOrigin(c, specs[idx][1], specs[idx][2])));
      await Promise.all(clients.map((c) => closeClient(c)));
      return Object.fromEntries(specs.map(([name], idx) => [name, auths[idx]]));
    })();
  }
  return poolAuthsPromise;
}

async function openBrowserAt(auth, options = {}) {
  const target = await getTarget();
  const shared = await getSharedBrowser();
  const context = await shared.browser.newContext({
    ignoreHTTPSErrors: true,
    serviceWorkers: "block",
    viewport: { width: 1280, height: 800 },
  });
  const eq = auth.cookie.indexOf("=");
  await context.addCookies([
    {
      name: auth.cookie.slice(0, eq),
      value: auth.cookie.slice(eq + 1),
      url: target.origin + "/",
      secure: target.origin.startsWith("https://"),
      httpOnly: true,
      sameSite: "Strict",
    },
  ]);
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  await page.goto(target.origin + "/try/super/", { waitUntil: "domcontentloaded" });
  await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
  await page.locator("#world").focus();
  await sleep(250);
  return { context, page };
}

defineSuperCase(
  {
    id: "M4-WH-01",
    feature: "A4-T03",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "freight without registry:1 in hi is rejected even while standing at (0,0)",
  },
  async (ctx) => {
    const { shared } = await getPool();
    const client = await connectClient({ cookie: shared.cookie, name: "m4-wh-noreg", registry: false });
    try {
      const res = await sendFreight(client, { point: { x: 0, y: 0 } }, 1);
      ctx.assert.equal(res.error, "Move closer to the map");
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-02",
    feature: "A4-T02",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "freight >154px away from map/walk-in is rejected",
  },
  async (ctx) => {
    const far = await connectClient({ name: "m4-wh-far" });
    try {
      const resFar = await sendFreight(far, { point: { x: 0, y: 0 } }, 1);
      ctx.assert.equal(resFar.error, "Move closer to the map");
    } finally {
      await closeClient(far);
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-03",
    feature: "A4-T02",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "freight with spoofed actor ID is rejected even when standing at (0,0)",
  },
  async (ctx) => {
    const { shared } = await getPool();
    const client = await connectClient({ cookie: shared.cookie, name: "m4-wh-spoof" });
    try {
      const resSpoof = await sendFreight(
        client,
        { actor: "u-" + "f".repeat(32), point: { x: 0, y: 0 } },
        1,
      );
      ctx.assert.equal(resSpoof.error, "Move closer to the map");
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-04",
    feature: "A4-T09",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    edgeCases: ["EC-04"],
    title: "freight rejects non-entry coords (%4!==0), negative coords, overflow, and float coords",
  },
  async (ctx) => {
    const { shared } = await getPool();
    const client = await connectClient({ cookie: shared.cookie, name: "m4-wh-badpt" });
    try {
      for (const [i, pt] of [
        { x: 1, y: 0 },
        { x: -4, y: 0 },
        { x: 0, y: 2147483648 },
        { x: 1.5, y: 0 },
      ].entries()) {
        const res = await sendFreight(client, { point: pt }, i + 1);
        ctx.assert.equal(res.error, "Move closer to the map");
      }
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-05",
    feature: "A4-T09",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "freight rejects non-far target (<=100) and invalid district target (103,103)",
  },
  async (ctx) => {
    const { shared } = await getPool();
    const client = await connectClient({ cookie: shared.cookie, name: "m4-wh-badtgt" });
    try {
      const nearTarget = await sendFreight(client, { point: { x: 0, y: 0 }, target: { x: 50, y: 50 } }, 1);
      ctx.assert.equal(nearTarget.error, "Move closer to the map");
      const invalidDistrict = await sendFreight(
        client,
        { point: { x: 0, y: 0 }, target: { x: 103, y: 103 } },
        2,
      );
      ctx.assert.equal(invalidDistrict.error, "Move closer to the map");
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-06",
    feature: "A4-T03",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    edgeCases: ["EC-01"],
    mbtId: "MBT-01",
    title: "MBT-01 Playwright: single X inert when uninit, 3x spam unlocks INITIALIZED once, reload shows WELCOME",
  },
  async (ctx) => {
    const { mbtUi } = await getPool();
    const { context, page } = await openBrowserAt(mbtUi);
    try {
      await page.keyboard.press("x");
      await sleep(300);
      const panelOpenAfterSingleX = await page.evaluate(() => document.getElementById("panel").open);
      ctx.assert.equal(panelOpenAfterSingleX, false);

      await page.keyboard.press("x");
      await sleep(110);
      await page.keyboard.press("x");
      await sleep(110);
      await page.keyboard.press("x");
      await page.locator(".freight [role=status]").waitFor({ state: "visible", timeout: 8000 });
      const banner1 = ((await page.locator(".freight [role=status]").textContent()) || "").trim();
      ctx.assert.equal(banner1, "INITIALIZED");

      await page.reload({ waitUntil: "domcontentloaded" });
      await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
      await page.locator("#world").focus();
      await sleep(250);
      await page.keyboard.press("x");
      await page.locator(".freight [role=status]").waitFor({ state: "visible", timeout: 8000 });
      await sleep(350);
      const banner2 = ((await page.locator(".freight [role=status]").textContent()) || "").trim();
      ctx.assert.equal(banner2, "WELCOME");

      ctx.assertOracle("ORA-WAREHOUSE-TUBE", {
        uninitSingleAction: true,
        singleActionInertOnUninit: !panelOpenAfterSingleX,
        bannerSequence: [banner1, banner2],
      });
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-07",
    feature: "A4-T03",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    edgeCases: ["EC-02"],
    mbtId: "MBT-01",
    title: "MBT-01 WS: new walk-in emits INITIALIZED -> WELCOME -> REGISTERED -> WELCOME (landing at Iris 4*W-112)",
  },
  async (ctx) => {
    const { mbtWs } = await getPool();
    const client = await connectClient({ cookie: mbtWs.cookie, name: "m4-wh-seq" });
    try {
      const r1 = await sendFreight(client, { point: { x: 0, y: 0 } }, 1);
      ctx.assert.equal(r1.greeting, "INITIALIZED");

      const r2 = await sendFreight(client, { point: { x: 0, y: 0 } }, 2);
      ctx.assert.equal(r2.greeting, "WELCOME");

      client.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 4, y: 0 },
        returning: false,
      });
      await client.ws.nextJson("ack", 8000);
      await sleep(4000);
      client.ws.sendJson({
        type: "trip",
        phase: "finish",
        source: { x: 0, y: 0 },
        target: { x: 4, y: 0 },
        returning: false,
      });
      const arrived = await client.ws.nextJson("ack", 8000);
      // Outbound arrival at an entry tile lands on its Iris (-112px west of the walk-in tube).
      ctx.assert.equal(arrived.x, 4 * W - 112);
      ctx.assert.equal(arrived.y, 0);

      const r3 = await sendFreight(client, { point: { x: 4, y: 0 } }, 3);
      ctx.assert.equal(r3.greeting, "REGISTERED");
      const r4 = await sendFreight(client, { point: { x: 4, y: 0 } }, 4);
      ctx.assert.equal(r4.greeting, "WELCOME");

      ctx.assertOracle("ORA-WAREHOUSE-TUBE", {
        bannerSequence: [r1.greeting, r2.greeting, r3.greeting, r4.greeting],
      });
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-08",
    feature: "A4-T09",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    edgeCases: ["EC-04"],
    title: "Playwright Map rejects negative coords (-1,0) and (0,-1) with NOT FOUND",
  },
  async (ctx) => {
    const { ec2Ui } = await getPool();
    const pre = await connectClient({ cookie: ec2Ui.cookie, name: "m4-wh-ec2-pre" });
    await sendFreight(pre, { point: { x: 0, y: 0 } }, 1);
    await closeClient(pre);

    const { context, page } = await openBrowserAt(ec2Ui);
    try {
      await page.keyboard.press("x");
      await page.locator(".freight form").waitFor({ state: "visible", timeout: 8000 });
      for (const [xv, yv] of [["-1", "0"], ["0", "-1"], ["-5", "-5"]]) {
        await page.locator('.freight input[aria-label="X"]').fill(xv);
        await page.locator('.freight input[aria-label="Y"]').fill(yv);
        await page.locator('.freight form button:has-text("Go")').click();
        const statusText = ((await page.locator(".freight [role=status]").textContent()) || "").trim();
        ctx.assert.equal(statusText, "NOT FOUND");
        ctx.assertOracle("ORA-WAREHOUSE-TUBE", { negativeOrMissingCoord: true, responseText: statusText });
      }
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-09",
    feature: "A4-T09",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    edgeCases: ["EC-04"],
    title: "Playwright Map rejects non-numeric, float, missing (3,3), and overflow coords with NOT FOUND",
  },
  async (ctx) => {
    const { ec2Ui } = await getPool();
    const { context, page } = await openBrowserAt(ec2Ui);
    try {
      await page.keyboard.press("x");
      await page.locator(".freight form").waitFor({ state: "visible", timeout: 8000 });
      for (const [xv, yv] of [["abc", "0"], ["1.5", "0"], ["3", "3"], ["999999999999", "0"]]) {
        await page.locator('.freight input[aria-label="X"]').fill(xv);
        await page.locator('.freight input[aria-label="Y"]').fill(yv);
        await page.locator('.freight form button:has-text("Go")').click();
        const statusText = ((await page.locator(".freight [role=status]").textContent()) || "").trim();
        ctx.assert.equal(statusText, "NOT FOUND");
        ctx.assertOracle("ORA-WAREHOUSE-TUBE", { negativeOrMissingCoord: true, responseText: statusText });
      }
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-10",
    feature: "A4-T09",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    edgeCases: ["EC-05"],
    title: "Playwright Map shows 2-digit coord inputs and warns 'Great distance.' once before 'Alrighty'",
  },
  async (ctx) => {
    const { ec3Ui } = await getPool();
    const pre = await connectClient({ cookie: ec3Ui.cookie, name: "m4-wh-ec3-pre" });
    await sendFreight(pre, { point: { x: 0, y: 0 } }, 1);
    await closeClient(pre);

    const { context, page } = await openBrowserAt(ec3Ui);
    try {
      await page.keyboard.press("x");
      await page.locator(".freight form").waitFor({ state: "visible", timeout: 8000 });
      const xWidth = await page.locator('.freight input[aria-label="X"]').evaluate((el) => el.getBoundingClientRect().width);
      ctx.assert.equal(xWidth > 18 && xWidth < 60, true);

      await page.locator('.freight input[aria-label="X"]').fill("101");
      await page.locator('.freight input[aria-label="Y"]').fill("0");
      await page.locator('.freight form button:has-text("Go")').click();
      await page.locator(".freight aside").waitFor({ state: "visible", timeout: 5000 });
      const warnText = ((await page.locator(".freight aside").textContent()) || "").trim();
      ctx.assert.match(warnText, /Great distance\./);
      const warnCount = /Great distance\./.test(warnText) ? 1 : 0;

      await page.locator('.freight aside button:has-text("Cancel")').click();
      ctx.assert.equal(await page.locator(".freight aside").isHidden(), true);

      await page.locator('.freight input[aria-label="X"]').fill("102");
      await page.locator('.freight input[aria-label="Y"]').fill("0");
      await page.locator('.freight form button:has-text("Go")').click();
      await sleep(250);
      const hintText = ((await page.locator("#hint").textContent()) || "").trim();
      ctx.assert.match(hintText, /Alrighty/);

      ctx.assertOracle("ORA-WAREHOUSE-TUBE", {
        repeatGreatDistance: true,
        responseText: hintText,
        greatDistanceWarnCount: warnCount,
      });
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-11",
    feature: "A4-T09",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    edgeCases: ["EC-05"],
    title: "WS trip to >100 coords finishes after >=3800ms and grants siberia_pioneer & tube_commuter",
  },
  async (ctx) => {
    const { siberia } = await getPool();
    const client = await connectClient({ cookie: siberia.cookie, name: "m4-wh-siberia" });
    try {
      const r1 = await sendFreight(client, { point: { x: 0, y: 0 }, target: { x: 102, y: 0 } }, 1);
      ctx.assert.equal(r1.warning, true);
      const r2 = await sendFreight(client, { point: { x: 0, y: 0 }, target: { x: 102, y: 0 } }, 2);
      ctx.assert.equal(r2.warning, false);

      client.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 102, y: 0 },
        returning: false,
      });
      await client.ws.nextJson("ack", 8000);
      await sleep(4000);
      client.ws.sendJson({
        type: "trip",
        phase: "finish",
        source: { x: 0, y: 0 },
        target: { x: 102, y: 0 },
        returning: false,
      });
      const done = await client.ws.nextJson("ack", 8000);
      ctx.assert.equal(done.x, 102 * W);
      ctx.assert.equal(done.y, 0);

      client.ws.sendJson({ type: "achievements-list" });
      const list = await client.ws.nextJson("achievements", 8000);
      const ids = list.items.map((x) => x.id);
      ctx.assert.equal(ids.includes("tube_commuter"), true);
      ctx.assert.equal(ids.includes("siberia_pioneer"), true);
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-12",
    feature: "A4-T07",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "trip finish before 3800ms is rejected via recover and keeps player at origin",
  },
  async (ctx) => {
    const { early } = await getPool();
    const client = await connectClient({ cookie: early.cookie, name: "m4-wh-early" });
    try {
      await sendFreight(client, { point: { x: 0, y: 0 } }, 1);
      client.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 1, y: 0 },
        returning: false,
      });
      await client.ws.nextJson("ack", 8000);
      await sleep(150);
      client.ws.sendJson({
        type: "trip",
        phase: "finish",
        source: { x: 0, y: 0 },
        target: { x: 1, y: 0 },
        returning: false,
      });
      const rejected = await client.ws.nextJson("recover", 8000);
      ctx.assert.equal(rejected.x, 0);
      ctx.assert.equal(rejected.y, 0);
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-13",
    feature: "A4-T07",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "trip rejects finish without start, invalid district (3,3), and non-boolean returning",
  },
  async (ctx) => {
    const { forge } = await getPool();
    const client = await connectClient({ cookie: forge.cookie, name: "m4-wh-forge1" });
    try {
      await sendFreight(client, { point: { x: 0, y: 0 } }, 1);
      client.ws.sendJson({ type: "trip", phase: "finish" });
      ctx.assert.equal((await client.ws.nextJson("recover", 8000)).x, 0);

      client.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 3, y: 3 },
        returning: false,
      });
      ctx.assert.equal((await client.ws.nextJson("recover", 8000)).x, 0);

      client.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 1, y: 0 },
        returning: "no",
      });
      ctx.assert.equal((await client.ws.nextJson("recover", 8000)).x, 0);
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-14",
    feature: "A4-T07",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "trip rejects double-start while riding and refuses freight during transit",
  },
  async (ctx) => {
    const { forge } = await getPool();
    const client = await connectClient({ cookie: forge.cookie, name: "m4-wh-forge2" });
    try {
      client.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 1, y: 0 },
        returning: false,
      });
      await client.ws.nextJson("ack", 8000);

      const busy = await sendFreight(client, { point: { x: 0, y: 0 } }, 2);
      ctx.assert.equal(busy.error, "Move closer to the map");

      client.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 2, y: 0 },
        returning: false,
      });
      ctx.assert.equal((await client.ws.nextJson("recover", 8000)).x, 0);
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-15",
    feature: "A4-T08",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "trip return from Iris rejects >34px distance from circle",
  },
  async (ctx) => {
    const { retIris } = await getPool();
    const client = await connectClient({ cookie: retIris.cookie, name: "m4-wh-ret1" });
    try {
      await sendFreight(client, { point: { x: 0, y: 0 } }, 1);
      client.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 0, y: 0 },
        returning: true,
      });
      ctx.assert.equal((await client.ws.nextJson("recover", 8000)).x, 0);
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-16",
    feature: "A4-T08",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    edgeCases: ["EC-03"],
    title: "trip return from Iris rejects unvisited walk-in destination (4,0)",
  },
  async (ctx) => {
    const { retIris } = await getPool();
    const client = await connectClient({ cookie: retIris.cookie, name: "m4-wh-ret2" });
    try {
      await stepTo(client, -112, 0);
      client.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 4, y: 0 },
        returning: true,
      });
      const rejected = await client.ws.nextJson("recover", 8000);
      ctx.assert.equal(rejected.x, -112);
      ctx.assert.equal(rejected.y, 0);
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", {
        returningToUnvisitedWalkin: true,
        returnAllowed: rejected.x !== -112 || rejected.y !== 0,
      });
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-17",
    feature: "A4-T07",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "trip cancel restores player to origin without teleporting and re-enables freight",
  },
  async (ctx) => {
    const { cancel } = await getPool();
    const client = await connectClient({ cookie: cancel.cookie, name: "m4-wh-cancel" });
    try {
      await sendFreight(client, { point: { x: 0, y: 0 } }, 1);
      client.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 1, y: 0 },
        returning: false,
      });
      await client.ws.nextJson("ack", 8000);
      client.ws.sendJson({
        type: "trip",
        phase: "cancel",
        source: { x: 0, y: 0 },
        target: { x: 1, y: 0 },
        returning: false,
      });
      const ack = await client.ws.nextJson("ack", 8000);
      ctx.assert.equal(ack.x, 0);
      ctx.assert.equal(ack.y, 0);
      const post = await sendFreight(client, { point: { x: 0, y: 0 } }, 2);
      ctx.assert.equal(post.greeting, "WELCOME");
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", { banner: post.greeting });
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-18",
    feature: "A4-T06",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    edgeCases: ["EC-06"],
    title: "Playwright Map Go autopilot cancels on sustained opposite direction hold (ArrowRight from pedestal)",
  },
  async (ctx) => {
    const { goHold } = await getPool();
    const pre = await connectClient({ cookie: goHold.cookie, name: "m4-wh-go1" });
    await sendFreight(pre, { point: { x: 0, y: 0 } }, 1);
    await closeClient(pre);

    const { context, page } = await openBrowserAt(goHold);
    try {
      await page.keyboard.press("x");
      await page.locator(".freight form").waitFor({ state: "visible", timeout: 8000 });
      await page.locator('.freight input[aria-label="X"]').fill("1");
      await page.locator('.freight input[aria-label="Y"]').fill("0");
      await page.locator('.freight form button:has-text("Go")').click();
      // From pedestal east side (160,73) walking northwest around map pillar, ArrowRight opposes path!
      await page.keyboard.down("ArrowRight");
      await sleep(380);
      await page.keyboard.up("ArrowRight");
      await sleep(250);
      const state = await page.evaluate(() => {
        const c = document.getElementById("world");
        return { x: Number(c.dataset.x), y: Number(c.dataset.y), motion: c.dataset.motion };
      });
      const cancelled = state.motion !== "riding" && state.x > 80 && state.x < 400;
      ctx.assert.equal(state.motion === "riding", false);
      ctx.assert.equal(state.x > 80 && state.x < 400, true);
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", { autopilotCancelled: cancelled });
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-19",
    feature: "A4-T06",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    edgeCases: ["EC-06"],
    title: "Playwright Map Go autopilot cancels on directional jiggle reversals from pedestal",
  },
  async (ctx) => {
    const { goJiggle } = await getPool();
    const pre = await connectClient({ cookie: goJiggle.cookie, name: "m4-wh-go2" });
    await sendFreight(pre, { point: { x: 0, y: 0 } }, 1);
    await closeClient(pre);

    const { context, page } = await openBrowserAt(goJiggle);
    try {
      await page.keyboard.press("x");
      await page.locator(".freight form").waitFor({ state: "visible", timeout: 8000 });
      await page.locator('.freight input[aria-label="X"]').fill("1");
      await page.locator('.freight input[aria-label="Y"]').fill("0");
      await page.locator('.freight form button:has-text("Go")').click();
      for (const dir of ["ArrowRight", "ArrowLeft", "ArrowRight"]) {
        await page.keyboard.down(dir);
        await sleep(65);
        await page.keyboard.up(dir);
      }
      await sleep(250);
      const state = await page.evaluate(() => {
        const c = document.getElementById("world");
        return { x: Number(c.dataset.x), y: Number(c.dataset.y), motion: c.dataset.motion };
      });
      const cancelled = state.motion !== "riding" && state.x > 80 && state.x < 400;
      ctx.assert.equal(state.motion === "riding", false);
      ctx.assert.equal(state.x > 80 && state.x < 400, true);
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", { autopilotCancelled: cancelled });
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-20",
    feature: "A4-A06",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Large-avatar scaleClass persists through pneumatic tube trip while bogus scaleClass coerces to medium",
  },
  async (ctx) => {
    const { bigScale } = await getPool();
    const large = await connectClient({ cookie: bigScale.cookie, name: "m4-wh-big", scaleClass: "large" });
    const bogus = await connectClient({ name: "m4-wh-bogus", scaleClass: "colossal" });
    try {
      ctx.assert.equal(large.welcome.player.scaleClass, "large");
      ctx.assert.equal(bogus.welcome.player.scaleClass, "medium");

      await sendFreight(large, { point: { x: 0, y: 0 } }, 1);
      large.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 1, y: 0 },
        returning: false,
      });
      const startPose = await bogus.ws.nextJson(
        (m) => m.type === "pose" && m.player?.id === large.welcome.player.id,
        8000,
      );
      ctx.assert.equal(startPose.player.scaleClass, "large");

      await sleep(4000);
      large.ws.sendJson({
        type: "trip",
        phase: "finish",
        source: { x: 0, y: 0 },
        target: { x: 1, y: 0 },
        returning: false,
      });
      const finishPose = await bogus.ws.nextJson(
        (m) => m.type === "pose" && m.player?.id === large.welcome.player.id && m.player.x === W,
        8000,
      );
      ctx.assert.equal(finishPose.player.scaleClass, "large");
      ctx.assertOracle("ORA-WORLD-AUTH", {
        clientStates: [
          { scaleClass: large.welcome.player.scaleClass },
          { scaleClass: startPose.player.scaleClass },
          { scaleClass: finishPose.player.scaleClass },
        ],
      });
    } finally {
      await Promise.all([closeClient(large), closeClient(bogus)]);
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-21",
    feature: "A4-A06",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Small, medium, and invalid scaleClass values normalize accurately on WS welcome",
  },
  async (ctx) => {
    const small = await connectClient({ name: "m4-wh-s", scaleClass: "small" });
    const med = await connectClient({ name: "m4-wh-m", scaleClass: "medium" });
    const bad = await connectClient({ name: "m4-wh-b", scaleClass: "giant" });
    try {
      ctx.assert.equal(small.welcome.player.scaleClass, "small");
      ctx.assert.equal(med.welcome.player.scaleClass, "medium");
      ctx.assert.equal(bad.welcome.player.scaleClass, "medium");
    } finally {
      await Promise.all([closeClient(small), closeClient(med), closeClient(bad)]);
    }
  },
);

defineSuperCase(
  {
    id: "M4-PBT-07",
    feature: "A4-T01",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Seeded PBT over 20 sparse warehouse coords verifies district/walk-in/overflow invariants",
  },
  async (ctx) => {
    const { shared } = await getPool();
    const client = await connectClient({ cookie: shared.cookie, name: "m4-wh-pbt7" });
    const rng = createSeededRng(20261220);
    try {
      let rejectedCount = 0;
      let validCount = 0;
      for (let i = 0; i < 20; i++) {
        const mode = i % 4;
        const rawX =
          mode === 0
            ? -(1 + Math.floor(rng() * 50))
            : mode === 1
              ? Math.floor(rng() * 10) * 4 + 3
              : mode === 2
                ? Math.floor(rng() * 10) * 4 + 1
                : 0;
        const rawY =
          mode === 0 ? Math.floor(rng() * 10) : mode === 1 ? Math.floor(rng() * 10) * 4 + 3 : 0;
        const res = await sendFreight(client, { point: { x: rawX, y: rawY } }, i + 1);
        if (rawX === 0 && rawY === 0) {
          ctx.assert.equal(res.error, undefined);
          ctx.assert.equal(["INITIALIZED", "REGISTERED", "WELCOME"].includes(res.greeting), true);
          validCount++;
        } else {
          ctx.assert.equal(res.error, "Move closer to the map");
          rejectedCount++;
        }
      }
      ctx.assert.equal(validCount > 0 && rejectedCount > 0, true);
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-PBT-08",
    feature: "A4-T08",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Seeded PBT over Playwright Map UI verifies X. Y. trailing-dot format and O(1) DOM bound",
  },
  async (ctx) => {
    // Start at the map terminal, not the similarly named tube entrance.
    const { pbt8Map } = await getPool();
    const { context, page } = await openBrowserAt(pbt8Map);
    const rng = createSeededRng(20261221);
    try {
      await page.keyboard.press("x");
      await page.locator(".freight").waitFor({ state: "visible", timeout: 8000 });
      const titleText = ((await page.locator("#title").textContent()) || "").trim();
      ctx.assert.equal(titleText, "MAP  /  0,0");
      const map = page.locator(".freight");
      ctx.assert.equal(await map.getByRole("searchbox", { name: "Find" }).isVisible(), true);
      ctx.assert.equal(await map.getByLabel("Cabinet and visitor positions").isVisible(), true);
      const nodeCount = await page.evaluate(() => document.querySelectorAll(".freight *").length);
      ctx.assert.equal(nodeCount > 5 && nodeCount <= 500, true);

      let lastIrisLabel = "";
      for (let i = 0; i < 6; i++) {
        let bx = Math.floor(rng() * 12);
        let by = Math.floor(rng() * 12);
        if (bx % 4 === 3 && by % 4 === 3) bx += 1;
        await page.locator('.freight input[aria-label="X"]').fill(String(bx));
        await page.locator('.freight input[aria-label="Y"]').fill(String(by));
        await page.locator('.freight button[aria-label="Bookmark"]').click();
        lastIrisLabel = ((await page.locator(".freight [role=status]").textContent()) || "").trim();
        ctx.assert.equal(lastIrisLabel, `${bx}. ${by}.`);
        const currentNodes = await page.evaluate(() => document.querySelectorAll(".freight *").length);
        ctx.assert.equal(currentNodes > 5 && currentNodes <= 500, true);
      }
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", { irisLabel: lastIrisLabel, viewportEntities: nodeCount });
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-22",
    feature: "A4-T04",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Playwright Map Search filters game list and Copy reports COPIED or X,Y without error",
  },
  async (ctx) => {
    const { pbt8Map } = await getPool();
    const { context, page } = await openBrowserAt(pbt8Map, { permissions: ["clipboard-read", "clipboard-write"] });
    try {
      await page.keyboard.press("x");
      const map = page.locator(".freight");
      const search = map.getByRole("searchbox", { name: "Find" });
      await search.waitFor({ state: "visible", timeout: 8000 });
      ctx.assert.equal(await page.locator("#title").textContent(), "MAP  /  0,0");
      await search.fill("rally");
      const rows = await map.locator("nav button").allTextContents();
      ctx.assert.equal(rows.some((row) => /rally/i.test(row)), true);
      await map.getByRole("button", { name: "Copy", exact: true }).click();
      await page.waitForFunction(() => {
        const text = document.querySelector('.freight [role="status"]')?.textContent?.trim();
        return text === "COPIED" || text === "0,0";
      });
      const status = (await map.getByRole("status").textContent())?.trim();
      ctx.assert.equal(status === "COPIED" || status === "0,0", true);
      if (status === "COPIED") {
        ctx.assert.equal(await page.evaluate(() => navigator.clipboard.readText()), "0,0");
      }
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", { viewportEntities: rows.length });
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M4-WH-23",
    feature: "A4-T09",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    edgeCases: ["EC-04"],
    title: "Playwright Map Bookmark and Copy reject invalid coordinates with NOT FOUND",
  },
  async (ctx) => {
    const { pbt8Map } = await getPool();
    const { context, page } = await openBrowserAt(pbt8Map);
    try {
      await page.keyboard.press("x");
      await page.locator(".freight form").waitFor({ state: "visible", timeout: 8000 });
      ctx.assert.equal(await page.locator("#title").textContent(), "MAP  /  0,0");
      await page.locator('.freight button[aria-label="Bookmark"]').waitFor({ state: "visible" });
      await page.locator('.freight input[aria-label="X"]').fill("-2");
      await page.locator('.freight input[aria-label="Y"]').fill("0");
      await page.locator('.freight button[aria-label="Bookmark"]').click();
      const bmStatus = ((await page.locator(".freight [role=status]").textContent()) || "").trim();
      ctx.assert.equal(bmStatus, "NOT FOUND");
      await page.locator('.freight form button:has-text("Copy")').click();
      const copyStatus = ((await page.locator(".freight [role=status]").textContent()) || "").trim();
      ctx.assert.equal(copyStatus, "NOT FOUND");
      ctx.assertOracle("ORA-WAREHOUSE-TUBE", { negativeOrMissingCoord: true, responseText: copyStatus });
    } finally {
      await context.close();
    }
  },
);
