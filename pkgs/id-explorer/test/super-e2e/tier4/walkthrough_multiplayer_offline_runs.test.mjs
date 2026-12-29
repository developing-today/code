import { acquireTarget, httpFetch, openBrowserSession, openWebSocket, signInLaunchpad } from "../harness/clients.mjs";
import { defineSuperCase, onSuiteCleanup } from "../harness/oracles.mjs";

let sharedTarget = null;
let baseBrowserSession = null;
let room = null;
let lastRun = null;

async function ensureTarget() {
  if (!sharedTarget) {
    sharedTarget = await acquireTarget({ localReplayIssuer: true });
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

async function createAuthedPage(browser, target, auth) {
  const context = await browser.newContext({
    ignoreHTTPSErrors: true,
    serviceWorkers: "block",
    viewport: { width: 1280, height: 800 },
    reducedMotion: "no-preference",
  });
  const eq = auth.cookie.indexOf("=");
  await context.addCookies([
    {
      name: auth.cookie.slice(0, eq),
      value: auth.cookie.slice(eq + 1),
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

  return { auth, context, page, pageErrors, consoleErrors, failedAssets, wsSent, wsRecv };
}

async function ensureMultiplayerRoom() {
  if (room) return room;
  const target = await ensureTarget();
  const browser = await ensureBrowser();
  const aliceAuth = await signInLaunchpad(target);
  const bobAuth = await signInLaunchpad(target);
  const alice = await createAuthedPage(browser, target, aliceAuth);
  const bob = await createAuthedPage(browser, target, bobAuth);

  await Promise.all([
    alice.page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" }),
    bob.page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" }),
  ]);

  await Promise.all([
    alice.page.locator("#status").filter({ hasText: /Online · 2/ }).waitFor({ state: "visible", timeout: 25000 }),
    bob.page.locator("#status").filter({ hasText: /Online · 2/ }).waitFor({ state: "visible", timeout: 25000 }),
  ]);

  alice.id = alice.wsRecv.find((m) => m.type === "welcome")?.player?.id;
  bob.id = bob.wsRecv.find((m) => m.type === "welcome")?.player?.id;
  room = { target, browser, alice, bob };
  return room;
}

onSuiteCleanup(async () => {
  await room?.alice?.context?.close().catch(() => null);
  await room?.bob?.context?.close().catch(() => null);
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

async function waitForWsMatch(client, startIdx, predicate, timeoutMs = 8000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    for (let i = startIdx; i < client.wsRecv.length; i += 1) {
      if (predicate(client.wsRecv[i])) return client.wsRecv[i];
    }
    await client.page.waitForTimeout(40);
  }
  return null;
}

async function sha256HexBytes(bytes) {
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

function canonicalJson(value) {
  if (value === null || typeof value === "boolean" || typeof value === "number" || typeof value === "string") {
    return JSON.stringify(value);
  }
  if (Array.isArray(value)) {
    return "[" + value.map(canonicalJson).join(",") + "]";
  }
  const keys = Object.keys(value).sort();
  return "{" + keys.map((k) => JSON.stringify(k) + ":" + canonicalJson(value[k])).join(",") + "}";
}

defineSuperCase(
  {
    id: "T4-MO-01",
    feature: "A4-A02",
    tier: 4,
    milestone: "m5",
    oracle: ["ORA-WORLD-AUTH", "ORA-AVATAR-CHAT"],
    title: "Alice and Bob join /try/super/ live and Bob receives Alice's chat message with seq and proof",
  },
  async (ctx) => {
    const { alice, bob } = await ensureMultiplayerRoom();
    ctx.assert.match(alice.id, /^u-[a-f0-9]{32}$/);
    ctx.assert.match(bob.id, /^u-[a-f0-9]{32}$/);
    ctx.assert.notEqual(alice.id, bob.id);

    const chatIdx = bob.wsRecv.length;
    await alice.page.locator("#talk").click();
    await alice.page.locator("#compose input").fill("Hello Bob from Reception!");
    await alice.page.locator("#compose button").filter({ hasText: "Send" }).click();
    await alice.page.locator("#compose").waitFor({ state: "hidden" });

    const chatFrame = await waitForWsMatch(
      bob,
      chatIdx,
      (m) => m.type === "chat" && m.player?.id === alice.id && m.text === "Hello Bob from Reception!",
    );
    ctx.assert.ok(chatFrame, "Bob must receive Alice's live chat WS frame");
    ctx.assert.equal(Number.isInteger(chatFrame.seq), true);
    ctx.assert.equal(typeof chatFrame.proof, "string");
    await bob.page.locator("#spoken").filter({ hasText: "Hello Bob from Reception!" }).waitFor({ state: "visible" });

    const alicePos = await getPos(alice.page);
    const bobPos = await getPos(bob.page);
    const aliceMembers = Number(alicePos.status.match(/Online · (\d+)/)?.[1] ?? 0);
    const bobMembers = Number(bobPos.status.match(/Online · (\d+)/)?.[1] ?? 0);
    ctx.assertOracle("ORA-AVATAR-CHAT", { sanitizedText: chatFrame.text });
    ctx.assertOracle("ORA-WORLD-AUTH", {
      clientStates: [
        { room: alicePos.room, members: aliceMembers },
        { room: bobPos.room, members: bobMembers },
      ],
    });
  },
);

defineSuperCase(
  {
    id: "T4-MO-02",
    feature: "A4-A03",
    tier: 4,
    milestone: "m5",
    oracle: ["ORA-WORLD-AUTH", "ORA-AVATAR-CHAT"],
    title: "Alice performs wave/dance gestures and walks East; Bob receives live pose updates",
  },
  async (ctx) => {
    const { alice, bob } = await ensureMultiplayerRoom();
    for (const [label, expectedEmote] of [
      ["wave", "wave"],
      ["dance", "dance"],
    ]) {
      const startIdx = bob.wsRecv.length;
      await alice.page.locator("#menu").click();
      await alice.page.locator("#panel[open]").waitFor({ state: "visible" });
      try {
        await alice.page.locator("#panel").getByRole("button", { name: label, exact: true }).click();
      } finally {
        if (await alice.page.locator("#panel").isVisible()) {
          await alice.page.locator("#exit").click();
        }
      }
      await alice.page.locator("#panel").waitFor({ state: "hidden" });

      const emoteMsg = await waitForWsMatch(bob, startIdx, (m) => {
        if (m.type === "pose" && m.player?.id === alice.id && m.player?.emote === expectedEmote) return true;
        if (m.type === "poses" && Array.isArray(m.players)) {
          return m.players.some((p) => p.id === alice.id && p.emote === expectedEmote);
        }
        return false;
      });
      ctx.assert.ok(emoteMsg, `Bob must observe Alice's '${expectedEmote}' gesture live`);
    }

    const moveIdx = bob.wsRecv.length;
    await walkAxis(alice.page, "x", -410);
    const alicePos = await getPos(alice.page);

    const movedMsg = await waitForWsMatch(bob, moveIdx, (m) => {
      if (m.type === "pose" && m.player?.id === alice.id && Math.abs(m.player?.x - alicePos.x) <= 2) return true;
      if (m.type === "poses" && Array.isArray(m.players)) {
        return m.players.some((p) => p.id === alice.id && Math.abs(p.x - alicePos.x) <= 2);
      }
      return false;
    });
    ctx.assert.ok(movedMsg, "Bob must receive Alice's eastward position update");
    const bobSeenAlice =
      movedMsg.type === "pose"
        ? movedMsg.player
        : movedMsg.players.find((p) => p.id === alice.id);
    ctx.assert.ok(bobSeenAlice, "Expected Alice entry in Bob's pose update");
    ctx.assertOracle("ORA-WORLD-AUTH", {
      clientStates: [{ x: Math.round(alicePos.x / 50) }, { x: Math.round(bobSeenAlice.x / 50) }],
    });
  },
);

defineSuperCase(
  {
    id: "T4-MO-03",
    feature: "A4-C04",
    tier: 4,
    milestone: "m5",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Arcade shutter gate refuses closing while Bob is inside, then succeeds once Bob exits",
  },
  async (ctx) => {
    const { target, alice, bob } = await ensureMultiplayerRoom();
    // Bob enters Arcade; Alice stands at Arcade shutter button (-304, 1880).
    await Promise.all([
      (async () => {
        await walkAxis(bob.page, "y", 3200);
        await walkAxis(bob.page, "x", 920);
        await walkAxis(bob.page, "y", 2240);
        await walkAxis(bob.page, "x", -795);
        await walkAxis(bob.page, "y", 1560);
      })(),
      (async () => {
        await walkAxis(alice.page, "y", 3200);
        await walkAxis(alice.page, "x", 920);
        await walkAxis(alice.page, "y", 2240);
        await walkAxis(alice.page, "x", -795);
        await walkAxis(alice.page, "y", 2020);
        await walkAxis(alice.page, "x", -304);
        await walkAxis(alice.page, "y", 1906);
      })(),
    ]);

    ctx.assert.equal((await getPos(bob.page)).room, "Arcade");
    await alice.page.locator("#hint").filter({ hasText: "Shutter" }).waitFor({ state: "visible" });
    const lineupBeforeMsg = [...alice.wsRecv]
      .reverse()
      .find((m) => (m.type === "welcome" && m.state) || (m.type === "edit" && m.key === "arcadeLineup" && !m.error));
    const lineupBefore =
      lineupBeforeMsg?.type === "welcome"
        ? (lineupBeforeMsg.state?.arcadeLineup?.rev ?? 0)
        : (lineupBeforeMsg?.rev ?? 0);
    const blockedIdx = alice.wsRecv.length;
    await alice.page.keyboard.press("x");

    await alice.page.locator("#hint").filter({ hasText: /Arcade closing · exit room/i }).waitFor({ state: "visible", timeout: 5000 });
    const closedWhileOccupied = alice.wsRecv
      .slice(blockedIdx)
      .some((m) => m.type === "edit" && m.key === "arcade" && m.value === true && !m.error);
    ctx.assert.equal(closedWhileOccupied, false);
    const probeWs = await openWebSocket(target, "/api/super/world", { origin: target.origin });
    let lineupAfter = lineupBefore;
    try {
      probeWs.sendJson({
        type: "hi",
        key: globalThis.crypto.randomUUID(),
        name: "LineupProbe",
        batch: 1,
        registry: 1,
        syncState: 1,
        reasons: 1,
      });
      const probeWelcome = await probeWs.nextJson("welcome");
      lineupAfter = probeWelcome.state?.arcadeLineup?.rev ?? 0;
    } finally {
      probeWs.close(1000, "done");
      await probeWs.waitForClose(4000).catch(() => null);
    }
    ctx.assertOracle("ORA-WORLD-AUTH", {
      roomOccupants: 1,
      gateClosed: closedWhileOccupied,
      rotationApplied: lineupAfter !== lineupBefore,
    });

    // Bob exits Arcade into Atrium; #28270 alarm auto-closes shutter once empty, then Alice reopens it.
    const closeIdx = alice.wsRecv.length;
    await walkAxis(bob.page, "y", 1950);
    ctx.assert.equal((await getPos(bob.page)).room, "Atrium");

    const closeMsg = await waitForWsMatch(alice, closeIdx, (m) => m.type === "edit" && m.key === "arcade" && !m.error);
    ctx.assert.ok(closeMsg, "Shutter should auto-close once Bob leaves Arcade");
    ctx.assert.equal(closeMsg.value, true);

    const openIdx = alice.wsRecv.length;
    await alice.page.keyboard.press("x");
    const openMsg = await waitForWsMatch(alice, openIdx, (m) => m.type === "edit" && m.key === "arcade" && !m.error);
    ctx.assert.ok(openMsg, "Shutter should reopen cleanly");
    ctx.assert.equal(openMsg.value, false);

    ctx.assertOracle("ORA-WORLD-AUTH", { roomOccupants: 0, gateClosed: openMsg.value === true, rotationApplied: false });
  },
);

defineSuperCase(
  {
    id: "T4-MO-04",
    feature: "A4-W02",
    tier: 4,
    milestone: "m5",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Custom named place denies Bob with 4004 password_invalid when given wrong password",
  },
  async (ctx) => {
    const { target, alice, bob } = await ensureMultiplayerRoom();
    const aliceWs = await openWebSocket(target, `/api/super/world?place=${alice.id}`, { cookie: alice.auth.cookie });
    try {
      aliceWs.sendJson({
        type: "hi",
        key: "11111111-1111-4111-8111-111111111111",
        expected: alice.id,
        place: alice.id,
        reasons: 1,
      });
      const w = await aliceWs.nextJson("welcome");
      let rev = w.place.rev;

      aliceWs.sendJson({
        type: "place",
        op: "configure",
        request: 1,
        rev,
        name: "Alice Lounge",
        public: true,
        allow: [],
        block: [],
      });
      const cfgReply = await aliceWs.nextJson((m) => m.type === "place" && m.request === 1);
      ctx.assert.equal(cfgReply.error, undefined);
      ctx.assert.equal(cfgReply.place.name, "Alice Lounge");
      rev = cfgReply.place.rev;

      aliceWs.sendJson({
        type: "place",
        op: "setPassword",
        request: 2,
        rev,
        password: "secret-pass-42",
      });
      const pwReply = await aliceWs.nextJson((m) => m.type === "place" && m.request === 2);
      ctx.assert.equal(pwReply.error, undefined);
      ctx.assert.equal(pwReply.place.passwordProtected, true);

      const bobBad = await openWebSocket(target, `/api/super/world?place=${alice.id}`, { cookie: bob.auth.cookie });
      bobBad.sendJson({
        type: "hi",
        key: "22222222-2222-4222-8222-222222222222",
        expected: bob.id,
        place: alice.id,
        password: "wrong-password",
        reasons: 1,
      });
      const denied = await bobBad.nextJson("denied");
      ctx.assert.equal(denied.reason, "password_invalid");
      const closed = await bobBad.waitForClose();
      ctx.assert.equal(closed.code, 4004);
      ctx.assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: closed.code === 1000 });
    } finally {
      aliceWs.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T4-MO-05",
    feature: "A4-W02",
    tier: 4,
    milestone: "m5",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Custom named place admits Bob with correct password and reports Alice Lounge metadata",
  },
  async (ctx) => {
    const { target, alice, bob } = await ensureMultiplayerRoom();
    const bobGood = await openWebSocket(target, `/api/super/world?place=${alice.id}`, { cookie: bob.auth.cookie });
    try {
      bobGood.sendJson({
        type: "hi",
        key: "22222222-2222-4222-8222-222222222223",
        expected: bob.id,
        place: alice.id,
        password: "secret-pass-42",
        reasons: 1,
      });
      const welcome = await bobGood.nextJson("welcome");
      ctx.assert.equal(welcome.place.name, "Alice Lounge");
      ctx.assert.equal(welcome.place.owner, alice.id);
      const people = Array.isArray(welcome.people) ? welcome.people : [];
      const npcs = people.filter((p) => String(p.id).startsWith("npc-"));
      const px = welcome.player?.x ?? 0;
      const py = welcome.player?.y ?? 0;
      ctx.assertOracle("ORA-ACCESS-ACL", { npcs, lockedRoomEntered: px >= 72 && px <= 840 && py >= 220 && py <= 780 });
    } finally {
      bobGood.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T4-MO-06",
    feature: "A4-W03",
    tier: 4,
    milestone: "m5",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Friends group admits mutual friend Bob, and block list strictly overrides allow/friends",
  },
  async (ctx) => {
    const { target, alice, bob } = await ensureMultiplayerRoom();
    // Establish mutual friendship through the real official-v1 friends hub via Alice/Bob place sockets.
    const alicePlace = await openWebSocket(target, `/api/super/world?place=${alice.id}`, { cookie: alice.auth.cookie });
    const bobPlace = await openWebSocket(target, `/api/super/world?place=${alice.id}`, { cookie: bob.auth.cookie });
    try {
      alicePlace.sendJson({
        type: "hi",
        key: "11111111-1111-4111-8111-111111111112",
        expected: alice.id,
        place: alice.id,
        reasons: 1,
      });
      const w = await alicePlace.nextJson("welcome");
      let rev = w.place.rev;

      alicePlace.sendJson({ type: "friends", request: 10, op: "request", peer: bob.id });
      const fr1 = await alicePlace.nextJson((m) => m.type === "friends" && m.request === 10);
      ctx.assert.equal(fr1.state === "requested" || fr1.state === "accepted", true);

      // Clear password and restrict to friends group.
      alicePlace.sendJson({ type: "place", op: "clearPassword", request: 1, rev });
      const cp = await alicePlace.nextJson((m) => m.type === "place" && m.request === 1);
      rev = cp.place.rev;
      alicePlace.sendJson({
        type: "place",
        op: "configure",
        request: 2,
        rev,
        name: "Friends Only",
        public: false,
        allow: [],
        block: [],
        groupId: "friends",
      });
      const cfg = await alicePlace.nextJson((m) => m.type === "place" && m.request === 2);
      ctx.assert.equal(cfg.place.groupId, "friends");
      rev = cfg.place.rev;

      // Bob accepts mutual friendship via his official room socket? Better: accept through bobPlace before entering!
      // Wait: Bob isn't admitted to alicePlace yet because he's not yet mutual friend. Use Bob's own place socket.
      const bobOwn = await openWebSocket(target, `/api/super/world?place=${bob.id}`, { cookie: bob.auth.cookie });
      try {
        bobOwn.sendJson({
          type: "hi",
          key: "22222222-2222-4222-8222-222222222224",
          expected: bob.id,
          place: bob.id,
          reasons: 1,
        });
        await bobOwn.nextJson("welcome");
        bobOwn.sendJson({ type: "friends", request: 11, op: "accept", peer: alice.id });
        const acc = await bobOwn.nextJson((m) => m.type === "friends" && m.request === 11);
        ctx.assert.equal(acc.state, "accepted");
      } finally {
        bobOwn.close(1000, "done");
      }

      // Now Bob is admitted to Alice's friends-only room.
      bobPlace.sendJson({
        type: "hi",
        key: "22222222-2222-4222-8222-222222222225",
        expected: bob.id,
        place: alice.id,
        reasons: 1,
      });
      const bobWel = await bobPlace.nextJson("welcome");
      ctx.assert.equal(bobWel.place.name, "Friends Only");

      // Block Bob -> must immediately evict Bob with 4004 even while still a mutual friend.
      alicePlace.sendJson({
        type: "place",
        op: "configure",
        request: 3,
        rev,
        name: "Friends Only",
        public: false,
        allow: [],
        block: [bob.id],
        groupId: "friends",
      });
      await alicePlace.nextJson((m) => m.type === "place" && m.request === 3);
      const kickClose = await bobPlace.waitForClose();
      ctx.assert.equal(kickClose.code, 4004);

      // Rejoin must still be denied with 'blocked'.
      const bobRetry = await openWebSocket(target, `/api/super/world?place=${alice.id}`, { cookie: bob.auth.cookie });
      bobRetry.sendJson({
        type: "hi",
        key: "22222222-2222-4222-8222-222222222226",
        expected: bob.id,
        place: alice.id,
        reasons: 1,
      });
      const denied = await bobRetry.nextJson("denied");
      ctx.assert.equal(denied.reason, "blocked");
      await bobRetry.waitForClose();

      ctx.assertOracle("ORA-ACCESS-ACL", {
        blockOverridesAllow: true,
        admitted: denied.reason !== "blocked" && kickClose.code !== 4004,
      });
    } finally {
      alicePlace.close(1000, "done");
      bobPlace.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T4-MO-07",
    feature: "A4-O02",
    tier: 4,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "Going offline switches Alice HUD to ○ Offline *",
  },
  async (ctx) => {
    const { alice } = await ensureMultiplayerRoom();
    await alice.context.setOffline(true);
    await alice.page.evaluate(() => window.dispatchEvent(new Event("offline")));
    await alice.page.locator("#status").filter({ hasText: "○ Offline *" }).waitFor({ state: "visible", timeout: 8000 });
    const statusText = (await alice.page.locator("#status").textContent())?.trim() || "";
    ctx.assert.equal(statusText, "○ Offline *");
    ctx.assertOracle("ORA-OFFLINE-SYNC", { offlinePlayBadge: statusText });
  },
);

defineSuperCase(
  {
    id: "T4-MO-08",
    feature: "A4-O02",
    tier: 4,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "Hide frozen players toggle hides offline peers and persists in profile storage",
  },
  async (ctx) => {
    const { alice } = await ensureMultiplayerRoom();
    await alice.page.locator("#menu").click();
    const hideBtn = alice.page.locator("#panel").getByRole("button", { name: "Hide frozen players", exact: true });
    ctx.assert.equal(await hideBtn.isVisible(), true);
    await hideBtn.click();
    const showBtn = alice.page.locator("#panel").getByRole("button", { name: "Show frozen players", exact: true });
    await showBtn.waitFor({ state: "visible" });
    await alice.page.locator("#exit").click();
    await alice.page.locator("#panel").waitFor({ state: "hidden" });

    const storedHide = await alice.page.evaluate(() => {
      for (let i = 0; i < localStorage.length; i += 1) {
        const k = localStorage.key(i);
        if (k && k.endsWith(".hide")) return JSON.parse(localStorage.getItem(k));
      }
      return null;
    });
    ctx.assert.equal(storedHide, true);
  },
);

defineSuperCase(
  {
    id: "T4-MO-09",
    feature: "A4-O03",
    tier: 4,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "Offline chat attempt shows 'Offline · message not sent' and never leaks to Bob",
  },
  async (ctx) => {
    const { alice, bob } = await ensureMultiplayerRoom();
    const bobChatIdx = bob.wsRecv.length;
    await alice.page.locator("#talk").click();
    await alice.page.locator("#compose input").fill("Offline secret draft");
    await alice.page.locator("#compose button").filter({ hasText: "Send" }).click();

    await alice.page.locator('#compose [role="alert"]').filter({ hasText: "Offline · message not sent" }).waitFor({ state: "visible" });
    await alice.page.locator("#cancel").click();
    await bob.page.waitForTimeout(300);
    const leaked = bob.wsRecv.slice(bobChatIdx).some((m) => m.type === "chat" && String(m.text).includes("Offline secret draft"));
    ctx.assert.equal(leaked, false);

    const statusText = (await alice.page.locator("#status").textContent())?.trim() || "";
    ctx.assertOracle("ORA-OFFLINE-SYNC", { offlinePlayBadge: statusText });
  },
);

defineSuperCase(
  {
    id: "T4-MO-10",
    feature: "A4-O03",
    tier: 4,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "Offline Warehouse tube stays in MAINTENANCE mode without teleporting",
  },
  async (ctx) => {
    const { target, browser } = await ensureMultiplayerRoom();
    const auth = await signInLaunchpad(target);
    const client = await createAuthedPage(browser, target, auth);
    try {
      await client.page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await client.page.locator("#status").filter({ hasText: /Online/ }).waitFor({ state: "visible", timeout: 25000 });
      await walkAxis(client.page, "y", 3200);
      await walkAxis(client.page, "x", 920);
      await walkAxis(client.page, "y", 2240);
      await walkAxis(client.page, "x", -795);
      await walkAxis(client.page, "y", 1310);
      await walkAxis(client.page, "x", -10);
      await walkAxis(client.page, "y", 10);
      await walkAxis(client.page, "x", 108);
      await walkAxis(client.page, "y", 34);

      await client.page.locator("#hint").filter({ hasText: "Map" }).waitFor({ state: "visible" });
      await client.page.keyboard.press("x");
      const map = client.page.locator("#panel .freight");
      await map.waitFor({ state: "visible" });

      // Go offline while standing at the vector map pillar, then try Go to (0,0).
      await client.context.setOffline(true);
      await client.page.evaluate(() => window.dispatchEvent(new Event("offline")));
      await client.page.locator("#status").filter({ hasText: "○ Offline *" }).waitFor({ state: "visible" });

      await map.getByRole("button", { name: "Go", exact: true }).click();
      const statusText = (await map.getByRole("status").textContent())?.trim() || "";
      ctx.assert.equal(statusText, "MAINTENANCE");
      const pos = await getPos(client.page);
      ctx.assert.equal(Math.hypot(pos.x - 108, pos.y - 34) < 35, true);

      ctx.assertOracle("ORA-OFFLINE-SYNC", {
        offlineTubeAttempt: true,
        tubeBanner: statusText,
        teleported: Math.hypot(pos.x - 108, pos.y - 34) >= 35,
      });
    } finally {
      await client.context.close().catch(() => null);
    }
  },
);

defineSuperCase(
  {
    id: "T4-MO-11",
    feature: "A4-O01",
    tier: 4,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "Route journal configures retention and requires two-step confirmation before clearing",
  },
  async (ctx) => {
    const { alice } = await ensureMultiplayerRoom();
    await alice.page.locator("#menu").click();
    await alice.page.locator("#panel").getByRole("button", { name: "Route journal", exact: true }).click();
    await alice.page.locator("#title").filter({ hasText: "Route journal" }).waitFor({ state: "visible" });

    await alice.page.locator('#panel input[aria-label="Retention days"]').fill("14");
    await alice.page.locator('#panel input[aria-label="Maximum local pages"]').fill("64");
    await alice.page.locator("#panel").getByRole("button", { name: "Save retention", exact: true }).click();
    await alice.page.locator("#panel p").filter({ hasText: "Retention saved (64 pages, 14d)." }).waitFor({ state: "visible" });

    const clearBtn = alice.page.locator("#panel").getByRole("button", { name: "Clear local journal", exact: true });
    await clearBtn.click();
    const confirmBtn = alice.page.locator("#panel").getByRole("button", { name: "Confirm local clear", exact: true });
    await confirmBtn.waitFor({ state: "visible" });
    const confirmVisible = await confirmBtn.isVisible();
    await confirmBtn.click();
    await alice.page.locator("#panel p").filter({ hasText: /Private archive, contacts and blocks unchanged/ }).waitFor({ state: "visible" });

    ctx.assertOracle("ORA-OFFLINE-SYNC", { clearWithUnsynced: true, clearUnsyncedWarned: confirmVisible });
    await alice.page.locator("#exit").click();
    await alice.page.locator("#panel").waitFor({ state: "hidden" });
  },
);

defineSuperCase(
  {
    id: "T4-MO-12",
    feature: "A4-O04",
    tier: 4,
    milestone: "m5",
    oracle: ["ORA-OFFLINE-SYNC", "ORA-WORLD-AUTH"],
    title: "Invalid offline catchUp path triggers server recover, #recover Go back online, and Reconnect dialog",
  },
  async (ctx) => {
    const { target, browser } = await ensureMultiplayerRoom();
    const auth = await signInLaunchpad(target);
    const client = await createAuthedPage(browser, target, auth);
    try {
      await client.page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await client.page.locator("#status").filter({ hasText: /Online/ }).waitFor({ state: "visible", timeout: 25000 });
      const welcome = client.wsRecv.find((m) => m.type === "welcome");
      const actorId = welcome.player.id;

      // Navigate to same-origin /version (no sync.mjs pagehide listener) to write a stale offline route
      // crossing the Reception wall (y=2640, x=-550 -> blocked!) so real SuperWorld rejects catchUp on reopen.
      const anchor = { x: welcome.player.x, y: welcome.player.y, n: welcome.n };
      await client.page.goto(`${target.origin}/version`, { waitUntil: "domcontentloaded" });
      await client.page.evaluate(
        ({ scopeId, superId, anchorPoint }) => {
          const targetKey = `super.${scopeId}.room.v1`;
          const points = [];
          for (let i = 1; i <= 16; i += 1) {
            points.push({ x: anchorPoint.x, y: anchorPoint.y - i * 20, ms: 100, n: anchorPoint.n + i });
          }
          const saved = JSON.parse(localStorage.getItem(targetKey) || "{}");
          saved.anchor = anchorPoint;
          saved.motion = { actor: superId, points, hold: false };
          localStorage.setItem(targetKey, JSON.stringify(saved));
        },
        { scopeId: client.auth.actorId, superId: actorId, anchorPoint: anchor },
      );

      const recStart = client.wsRecv.length;
      await client.page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      await client.page.locator("#recover").waitFor({ state: "visible", timeout: 15000 });
      const recoverMsg = await waitForWsMatch(client, recStart, (m) => m.type === "recover", 8000);
      ctx.assert.ok(recoverMsg, "Expected real server recover frame for wall-crossing offline path");
      const recoverLabel = (await client.page.locator("#recover").textContent())?.trim() || "";
      ctx.assert.equal(recoverLabel, "Go back online");

      // Open Reconnect dialog -> Stay offline keeps #recover visible.
      await client.page.locator("#recover").click();
      await client.page.locator("#title").filter({ hasText: "Reconnect" }).waitFor({ state: "visible" });
      await client.page.locator("#panel").getByRole("button", { name: "Stay offline", exact: true }).click();
      await client.page.locator("#panel").waitFor({ state: "hidden" });
      ctx.assert.equal(await client.page.locator("#recover").isVisible(), true);

      // Reopen Reconnect dialog -> Return online reconciles back to server anchor.
      await client.page.locator("#recover").click();
      await client.page.locator("#panel").getByRole("button", { name: "Return online", exact: true }).click();
      await client.page.locator("#recover").waitFor({ state: "hidden", timeout: 8000 });
      await client.page.locator("#status").filter({ hasText: /Online/ }).waitFor({ state: "visible", timeout: 8000 });

      const restoredPos = await getPos(client.page);
      ctx.assertOracle("ORA-OFFLINE-SYNC", {
        illegalOfflinePath: true,
        reconcileStatus: recoverMsg?.type === "recover" ? "conflict" : "ok",
        resetPromptText: recoverLabel,
      });
      ctx.assertOracle("ORA-WORLD-AUTH", {
        reconnected: true,
        restoredState: { x: restoredPos.x, y: restoredPos.y },
        expectedState: { x: welcome.player.x, y: welcome.player.y },
      });
    } finally {
      await client.context.close().catch(() => null);
    }
  },
);

defineSuperCase(
  {
    id: "T4-MO-13",
    feature: "A3-01",
    tier: 4,
    milestone: "m5",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Universal id.run/v1 lifecycle records start, play tick, pause, next_tick, resume, setting, checkpoint, and end",
  },
  async (ctx) => {
    const { target, alice } = await ensureMultiplayerRoom();
    const runId = `t4run_${Date.now().toString(36)}_${crypto.randomUUID().slice(0, 8)}`;
    const t0 = Date.now() - 2000;
    const settings = { difficulty: "standard", speed: 1 };
    const nextSettings = { difficulty: "hard", speed: 2 };
    const nextSettingsHash = await sha256HexBytes(new TextEncoder().encode(canonicalJson(nextSettings)));

    const header = {
      format: "id.run/v1",
      runId,
      appId: "driftline",
      appVersion: "1.0.0",
      buildSha256: "a".repeat(64),
      modeRoot: "player",
      seed: "42",
      settings,
      startedAt: t0,
      participants: [{ seat: 1, playerId: alice.id, name: "Alice" }],
      offline: false,
      consent: { privateArchive: true, publicGraph: true },
    };

    const startRes = await httpFetch(target, "/try/runs/start", {
      method: "POST",
      headers: { ...alice.auth.headers, "content-type": "application/json" },
      body: JSON.stringify({ header }),
    });
    ctx.assert.equal(startRes.status, 200);
    const startData = await startRes.json();
    ctx.assert.equal(startData.ok, true);

    const frameBatch = [
      { seq: 1, kind: "start", dtMs: 0, nowMs: t0, seat: 1, payload: { paused: false } },
      { seq: 2, kind: "tick", mode: "play", dtMs: 16, nowMs: t0 + 16, seat: 1, payload: { interval: 16, now: t0 + 16 } },
      { seq: 3, kind: "pause", dtMs: 10, nowMs: t0 + 26, seat: 1, payload: {} },
    ];
    const b1 = await httpFetch(target, `/try/runs/${runId}/frames`, {
      method: "POST",
      headers: { ...alice.auth.headers, "content-type": "application/json" },
      body: JSON.stringify({ frames: frameBatch }),
    });
    ctx.assert.equal(b1.status, 200);

    // Play tick while paused must be rejected with HTTP 409!
    const badTick = await httpFetch(target, `/try/runs/${runId}/frames`, {
      method: "POST",
      headers: { ...alice.auth.headers, "content-type": "application/json" },
      body: JSON.stringify({
        frames: [{ seq: 4, kind: "tick", mode: "play", dtMs: 16, nowMs: t0 + 42, seat: 1, payload: {} }],
      }),
    });
    ctx.assert.equal(badTick.status, 409);

    const frameBatch2 = [
      { seq: 4, kind: "tick", mode: "next_tick", dtMs: 16, nowMs: t0 + 42, seat: 1, payload: { interval: 16, now: t0 + 42 } },
      { seq: 5, kind: "resume", dtMs: 8, nowMs: t0 + 50, seat: 1, payload: {} },
      { seq: 6, kind: "setting", dtMs: 4, nowMs: t0 + 54, seat: 1, payload: { settings: nextSettings, settingsHash: nextSettingsHash } },
      { seq: 7, kind: "checkpoint", dtMs: 10, nowMs: t0 + 64, seat: 1, stateHash: "b".repeat(64), payload: {} },
      { seq: 8, kind: "end", dtMs: 16, nowMs: t0 + 80, seat: 1, stateHash: "c".repeat(64), payload: { app_result: { score: 320, metric: "points" } } },
    ];
    const b2 = await httpFetch(target, `/try/runs/${runId}/frames`, {
      method: "POST",
      headers: { ...alice.auth.headers, "content-type": "application/json" },
      body: JSON.stringify({ frames: frameBatch2 }),
    });
    ctx.assert.equal(b2.status, 200);
    const b2Data = await b2.json();
    ctx.assert.equal(b2Data.nextSeq, 9);
    ctx.assert.equal(b2Data.run.nextTickAssisted, true);

    lastRun = { runId, header, frames: [...frameBatch, ...frameBatch2] };
    ctx.assertOracle("ORA-RUN-REPLAY", {
      header,
      frames: lastRun.frames,
      pausedPlayTickRejected: badTick.status === 409,
    });
  },
);

defineSuperCase(
  {
    id: "T4-MO-14",
    feature: "A3-02",
    tier: 4,
    milestone: "m5",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Run verify succeeds and /try/r2/public/run/:id serves byte-exact digest-checked bundle",
  },
  async (ctx) => {
    const { target, alice } = await ensureMultiplayerRoom();
    ctx.assert.ok(lastRun?.runId, "Prior run must exist");

    const verifyRes = await httpFetch(target, `/try/runs/${lastRun.runId}/verify`, {
      method: "POST",
      headers: { ...alice.auth.headers, "content-type": "application/json" },
      body: "{}",
    });
    ctx.assert.equal(verifyRes.status, 200);
    const verified = await verifyRes.json();
    ctx.assert.equal(verified.ok, true);
    ctx.assert.equal(verified.nextTickAssisted ?? verified.run?.nextTickAssisted, true);

    const runRes = await httpFetch(target, `/try/runs/${lastRun.runId}?format=json`, { method: "GET" });
    ctx.assert.equal(runRes.status, 200);
    const rawBytes = new Uint8Array(await runRes.arrayBuffer());
    const digest = await sha256HexBytes(rawBytes);

    const pubRes = await httpFetch(target, `/try/r2/public/run/${lastRun.runId}?digest=${digest}`, { method: "GET" });
    ctx.assert.equal(pubRes.status, 200);
    const pubBytes = new Uint8Array(await pubRes.arrayBuffer());
    const pubDigest = await sha256HexBytes(pubBytes);
    ctx.assert.equal(pubDigest, digest);

    const mismatchRes = await httpFetch(target, `/try/r2/public/run/${lastRun.runId}?digest=${"0".repeat(64)}`, {
      method: "GET",
    });
    ctx.assert.equal(mismatchRes.status, 409);

    ctx.assertOracle("ORA-RUN-REPLAY", { liveStateHash: digest, replayStateHash: pubDigest });
  },
);

defineSuperCase(
  {
    id: "T4-MO-15",
    feature: "A3-05",
    tier: 4,
    milestone: "m5",
    oracle: ["ORA-RANK-TRUST"],
    title: "League API isolates cohorts, step-assisted runs, offline asterisk rows, and Pool veto",
  },
  async (ctx) => {
    const { target, alice } = await ensureMultiplayerRoom();
    const scope = "super-e2e-walkthrough";
    const postLeague = (query, body) =>
      httpFetch(target, `/try/league/api${query}`, {
        method: "POST",
        headers: { ...alice.auth.headers, "content-type": "application/json" },
        body: JSON.stringify(body),
      });

    const profRes = await postLeague(`?scope=${scope}`, { action: "profile", name: "Alice", avatar: "fox" });
    ctx.assert.equal(profRes.status, 200);

    ctx.assert.equal((await postLeague(`?scope=${scope}`, { action: "score", score: 150, cohort: "hard-mode" })).status, 200);
    ctx.assert.equal((await postLeague(`?scope=${scope}`, { action: "score", score: 200, nextTickAssisted: true })).status, 200);
    ctx.assert.equal((await postLeague(`?scope=${scope}`, { action: "score", score: 300, offline: true })).status, 200);

    const cohortRes = await httpFetch(target, `/try/league/api?scope=${scope}&cohort=hard-mode&trust=self_reported`, { method: "GET" });
    ctx.assert.equal(cohortRes.status, 200);
    const cohortBody = await cohortRes.json();
    ctx.assert.equal(cohortBody.rows.some((r) => r.score === 150 && r.cohort === "hard-mode"), true);
    ctx.assertOracle("ORA-RANK-TRUST", { rows: cohortBody.rows, queryCohort: "hard-mode", includeOffline: false });

    const stepRes = await httpFetch(target, `/try/league/api?scope=${scope}&trust=step_assisted`, { method: "GET" });
    ctx.assert.equal(stepRes.status, 200);
    const stepBody = await stepRes.json();
    ctx.assert.equal(stepBody.rows.some((r) => r.score === 200 && r.nextTickAssisted === true), true);

    const offRes = await httpFetch(target, `/try/league/api?scope=${scope}&trust=offline&includeOffline=true`, { method: "GET" });
    ctx.assert.equal(offRes.status, 200);
    const offBody = await offRes.json();
    ctx.assert.equal(offBody.rows.some((r) => r.score === 300 && r.trust === "offline"), true);
    const normalizedOffline = offBody.rows.map((r) => ({ ...r, title: r.displayName || "" }));
    ctx.assertOracle("ORA-RANK-TRUST", { rows: normalizedOffline, includeOffline: true, requireAsteriskForOffline: true });

    const poolPost = await postLeague("?scope=super-backroom-pool", { action: "score", score: 999 });
    ctx.assert.equal(poolPost.status, 403);
    const poolBody = await poolPost.json();
    ctx.assertOracle("ORA-RANK-TRUST", { appId: "super-backroom-pool", writeResponse: poolBody, status: poolPost.status, tampered: true });
  },
);

defineSuperCase(
  {
    id: "T4-MO-16",
    feature: "A3-04",
    tier: 4,
    milestone: "m5",
    oracle: ["ORA-RUN-REPLAY", "ORA-A11Y-MOBILE"],
    title: "Standalone /try/runs/:id?format=html replay viewer exposes Play/Pause, Next Tick, scrubber, and exports",
  },
  async (ctx) => {
    const { target, browser } = await ensureMultiplayerRoom();
    ctx.assert.ok(lastRun?.runId, "Prior run must exist");
    const context = await browser.newContext({ ignoreHTTPSErrors: true, serviceWorkers: "block", viewport: { width: 1280, height: 800 } });
    const page = await context.newPage();
    try {
      await page.goto(`${target.origin}/try/runs/${lastRun.runId}?format=html`, { waitUntil: "domcontentloaded" });
      await page.locator("#replay-panel").waitFor({ state: "visible", timeout: 15000 });
      await page.locator("#replay-frame-detail").filter({ hasText: /start/i }).waitFor({ state: "visible", timeout: 15000 });

      for (const id of [
        "#replay-play",
        "#replay-step",
        "#replay-scrubber",
        "#replay-export-json",
        "#replay-export-pack",
        "#replay-export-html",
      ]) {
        ctx.assert.equal(await page.locator(id).isVisible(), true, `Missing ${id}`);
      }

      const scrubber = page.locator("#replay-scrubber");
      const beforeVal = Number(await scrubber.inputValue());
      await page.locator("#replay-step").click();
      await page.waitForFunction(
        (prev) => Number(document.querySelector("#replay-scrubber")?.value) > prev,
        beforeVal,
        { timeout: 8000 },
      );
      const afterVal = Number(await scrubber.inputValue());
      ctx.assert.equal(afterVal > beforeVal, true);

      // Toggle Play -> Pause cleanly.
      await page.locator("#replay-play").click();
      await page.waitForTimeout(150);
      if (((await page.locator("#replay-play").textContent()) || "").includes("Pause")) {
        await page.locator("#replay-play").click();
      }

      const controlsVisible =
        (await page.locator("#replay-play").isVisible()) &&
        (await page.locator("#replay-step").isVisible()) &&
        (await page.locator("#replay-scrubber").isVisible());
      ctx.assertOracle("ORA-RUN-REPLAY", { header: lastRun.header, frames: lastRun.frames });
      ctx.assertOracle("ORA-A11Y-MOBILE", {
        controlsVisible,
        ariaLabeled: Boolean(await scrubber.getAttribute("aria-label")),
      });
    } finally {
      await context.close().catch(() => null);
    }
  },
);

defineSuperCase(
  {
    id: "T4-MO-17",
    feature: "A3-04",
    tier: 4,
    milestone: "m5",
    oracle: ["ORA-RUN-REPLAY", "ORA-LIVE-DEPLOY"],
    title: "Launchpad player /try/player/ mounts replay viewer and public replay library loads with zero errors",
  },
  async (ctx) => {
    const { target, browser, alice, bob } = await ensureMultiplayerRoom();
    const context = await browser.newContext({ ignoreHTTPSErrors: true, serviceWorkers: "block", viewport: { width: 1280, height: 800 } });
    const page = await context.newPage();
    const pageErrors = [];
    const consoleErrors = [];
    const failedAssets = [];
    page.on("pageerror", (e) => pageErrors.push(e.message));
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
    try {
      const replaysNav = await page.goto(`${target.origin}/try/player/replays/`, { waitUntil: "domcontentloaded" });
      ctx.assert.equal(replaysNav?.status(), 200);
      await page.locator("summary").getByText("How trust works", { exact: true }).click();
      await page.locator("#public-key").filter({ hasText: /^[a-f0-9]{64}$/ }).waitFor({ state: "visible", timeout: 10000 });
      await page.locator("#local > summary").click();
      await page.locator("#pin").waitFor({ state: "visible", timeout: 10000 });
      await page.locator("#open-peer").waitFor({ state: "visible", timeout: 10000 });

      const libRes = await httpFetch(target, "/try/player/replays/", { method: "GET" });
      ctx.assert.equal(libRes.status, 200);
      const playerNav = await page.goto(`${target.origin}/try/player/?app=asteroids`, { waitUntil: "domcontentloaded" });
      ctx.assert.equal(playerNav?.status(), 200);
      try {
        await page.locator("body[data-state=ready] #replay-panel").waitFor({ state: "attached", timeout: 15000 });
        const options = page.getByRole("button", { name: "Options", exact: true });
        if (await options.isVisible()) await options.click();
        await page.locator("#replay-panel > summary").click({ timeout: 10000 });
      } catch (error) {
        const assets = failedAssets.map(({ url, status }) => `${status} ${new URL(url).pathname}`);
        const player = await page.locator("body").evaluate((body) => ({
          state: body.dataset.state,
          cabinet: body.dataset.cabinet,
          status: body.querySelector("#status")?.textContent,
        }));
        throw new Error(`Player replay panel did not open: ${JSON.stringify({ player, pageErrors, consoleErrors, assets })}`, { cause: error });
      }
      await page.locator("#replay-play").waitFor({ state: "visible", timeout: 10000 });
      await page.locator("#replay-step").waitFor({ state: "visible" });
      await page.locator("#replay-scrubber").waitFor({ state: "visible" });
      await page.locator("#replay-export-json").waitFor({ state: "visible" });

      ctx.assert.deepEqual(pageErrors, []);
      ctx.assert.deepEqual(consoleErrors, []);
      ctx.assert.deepEqual(failedAssets, []);
      ctx.assert.deepEqual(alice.pageErrors, []);
      ctx.assert.deepEqual(bob.pageErrors, []);

      ctx.assert.ok(lastRun?.header && lastRun?.frames, "Prior run must exist");
      ctx.assertOracle("ORA-RUN-REPLAY", { header: lastRun.header, frames: lastRun.frames });
      ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: playerNav?.status() ?? libRes.status, assetErrors: failedAssets });
    } finally {
      await context.close().catch(() => null);
    }
  },
);
