import {
  acquireTarget,
  httpFetch,
  openBrowserSession,
  openWebSocket,
  signInLaunchpad,
} from "../harness/clients.mjs";
import { defineSuperCase, onSuiteCleanup } from "../harness/oracles.mjs";

const SPEED_PX_PER_SEC = 390;
const CHESS_START_BOARD = "rnbqkbnrpppppppp" + ".".repeat(32) + "PPPPPPPPRNBQKBNR";

let targetPromise = null;
let sharedBrowserPromise = null;
let backroomAuthPromise = null;
let shopAuthPromise = null;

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

async function superActorIdFor(storeActorId) {
  const digest = await crypto.subtle.digest(
    "SHA-256",
    new TextEncoder().encode("super:" + storeActorId),
  );
  return (
    "u-" +
    Array.from(new Uint8Array(digest).slice(0, 16), (b) => b.toString(16).padStart(2, "0")).join("")
  );
}

function standardRack() {
  const balls = [[190, 190]];
  let n = 1;
  for (let col = 0; col < 5; col++) {
    for (let row = 0; row <= col; row++) {
      const slot = n === 5 ? 8 : n === 8 ? 5 : n;
      balls[slot] = [470 + 21 * col, 190 + 24.1 * (row - col / 2)];
      n++;
    }
  }
  return balls;
}

function boardToFen(s) {
  const ranks = [];
  for (let r = 0; r < 8; r++) {
    let row = "";
    let empty = 0;
    for (let c = 0; c < 8; c++) {
      const ch = s.board[r * 8 + c];
      if (ch === ".") empty++;
      else {
        if (empty) {
          row += String(empty);
          empty = 0;
        }
        row += ch;
      }
    }
    if (empty) row += String(empty);
    ranks.push(row);
  }
  const ep = s.ep >= 0 ? "abcdefgh"[s.ep % 8] + (8 - (s.ep >> 3)) : "-";
  return `${ranks.join("/")} ${s.turn} ${s.rights || "-"} ${ep} 0 1`;
}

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
    name: opts.name || "m4-br",
    batch: 0,
    syncState: 1,
    ...(opts.place ? { place: opts.place, expected: opts.expected } : {}),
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

async function walkWaypoints(client, waypoints) {
  for (const [wx, wy] of waypoints) {
    await stepTo(client, wx, wy);
  }
}

async function closeClient(client) {
  client.ws.close(1000, "done");
  await client.ws.waitForClose(5000);
}

async function editFixture(client, key, rev, value) {
  client.ws.sendJson({ type: "edit", key, rev, value });
  return client.ws.nextJson((m) => m.type === "edit" && m.key === key, 8000);
}

async function getActors() {
  if (!backroomAuthPromise) {
    backroomAuthPromise = (async () => {
      const target = await getTarget();
      const [brAuth, shopAuth] = await Promise.all([
        signInLaunchpad(target),
        signInLaunchpad(target),
      ]);
      const [brC, shopC] = await Promise.all([
        connectClient({ cookie: brAuth.cookie, name: "m4-br-owner" }),
        connectClient({ cookie: shopAuth.cookie, name: "m4-br-shopper" }),
      ]);
      await Promise.all([
        walkWaypoints(brC, [
          [-550, 3200],
          [920, 3200],
          [920, 2240],
          [-650, 2240],
          [-650, 1310],
          [440, 1310],
        ]),
        walkWaypoints(shopC, [
          [-550, 3200],
          [920, 3200],
          [920, 4180],
          [-1180, 4180],
          [-1180, 4500],
        ]),
      ]);
      await Promise.all([closeClient(brC), closeClient(shopC)]);
      shopAuthPromise = shopAuth;
      return brAuth;
    })();
  }
  return backroomAuthPromise;
}

async function getShopAuth() {
  await getActors();
  return shopAuthPromise;
}

function toOracleBalls(rawBalls) {
  return rawBalls.map((b) => (b === null ? null : { x: b[0], y: b[1] }));
}

async function openFixturePanel(auth, coords, expectedTitle) {
  const target = await getTarget();
  const wsClient = await connectClient({ cookie: auth.cookie, name: "m4-br-pos" });
  const waypoints = Array.isArray(coords[0]) ? coords : [coords];
  for (const [wx, wy] of waypoints) {
    await stepTo(wsClient, wx, wy);
  }
  await closeClient(wsClient);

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
  await page.keyboard.press("x");
  await page.locator("#panel").waitFor({ state: "visible", timeout: 10000 });
  await page.locator("#title").filter({ hasText: expectedTitle }).waitFor({ timeout: 5000 });
  return { context, page };
}

defineSuperCase(
  {
    id: "M4-BR-01",
    feature: "A4-B02",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-RANK-TRUST", "ORA-BACKROOM-PROPS"],
    edgeCases: ["EC-09"],
    title: "GET /try/league/api disables leaderboards for every pool scope alias and percent-encoding",
  },
  async (ctx) => {
    const target = await getTarget();
    const scopes = [
      "pool",
      "super-backroom-pool",
      "backroom-pool-table",
      "super-backroom-%70ool",
      "SUPER-POOL",
    ];
    for (const scope of scopes) {
      const res = await httpFetch(target, `/try/league/api?scope=${scope}`, { method: "GET" });
      ctx.assert.equal(res.status, 200);
      const body = await res.json();
      ctx.assert.equal(body.disabled, true);
      ctx.assert.equal(body.reason, "pool_has_no_score");
      ctx.assert.deepEqual(body.rows, []);
      ctx.assert.deepEqual(body.selfReportedRows, []);
      ctx.assert.deepEqual(body.offlineRows, []);
      ctx.assertOracle("ORA-RANK-TRUST", { appId: scope, writeResponse: body, rows: body.rows });
      ctx.assertOracle("ORA-BACKROOM-PROPS", { poolLeaderboardRows: body.rows.length });
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-02",
    feature: "A4-B02",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-RANK-TRUST"],
    edgeCases: ["EC-09"],
    title: "POST /try/league/api refuses score submission for pool scopes with 403",
  },
  async (ctx) => {
    const target = await getTarget();
    const res = await httpFetch(target, "/try/league/api?scope=super-backroom-pool", {
      method: "POST",
      headers: { origin: target.origin, "content-type": "application/json" },
      body: JSON.stringify({ score: 99999, scope: "super-backroom-pool" }),
    });
    ctx.assert.equal(res.status, 403);
    const body = await res.json();
    ctx.assert.equal(body.disabled, true);
    ctx.assert.equal(body.reason, "pool_has_no_score");
    ctx.assertOracle("ORA-RANK-TRUST", { appId: "super-backroom-pool", writeResponse: body });
  },
);

defineSuperCase(
  {
    id: "M4-BR-03",
    feature: "A4-B02",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-RANK-TRUST"],
    edgeCases: ["EC-09"],
    title: "POST /try/runs/start and GET /try/runs mark pool appId with pool_has_no_score and null score",
  },
  async (ctx) => {
    const target = await getTarget();
    const auth = await getActors();
    const runId = "run-pool-" + crypto.randomUUID().replaceAll("-", "").slice(0, 12);
    const startRes = await httpFetch(target, "/try/runs/start", {
      method: "POST",
      headers: { ...auth.headers, "content-type": "application/json" },
      body: JSON.stringify({
        format: "id.run/v1",
        runId,
        appId: "super-backroom-pool",
        seed: "0",
        settings: {},
        startedAt: Date.now(),
      }),
    });
    ctx.assert.equal(startRes.status, 200);
    const startBody = await startRes.json();
    ctx.assert.equal(startBody.leaderboard?.disabled, true);
    ctx.assert.equal(startBody.leaderboard?.reason, "pool_has_no_score");
    ctx.assert.equal(startBody.run?.score, null);

    const listRes = await httpFetch(target, "/try/runs?appId=super-backroom-pool", { method: "GET" });
    ctx.assert.equal(listRes.status, 200);
    const listBody = await listRes.json();
    ctx.assert.equal(listBody.leaderboard?.disabled, true);
    ctx.assert.equal(listBody.leaderboard?.reason, "pool_has_no_score");

    ctx.assertOracle("ORA-RANK-TRUST", {
      appId: "super-backroom-pool",
      writeResponse: startBody.leaderboard,
    });
  },
);

defineSuperCase(
  {
    id: "M4-BR-04",
    feature: "A4-B02",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-RANK-TRUST"],
    edgeCases: ["EC-09"],
    title: "WS achievement-display rejects /pool/i achievement IDs",
  },
  async (ctx) => {
    const auth = await getActors();
    const client = await connectClient({ cookie: auth.cookie, name: "m4-br-ach" });
    try {
      client.ws.sendJson({ type: "achievement-display", achievementId: "pool_champion" });
      const achReply = await client.ws.nextJson("achievement-display", 8000);
      ctx.assert.equal(achReply.error, "Achievement unavailable.");
      ctx.assertOracle("ORA-RANK-TRUST", {
        appId: "pool_champion",
        tampered: true,
        rejected: achReply.error === "Achievement unavailable.",
      });
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-05",
    feature: "A4-B02",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-RANK-TRUST"],
    edgeCases: ["EC-09"],
    title: "WS place configure rejects requiredAchievements containing /pool/i",
  },
  async (ctx) => {
    const target = await getTarget();
    const placeAuth = await signInLaunchpad(target);
    const superId = await superActorIdFor(placeAuth.actorId);
    const ownerWs = await openWebSocket(target, `/api/super/world?place=${superId}`, {
      cookie: placeAuth.cookie,
      origin: target.origin,
      timeoutMs: 10000,
    });
    try {
      ownerWs.sendJson({
        type: "hi",
        key: crypto.randomUUID(),
        name: "m4-place-pool",
        place: superId,
        expected: superId,
      });
      const welcome = await ownerWs.nextJson("welcome", 8000);
      await ownerWs.nextJson("ack", 8000);
      ownerWs.sendJson({
        type: "place",
        op: "configure",
        request: 1,
        rev: welcome.place.rev,
        name: "No Pool Badges",
        public: true,
        allow: [],
        block: [],
        requiredAchievements: ["pool_winner"],
      });
      const reply = await ownerWs.nextJson((m) => m.type === "place" && m.request === 1, 8000);
      ctx.assert.equal(reply.error, "Invalid settings.");
      ctx.assertOracle("ORA-RANK-TRUST", {
        appId: "pool",
        tampered: true,
        rejected: reply.error === "Invalid settings.",
      });
    } finally {
      ownerWs.close(1000, "done");
      await ownerWs.waitForClose(5000);
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-06",
    feature: "A4-B02",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-RANK-TRUST"],
    edgeCases: ["EC-09"],
    title: "WS shop at counter rejects /pool/i patternId craft and /pool/i trade offer items",
  },
  async (ctx) => {
    const shopAuth = await getShopAuth();
    const client = await connectClient({ cookie: shopAuth.cookie, name: "m4-br-shop" });
    try {
      client.ws.sendJson({
        type: "shop",
        request: 1,
        op: "craft",
        patternId: "pat.pool.master",
        idempotencyKey: "br-p1",
      });
      const craftRes = await client.ws.nextJson((m) => m.type === "shop" && m.request === 1, 8000);
      ctx.assert.equal(craftRes.error, "Pattern unavailable.");

      client.ws.sendJson({
        type: "shop",
        request: 2,
        op: "offer",
        taker: "u-" + "b".repeat(32),
        makerItems: [{ itemId: "pool.cue", qty: 1 }],
        takerItems: [{ itemId: "thread.brass", qty: 1 }],
        idempotencyKey: "br-o1",
      });
      const offerRes = await client.ws.nextJson((m) => m.type === "shop" && m.request === 2, 8000);
      ctx.assert.equal(offerRes.error, "Invalid trade items.");

      ctx.assertOracle("ORA-RANK-TRUST", {
        appId: "pool",
        tampered: true,
        rejected: craftRes.error === "Pattern unavailable." && offerRes.error === "Invalid trade items.",
      });
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-07",
    feature: "A4-B02",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Pool edit from outside Backroom proximity is rejected ('Move closer to the fixture')",
  },
  async (ctx) => {
    const far = await connectClient({ name: "m4-pool-far" });
    try {
      const baseRev = far.state.pool?.rev ?? 0;
      const res = await editFixture(far, "pool", baseRev, { balls: standardRack() });
      ctx.assert.equal(res.error, "Move closer to the fixture");
      ctx.assert.equal(res.rev, baseRev);
    } finally {
      await closeClient(far);
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-08",
    feature: "A4-B02",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Pool rejects wrong ball counts (15 and 17)",
  },
  async (ctx) => {
    const auth = await getActors();
    const client = await connectClient({ cookie: auth.cookie, name: "m4-pool-cnt" });
    try {
      await stepTo(client, 440, 1310);
      const baseRev = client.state.pool?.rev ?? 0;
      const shortRes = await editFixture(client, "pool", baseRev, { balls: standardRack().slice(0, 15) });
      ctx.assert.equal(shortRes.error, "Invalid fixture");
      const longRes = await editFixture(client, "pool", baseRev, { balls: [...standardRack(), [100, 100]] });
      ctx.assert.equal(longRes.error, "Invalid fixture");
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-09",
    feature: "A4-B02",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Pool rejects out-of-bounds coordinates and non-finite/string ball entries",
  },
  async (ctx) => {
    const auth = await getActors();
    const client = await connectClient({ cookie: auth.cookie, name: "m4-pool-oob" });
    try {
      await stepTo(client, 440, 1310);
      const baseRev = client.state.pool?.rev ?? 0;
      const badSets = [
        standardRack().map((b, i) => (i === 0 ? [51, 190] : b)),
        standardRack().map((b, i) => (i === 0 ? [629, 190] : b)),
        standardRack().map((b, i) => (i === 0 ? [190, 51] : b)),
        standardRack().map((b, i) => (i === 0 ? [190, 329] : b)),
        standardRack().map((b, i) => (i === 0 ? ["nan", 190] : b)),
      ];
      for (const bad of badSets) {
        const res = await editFixture(client, "pool", baseRev, { balls: bad });
        ctx.assert.equal(res.error, "Invalid fixture");
      }
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-10",
    feature: "A4-B02",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Pool rejects stale rev and illegal pocketing without a shot impulse",
  },
  async (ctx) => {
    const auth = await getActors();
    const client = await connectClient({ cookie: auth.cookie, name: "m4-pool-pock" });
    try {
      await stepTo(client, 440, 1310);
      const baseRev = client.state.pool?.rev ?? 0;
      const currentBalls = client.state.pool?.value?.balls ?? standardRack();

      const stale = await editFixture(client, "pool", baseRev + 50, { balls: standardRack() });
      ctx.assert.equal(stale.error, "Changed by another player");

      const pocketNoShot = currentBalls.map((b, i) => (i === 1 ? null : b));
      const noShotRes = await editFixture(client, "pool", baseRev, { balls: pocketNoShot });
      ctx.assert.equal(noShotRes.error, "Illegal pool update");

      if (client.state.pool?.value?.balls) {
        ctx.assertOracle("ORA-BACKROOM-PROPS", { poolBalls: toOracleBalls(client.state.pool.value.balls) });
      }
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-11",
    feature: "A4-B02",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Pool rejects simultaneous multi-ball relocation and invalid shot power bounds",
  },
  async (ctx) => {
    const auth = await getActors();
    const client = await connectClient({ cookie: auth.cookie, name: "m4-pool-pwr" });
    try {
      await stepTo(client, 440, 1310);
      const baseRev = client.state.pool?.rev ?? 0;
      const currentBalls = client.state.pool?.value?.balls ?? standardRack();

      const twoMoved = currentBalls.map((b, i) =>
        b && (i === 0 || i === 1) ? [b[0], b[1] - 30] : b,
      );
      const multiRes = await editFixture(client, "pool", baseRev, { balls: twoMoved });
      ctx.assert.equal(multiRes.error, "Illegal pool update");

      for (const badPower of [0, -0.5, 1.5]) {
        const res = await editFixture(client, "pool", baseRev, {
          balls: currentBalls,
          shot: { from: currentBalls, angle: 0, power: badPower },
        });
        ctx.assert.equal(res.error, "Illegal pool update");
      }

      if (client.state.pool?.value?.balls) {
        ctx.assertOracle("ORA-BACKROOM-PROPS", { poolBalls: toOracleBalls(client.state.pool.value.balls) });
      }
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-12",
    feature: "A4-B02",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    edgeCases: ["EC-09"],
    mbtId: "MBT-03",
    title: "MBT-03: Pool rack -> cue edit -> duplicate id rejected -> strike -> disconnect/reconnect persists state",
  },
  async (ctx) => {
    const auth = await getActors();
    let client = await connectClient({ cookie: auth.cookie, name: "m4-pool-mbt" });
    let finalBalls;
    let finalRev;
    try {
      await stepTo(client, 440, 1310);
      let rev = client.state.pool?.rev ?? 0;

      const rackRes = await editFixture(client, "pool", rev, {
        id: crypto.randomUUID(),
        balls: standardRack(),
        racked: true,
      });
      ctx.assert.equal(rackRes.error, undefined);
      rev = rackRes.rev;

      const edited = rackRes.value.balls.map((b, i) => (i === 0 ? [b[0], b[1] - 4] : b));
      const editRes = await editFixture(client, "pool", rev, {
        id: crypto.randomUUID(),
        balls: edited,
      });
      ctx.assert.equal(editRes.error, undefined);
      rev = editRes.rev;

      const dupRes = await editFixture(client, "pool", rev, {
        id: editRes.value.id,
        balls: editRes.value.balls,
      });
      ctx.assert.equal(dupRes.error, "Illegal pool update");

      const strikeRes = await editFixture(client, "pool", rev, {
        id: crypto.randomUUID(),
        balls: editRes.value.balls,
        shot: { from: editRes.value.balls, angle: 0, power: 0.75 },
      });
      ctx.assert.equal(strikeRes.error, undefined);
      finalBalls = strikeRes.value.balls;
      finalRev = strikeRes.rev;
      ctx.assert.equal(finalRev > rev, true);
    } finally {
      await closeClient(client);
    }

    client = await connectClient({ cookie: auth.cookie, name: "m4-pool-mbt-re" });
    try {
      ctx.assert.equal(client.state.pool?.rev, finalRev);
      ctx.assert.deepEqual(client.state.pool?.value?.balls, finalBalls);
      ctx.assertOracle("ORA-BACKROOM-PROPS", {
        poolBalls: toOracleBalls(client.state.pool.value.balls),
      });
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-13",
    feature: "A4-B02",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    edgeCases: ["EC-09"],
    mbtId: "MBT-03",
    title: "Playwright Pool panel renders 0 scoreboard/leaderboard DOM and toggles Edit/Done cleanly",
  },
  async (ctx) => {
    const auth = await getActors();
    const { context, page } = await openFixturePanel(auth, [440, 1310], "Pool");
    try {
      const dom = await page.evaluate(() => {
        const panel = document.getElementById("content");
        const text = panel?.textContent || "";
        const leaderEls = panel?.querySelectorAll("[class*='leader'], [class*='score'], [data-leaderboard], table") ?? [];
        return {
          hasCanvas: Boolean(panel?.querySelector("canvas")),
          hasEdit: Boolean(panel?.querySelector("[data-edit]")),
          hasRack: Boolean(panel?.querySelector("[data-rack]")),
          hasStrike: Boolean(panel?.querySelector("[data-hit]")),
          leaderCount: leaderEls.length,
          hasScoreWord: /\b(?:leaderboard|high\s*score|ranking|points)\b/i.test(text),
        };
      });
      ctx.assert.equal(dom.hasCanvas, true);
      ctx.assert.equal(dom.hasEdit && dom.hasRack && dom.hasStrike, true);
      ctx.assert.equal(dom.leaderCount, 0);
      ctx.assert.equal(dom.hasScoreWord, false);

      await page.locator("[data-edit]").click();
      ctx.assert.equal(await page.locator("[data-edit]").getAttribute("aria-pressed"), "true");
      ctx.assert.equal(await page.locator("#content select").isVisible(), true);
      await page.locator("[data-edit]").click();
      ctx.assert.equal(await page.locator("[data-edit]").getAttribute("aria-pressed"), "false");

      ctx.assertOracle("ORA-BACKROOM-PROPS", { poolScoreboardDom: dom.leaderCount });
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-14",
    feature: "A4-B03",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Chess edit from outside Backroom proximity is rejected ('Move closer to the fixture')",
  },
  async (ctx) => {
    const far = await connectClient({ name: "m4-chess-far" });
    try {
      const baseRev = far.state.chess?.rev ?? 0;
      const res = await editFixture(far, "chess", baseRev, {
        board: CHESS_START_BOARD,
        turn: "w",
        rights: "KQkq",
        ep: -1,
        flipped: false,
      });
      ctx.assert.equal(res.error, "Move closer to the fixture");
    } finally {
      await closeClient(far);
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-15",
    feature: "A4-B03",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Chess rejects wrong board length, missing white king, and duplicate black king",
  },
  async (ctx) => {
    const auth = await getActors();
    const client = await connectClient({ cookie: auth.cookie, name: "m4-chess-king" });
    try {
      await stepTo(client, 440, 1540);
      const baseRev = client.state.chess?.rev ?? 0;
      const badPayloads = [
        { board: CHESS_START_BOARD.slice(0, 63), turn: "w", rights: "KQkq", ep: -1, flipped: false },
        { board: CHESS_START_BOARD.replace("K", "."), turn: "w", rights: "KQkq", ep: -1, flipped: false },
        { board: CHESS_START_BOARD.replace("q", "k"), turn: "w", rights: "KQkq", ep: -1, flipped: false },
      ];
      for (const bad of badPayloads) {
        const res = await editFixture(client, "chess", baseRev, bad);
        ctx.assert.equal(res.error, "Invalid fixture");
      }
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-16",
    feature: "A4-B03",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Chess rejects invalid turn, invalid castling rights, and out-of-range en passant square",
  },
  async (ctx) => {
    const auth = await getActors();
    const client = await connectClient({ cookie: auth.cookie, name: "m4-chess-meta" });
    try {
      await stepTo(client, 440, 1540);
      const baseRev = client.state.chess?.rev ?? 0;
      const badPayloads = [
        { board: CHESS_START_BOARD, turn: "x", rights: "KQkq", ep: -1, flipped: false },
        { board: CHESS_START_BOARD, turn: "w", rights: "KQZ", ep: -1, flipped: false },
        { board: CHESS_START_BOARD, turn: "w", rights: "KQkq", ep: 64, flipped: false },
      ];
      for (const bad of badPayloads) {
        const res = await editFixture(client, "chess", baseRev, bad);
        ctx.assert.equal(res.error, "Invalid fixture");
      }
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-17",
    feature: "A4-B03",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Chess rejects illegal 3-square pawn leap e2->e5 and moving black piece on white turn",
  },
  async (ctx) => {
    const auth = await getActors();
    const client = await connectClient({ cookie: auth.cookie, name: "m4-chess-ill" });
    try {
      await stepTo(client, 440, 1540);
      let cur = client.state.chess?.value ?? {
        board: CHESS_START_BOARD,
        turn: "w",
        rights: "KQkq",
        ep: -1,
        flipped: false,
      };
      let curRev = client.state.chess?.rev ?? 0;
      if (cur.board !== CHESS_START_BOARD) {
        const resetRes = await editFixture(client, "chess", curRev, {
          board: CHESS_START_BOARD,
          turn: "w",
          rights: "KQkq",
          ep: -1,
          flipped: cur.flipped,
        });
        ctx.assert.equal(resetRes.error, undefined);
        cur = resetRes.value;
        curRev = resetRes.rev;
      }

      const chars = cur.board.split("");
      chars[52] = ".";
      chars[28] = "P";
      const leap = await editFixture(client, "chess", curRev, {
        ...cur,
        board: chars.join(""),
        turn: "b",
        ep: -1,
        last: [52, 28],
      });
      ctx.assert.equal(leap.error, "Illegal board update");

      const wrongTurn = cur.board.split("");
      wrongTurn[8] = ".";
      wrongTurn[16] = "p";
      const turnRes = await editFixture(client, "chess", curRev, {
        ...cur,
        board: wrongTurn.join(""),
        turn: "w",
        last: [8, 16],
      });
      ctx.assert.equal(turnRes.error, "Illegal board update");
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-18",
    feature: "A4-B03",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Chess rejects simultaneous flip table combined with board move",
  },
  async (ctx) => {
    const auth = await getActors();
    const client = await connectClient({ cookie: auth.cookie, name: "m4-chess-fm" });
    try {
      await stepTo(client, 440, 1540);
      const cur = client.state.chess?.value ?? {
        board: CHESS_START_BOARD,
        turn: "w",
        rights: "KQkq",
        ep: -1,
        flipped: false,
      };
      const curRev = client.state.chess?.rev ?? 0;
      const e4 = cur.board.split("");
      e4[52] = ".";
      e4[36] = "P";
      const res = await editFixture(client, "chess", curRev, {
        ...cur,
        board: e4.join(""),
        turn: "b",
        ep: 44,
        flipped: !cur.flipped,
        last: [52, 36],
      });
      ctx.assert.equal(res.error, "Illegal board update");
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-19",
    feature: "A4-B03",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Legal chess move e2->e4 persists across disconnect/reconnect and stale rev fails",
  },
  async (ctx) => {
    const auth = await getActors();
    let client = await connectClient({ cookie: auth.cookie, name: "m4-chess-mbt" });
    let savedBoard;
    let savedRev;
    try {
      await stepTo(client, 440, 1540);
      let cur = client.state.chess?.value ?? {
        board: CHESS_START_BOARD,
        turn: "w",
        rights: "KQkq",
        ep: -1,
        flipped: false,
      };
      let rev = client.state.chess?.rev ?? 0;
      if (cur.board !== CHESS_START_BOARD) {
        const resetRes = await editFixture(client, "chess", rev, {
          board: CHESS_START_BOARD,
          turn: "w",
          rights: "KQkq",
          ep: -1,
          flipped: cur.flipped,
        });
        ctx.assert.equal(resetRes.error, undefined);
        cur = resetRes.value;
        rev = resetRes.rev;
      }
      const nextChars = cur.board.split("");
      nextChars[52] = ".";
      nextChars[36] = "P";
      const moveRes = await editFixture(client, "chess", rev, {
        board: nextChars.join(""),
        turn: "b",
        rights: "KQkq",
        ep: 44,
        flipped: cur.flipped,
        last: [52, 36],
      });
      ctx.assert.equal(moveRes.error, undefined);
      savedBoard = moveRes.value;
      savedRev = moveRes.rev;

      const stale = await editFixture(client, "chess", rev, {
        ...savedBoard,
        flipped: !savedBoard.flipped,
      });
      ctx.assert.equal(stale.error, "Changed by another player");
    } finally {
      await closeClient(client);
    }

    client = await connectClient({ cookie: auth.cookie, name: "m4-chess-mbt-re" });
    try {
      ctx.assert.equal(client.state.chess?.rev, savedRev);
      ctx.assert.equal(client.state.chess?.value?.board, savedBoard.board);
      ctx.assert.equal(client.state.chess?.value?.turn, "b");
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-20",
    feature: "A4-B03",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Playwright Chess Flip table spam preserves board and New game requires confirmation",
  },
  async (ctx) => {
    const auth = await getActors();
    const { context, page } = await openFixturePanel(auth, [440, 1540], "Chess");
    try {
      const readBoard = () =>
        page.evaluate(() => {
          const map = {};
          for (const btn of document.querySelectorAll(".br-board button")) {
            map[btn.dataset.coord] = btn.getAttribute("aria-label") || "";
          }
          return {
            status: document.querySelector(".br-chess output")?.textContent || "",
            e4: map.e4 || "",
            e2: map.e2 || "",
          };
        });
      const before = await readBoard();
      ctx.assert.match(before.e4, /White Pawn/);
      ctx.assert.match(before.e2, /empty/);

      for (let i = 0; i < 3; i++) {
        await page.locator("[data-flip]").click();
        await sleep(220);
      }
      ctx.assert.equal(await page.locator("[data-flip]").getAttribute("aria-pressed"), "true");
      await page.locator("[data-flip]").click();
      await sleep(220);
      ctx.assert.equal(await page.locator("[data-flip]").getAttribute("aria-pressed"), "false");
      const afterFlip = await readBoard();
      ctx.assert.match(afterFlip.e4, /White Pawn/);
      ctx.assert.match(afterFlip.e2, /empty/);
      ctx.assert.equal(afterFlip.status, before.status);

      await page.locator("[data-reset]").click();
      ctx.assert.equal(await page.locator("[data-reset]").textContent(), "Reset board?");
      const midReset = await readBoard();
      ctx.assert.match(midReset.e4, /White Pawn/);

      await page.locator('.br-board button[data-coord="e4"]').click();
      ctx.assert.equal(await page.locator("[data-reset]").textContent(), "New game");

      await page.locator("[data-reset]").click();
      await page.locator("[data-reset]").click();
      await sleep(260);
      const resetState = await readBoard();
      ctx.assert.match(resetState.e2, /White Pawn/);
      ctx.assert.match(resetState.e4, /empty/);
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-21",
    feature: "A4-B04",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Fridge rejects distant edit from outside Backroom proximity",
  },
  async (ctx) => {
    const far = await connectClient({ name: "m4-fridge-far" });
    try {
      const rev = far.state.fridge?.rev ?? 0;
      const away = await editFixture(far, "fridge", rev, { open: true });
      ctx.assert.equal(away.error, "Move closer to the fixture");
    } finally {
      await closeClient(far);
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-22",
    feature: "A4-B04",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Fridge rejects extra items payload, non-boolean open flag, and stale rev",
  },
  async (ctx) => {
    const auth = await getActors();
    const client = await connectClient({ cookie: auth.cookie, name: "m4-fridge-bad" });
    try {
      await stepTo(client, 446, 1710);
      const rev = client.state.fridge?.rev ?? 0;
      const withItems = await editFixture(client, "fridge", rev, { open: true, items: ["soda"] });
      ctx.assert.equal(withItems.error, "Invalid fixture");
      const nonBool = await editFixture(client, "fridge", rev, { open: "yes" });
      ctx.assert.equal(nonBool.error, "Invalid fixture");
      const stale = await editFixture(client, "fridge", rev + 10, { open: true });
      ctx.assert.equal(stale.error, "Changed by another player");

      const ok = await editFixture(client, "fridge", rev, { open: true });
      ctx.assert.equal(ok.error, undefined);
      ctx.assert.equal(ok.value.open, true);
      ctx.assert.deepEqual(Object.keys(ok.value), ["open"]);
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-23",
    feature: "A4-B04",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Playwright Fridge toggles open/closed, persists across reload, and stays empty",
  },
  async (ctx) => {
    const auth = await getActors();
    const { context, page } = await openFixturePanel(auth, [446, 1710], "Fridge");
    try {
      const state0 = await page.locator(".br-cold").getAttribute("aria-expanded");
      await page.locator("[data-toggle]").click();
      await sleep(250);
      const state1 = await page.locator(".br-cold").getAttribute("aria-expanded");
      ctx.assert.notEqual(state1, state0);
      const itemCount = await page.evaluate(() => {
        const kitchen = document.querySelector(".br-kitchen");
        return kitchen ? kitchen.querySelectorAll("li, [data-item], img").length : -1;
      });
      ctx.assert.equal(itemCount, 0);

      await page.reload({ waitUntil: "domcontentloaded" });
      await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
      await page.locator("#world").focus();
      await sleep(250);
      await page.keyboard.press("x");
      await page.locator("#title").filter({ hasText: "Fridge" }).waitFor({ timeout: 5000 });
      const stateAfterReload = await page.locator(".br-cold").getAttribute("aria-expanded");
      ctx.assert.equal(stateAfterReload, state1);
      ctx.assertOracle("ORA-BACKROOM-PROPS", {
        fridgeItems: itemCount === 0 ? [] : ["unexpected_dom_item"],
      });
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-24",
    feature: "A4-B05",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Playwright IBM CRT outlet, cord, monitor, tower, and desk props report unplugged/no power",
  },
  async (ctx) => {
    const auth = await getActors();
    const { context, page } = await openFixturePanel(auth, [[446, 1000], [730, 1000], [730, 940]], "Computer");
    try {
      const checks = [
        ["outlet", /empty/i],
        ["cord", /unplugged/i],
        ["monitor", /no power/i],
        ["tower", /unplugged/i],
        ["trash", /empty/i],
        ["desk", /folding poker table/i],
        ["pad", /mousepad/i],
        ["chair", /folding chair/i],
      ];
      for (const [id, pattern] of checks) {
        await page.locator(`[data-prop="${id}"]`).dispatchEvent("click");
        const noteText = (await page.locator(".br-prop-note").textContent()) || "";
        ctx.assert.match(noteText, pattern);
      }
    } finally {
      await context.close();
    }
  },
);

defineSuperCase(
  {
    id: "M4-BR-25",
    feature: "A4-B05",
    tier: 2,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    edgeCases: ["EC-11"],
    title: "Playwright IBM CRT ball mouse, Model F/M keys, and Enlarge keyboard never power monitor on",
  },
  async (ctx) => {
    const auth = await getActors();
    const { context, page } = await openFixturePanel(auth, [[446, 1000], [730, 1000], [730, 940]], "Computer");
    try {
      await page.locator(".br-mouse").click();
      const keyButtons = page.locator(".br-keys button");
      const keyCount = await keyButtons.count();
      ctx.assert.equal(keyCount > 60, true);
      await keyButtons.nth(0).click();
      await keyButtons.nth(15).click();
      await keyButtons.nth(30).click();

      await page.locator(".br-tools button").first().click();
      ctx.assert.equal(await page.locator(".br-tools button").first().getAttribute("aria-pressed"), "true");
      await page.locator(".br-tools button").first().click();
      ctx.assert.equal(await page.locator(".br-tools button").first().getAttribute("aria-pressed"), "false");

      const finalNote = (await page.locator(".br-prop-note").textContent()) || "";
      ctx.assert.equal(/boot|login|online|powered on|ready>/i.test(finalNote), false);
    } finally {
      await context.close();
    }
  },
);
