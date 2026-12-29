import { createHash } from "node:crypto";
import {
  acquireTarget,
  httpFetch,
  openBrowserSession,
  openWebSocket,
  signInLaunchpad,
} from "../harness/clients.mjs";
import { defineSuperCase, onSuiteCleanup } from "../harness/oracles.mjs";

// Lazy single shared Miniflare target & Playwright browser per suite file.
let sharedTargetPromise = null;
let sharedBrowserSession = null;

async function getTarget() {
  if (!sharedTargetPromise) {
    sharedTargetPromise = acquireTarget();
  }
  return sharedTargetPromise;
}

async function getSharedBrowser(target) {
  if (!sharedBrowserSession) {
    sharedBrowserSession = await openBrowserSession(target, {
      viewport: { width: 1280, height: 800 },
      defaultTimeoutMs: 12000,
    });
  }
  return sharedBrowserSession.browser;
}

async function withFreshPage(target, opts, fn) {
  const browser = await getSharedBrowser(target);
  const context = await browser.newContext({
    ignoreHTTPSErrors: true,
    serviceWorkers: "block",
    viewport: opts.viewport ?? { width: 1280, height: 800 },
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
  page.setDefaultTimeout(12000);
  const pageErrors = [];
  const consoleErrors = [];
  const failedAssets = [];
  page.on("pageerror", (err) => pageErrors.push(err.message));
  page.on("console", (msg) => {
    if (msg.type() === "error") consoleErrors.push(msg.text());
  });
  page.on("response", (res) => {
    if (res.status() >= 400) {
      failedAssets.push({ url: res.url(), status: res.status(), type: res.request().resourceType() });
    }
  });
  try {
    return await fn({ context, page, pageErrors, consoleErrors, failedAssets });
  } finally {
    await context.close();
  }
}

onSuiteCleanup(async () => {
  const session = sharedBrowserSession;
  sharedBrowserSession = null;
  if (session) {
    await session.close();
  }
  if (sharedTargetPromise) {
    const target = await sharedTargetPromise;
    sharedTargetPromise = null;
    await target.dispose();
  }
});

// Pure test-local helpers (zero production imports).
function sha256Hex(data) {
  return createHash("sha256").update(data).digest("hex");
}

function canonicalJson(value) {
  if (value === null || typeof value === "boolean" || typeof value === "number" || typeof value === "string") {
    return JSON.stringify(value);
  }
  if (Array.isArray(value)) {
    return "[" + value.map(canonicalJson).join(",") + "]";
  }
  const keys = Object.getOwnPropertyNames(value).sort();
  return "{" + keys.map((k) => JSON.stringify(k) + ":" + canonicalJson(value[k])).join(",") + "}";
}

function settingsDigest(settings) {
  return sha256Hex(canonicalJson(settings));
}

function makeRunId(tag) {
  const suffix = crypto.randomUUID().replaceAll("-", "").slice(0, 12);
  return `t3-prl-${tag}-${suffix}`;
}

function jsonHeaders(target, account, extra = {}) {
  return {
    origin: target.origin,
    "content-type": "application/json",
    ...(account ? { cookie: account.cookie } : {}),
    ...extra,
  };
}

function parseCspDirectives(headerValue) {
  const directives = new Map();
  if (typeof headerValue !== "string") return directives;
  for (const part of headerValue.split(";")) {
    const tokens = part.trim().split(/\s+/).filter(Boolean);
    if (tokens.length === 0) continue;
    directives.set(tokens[0].toLowerCase(), tokens.slice(1));
  }
  return directives;
}

// Independent opaque-box reference model of the published Rally ruleset for hash checking.
const RALLY_DURATION = 24 * 60;
const RALLY_RAIL = 26;
const RALLY_LINE = 312;
const RALLY_ARC = 120;
const RALLY_SPEED = 3.4;
const clamp = (x, a, b) => Math.max(a, Math.min(x, b));

function rallyInit(seed = 0) {
  const n = Number(seed);
  return {
    seed: n,
    tick: 0,
    x: 240,
    y: RALLY_LINE - 15,
    vx: n % 2 ? -1.25 : 1.25,
    vy: -RALLY_SPEED,
    pad: 240,
    score: 0,
    lives: 3,
    returns: 0,
    chain: 0,
    spark: -100,
  };
}

function rallyOver(s) {
  return s.lives === 0 || s.tick >= RALLY_DURATION;
}

function rallyStep(s, input = {}) {
  if (rallyOver(s)) return s;
  const r = { ...s, tick: s.tick + 1 };
  const reach = Math.max(32, 53 - s.returns * 1.2);
  const move = input.target == null ? (input.direction || 0) * 7 : clamp(input.target - s.pad, -9, 9);
  r.pad = clamp(s.pad + move, RALLY_RAIL + reach, 480 - RALLY_RAIL - reach);
  r.x += r.vx;
  r.y += r.vy;
  if (r.x < RALLY_RAIL || r.x > 480 - RALLY_RAIL) {
    r.x = clamp(r.x, RALLY_RAIL, 480 - RALLY_RAIL);
    r.vx = -r.vx;
  }
  if (r.y < 55) {
    r.y = 55;
    r.vy = -r.vy;
  }
  const hoopX = 240 + Math.round(146 * Math.sin(((r.seed % 300) + r.tick) * 0.028));
  if ((s.y < RALLY_ARC) !== (r.y < RALLY_ARC) && Math.abs(r.x - hoopX) < 34) {
    r.score += 4;
    r.spark = r.tick;
  }
  if (r.y >= RALLY_LINE && s.y < RALLY_LINE && Math.abs(r.x - r.pad) <= reach + 6) {
    const slice = clamp((r.x - r.pad) / reach, -1, 1);
    r.vx = clamp(slice * 3.9 + move * 0.15, -4.75, 4.75);
    r.vy = -Math.min(6, RALLY_SPEED + ++r.returns * 0.23);
    r.y = RALLY_LINE;
    r.score += Math.min(5, ++r.chain);
  }
  if (r.y >= 355) {
    r.lives -= 1;
    r.chain = 0;
    r.x = r.pad;
    r.y = RALLY_LINE - 15;
    r.vy = -RALLY_SPEED;
    r.vx = r.x > 240 ? -1.6 : 1.6;
  }
  return r;
}

function buildRallyFrames({ seed, ticks, startedAt, startPaused = false, nextTickSteps = 0, offline = false, corruptStep = null, settingsChangeAt = null, restartAt = null }) {
  let state = rallyInit(seed);
  let curInput = {};
  let seq = 1;
  let now = startedAt;
  const frames = [];
  let updateIdx = 0;

  frames.push({
    seq: seq++,
    kind: "start",
    dtMs: 0,
    nowMs: now,
    seat: 0,
    offline,
    payload: { paused: startPaused },
    stateHash: sha256Hex(canonicalJson(state)),
  });

  if (startPaused && nextTickSteps > 0) {
    for (let i = 0; i < nextTickSteps; i++) {
      state = rallyStep(state, curInput);
      updateIdx += 1;
      now += 16;
      frames.push({
        seq: seq++,
        kind: "tick",
        mode: "next_tick",
        dtMs: 16,
        nowMs: now,
        seat: 0,
        offline,
        payload: { interval: 16, now },
        stateHash: sha256Hex(canonicalJson(state)),
      });
    }
    now += 16;
    frames.push({
      seq: seq++,
      kind: "resume",
      dtMs: 16,
      nowMs: now,
      seat: 0,
      offline,
      payload: {},
    });
  } else if (startPaused) {
    now += 16;
    frames.push({
      seq: seq++,
      kind: "resume",
      dtMs: 16,
      nowMs: now,
      seat: 0,
      offline,
      payload: {},
    });
  }

  for (let k = 0; k < ticks; k++) {
    if (settingsChangeAt === k) {
      const nextSettings = { hz: 60, mode: "adjusted" };
      now += 1;
      frames.push({
        seq: seq++,
        kind: "setting",
        dtMs: 1,
        nowMs: now,
        seat: 0,
        offline,
        payload: { settings: nextSettings, settingsHash: settingsDigest(nextSettings) },
        stateHash: sha256Hex(canonicalJson(state)),
      });
    }
    if (restartAt === k) {
      state = rallyInit(seed);
      curInput = {};
      now += 1;
      frames.push({
        seq: seq++,
        kind: "restart",
        dtMs: 1,
        nowMs: now,
        seat: 0,
        offline,
        payload: { paused: false },
        stateHash: sha256Hex(canonicalJson(state)),
      });
    }
    const dir = (k % 3) - 1;
    // Matches adaptRunGuest: input sets pending control; tick advances state.
    curInput = { direction: dir };
    updateIdx += 1;
    now += 1;
    frames.push({
      seq: seq++,
      kind: "input",
      dtMs: 1,
      nowMs: now,
      seat: 1,
      offline,
      payload: { direction: dir },
      stateHash: sha256Hex(canonicalJson(state)),
    });
    state = rallyStep(state, curInput);
    updateIdx += 1;
    now += 16;
    let hash = sha256Hex(canonicalJson(state));
    if (corruptStep !== null && updateIdx === corruptStep) {
      hash = (hash[0] === "0" ? "1" : "0") + hash.slice(1);
    }
    frames.push({
      seq: seq++,
      kind: "tick",
      mode: "play",
      dtMs: 16,
      nowMs: now,
      seat: 0,
      offline,
      payload: { interval: 16, now },
      stateHash: hash,
    });
  }

  now += 1;
  frames.push({
    seq: seq++,
    kind: "end",
    dtMs: 1,
    nowMs: now,
    seat: 0,
    offline,
    payload: { reason: "complete", app_result: { score: state.score, metric: "points" } },
    stateHash: sha256Hex(canonicalJson(state)),
  });

  return { frames, finalState: state };
}

function oracleHeader(header) {
  if (typeof header.buildSha256 === "string" && /^[0-9a-f]{64}$/i.test(header.buildSha256)) {
    return header;
  }
  const { buildSha256: _ignored, ...rest } = header;
  return rest;
}

function buildGenericRun({ runId, appId, owner, settings, startedAt, publicGraph = true, offline = false, nextTick = false, score = 100, metric = "points", participants = null, paddingBytes = 0, modeRoot = "player" }) {
  const header = {
    format: "id.run/v1",
    runId,
    appId,
    appVersion: "1",
    buildSha256: appId === "rally" ? "rally-1" : sha256Hex(`build:${appId}`),
    modeRoot,
    seed: "42",
    settings,
    settingsHash: settingsDigest(settings),
    startedAt,
    participants: participants ?? [{ seat: 1, playerId: owner, actorType: "human" }],
    offline,
    consent: { privateArchive: true, publicGraph },
  };
  let seq = 1;
  let now = startedAt;
  const frames = [];
  frames.push({
    seq: seq++,
    kind: "start",
    dtMs: 0,
    nowMs: now,
    seat: 0,
    offline,
    payload: { paused: nextTick },
  });
  if (nextTick) {
    now += 16;
    frames.push({
      seq: seq++,
      kind: "tick",
      mode: "next_tick",
      dtMs: 16,
      nowMs: now,
      seat: 0,
      offline,
      payload: { interval: 16, now },
    });
    now += 16;
    frames.push({ seq: seq++, kind: "resume", dtMs: 16, nowMs: now, seat: 0, offline, payload: {} });
  }
  const padSteps = paddingBytes > 0 ? Math.ceil(paddingBytes / 240) : 1;
  for (let i = 0; i < padSteps; i++) {
    now += 16;
    frames.push({
      seq: seq++,
      kind: "input",
      dtMs: 16,
      nowMs: now,
      seat: 1,
      offline,
      payload: paddingBytes > 0
        ? { direction: (i % 3) - 1, note: "x".repeat(200) }
        : { direction: 1 },
    });
  }
  now += 16;
  frames.push({
    seq: seq++,
    kind: "tick",
    mode: "play",
    dtMs: 16,
    nowMs: now,
    seat: 0,
    offline,
    payload: { interval: 16, now },
  });
  now += 16;
  frames.push({
    seq: seq++,
    kind: "end",
    dtMs: 16,
    nowMs: now,
    seat: 0,
    offline,
    payload: { reason: "complete", app_result: { score, metric } },
  });
  return { header, frames };
}

async function uploadRun(target, account, header, frames) {
  const startRes = await httpFetch(target, "/try/runs/start", {
    method: "POST",
    headers: jsonHeaders(target, account),
    body: JSON.stringify(header),
  });
  const startJson = await startRes.json();
  if (startRes.status !== 200) {
    return { startRes, startJson, framesRes: null, framesJson: null };
  }
  const framesRes = await httpFetch(target, `/try/runs/${header.runId}/frames`, {
    method: "POST",
    headers: jsonHeaders(target, account),
    body: JSON.stringify({ frames }),
  });
  const framesJson = await framesRes.json();
  return { startRes, startJson, framesRes, framesJson };
}

async function leaguePost(target, account, query, body) {
  const res = await httpFetch(target, `/try/league/api?${query}`, {
    method: "POST",
    headers: jsonHeaders(target, account),
    body: JSON.stringify(body),
  });
  const json = await res.json();
  return { res, json };
}

async function connectWorld(target, account, { place = null, name = "Tester" } = {}) {
  const path = place ? `/api/super/world?place=${encodeURIComponent(place)}` : "/api/super/world";
  const ws = await openWebSocket(target, path, {
    cookie: account?.cookie,
    origin: target.origin,
  });
  const hello = {
    type: "hi",
    key: crypto.randomUUID(),
    name,
    batch: 1,
    syncState: 1,
    reasons: 1,
    ...(place ? { place, expected: superActorId(account) } : {}),
  };
  ws.sendJson(hello);
  const welcome = await ws.nextJson("welcome", 6000);
  const ack = await ws.nextJson((m) => m.type === "ack" && m.n === welcome.n, 6000);
  return {
    ws,
    welcome,
    pos: { x: ack.x, y: ack.y },
    n: ack.n,
    credit: 500,
    lastPoseAt: Date.now(),
    name,
  };
}

async function walkWaypoints(client, waypoints) {
  const speed = 380;
  for (const dest of waypoints) {
    while (Math.hypot(dest.x - client.pos.x, dest.y - client.pos.y) > 0.5) {
      const dx = dest.x - client.pos.x;
      const dy = dest.y - client.pos.y;
      const dist = Math.hypot(dx, dy);
      const stepDist = Math.min(dist, 300);
      const nx = Math.round((client.pos.x + (dx / dist) * stepDist) * 100) / 100;
      const ny = Math.round((client.pos.y + (dy / dist) * stepDist) * 100) / 100;
      const actualDist = Math.hypot(nx - client.pos.x, ny - client.pos.y);
      const needMs = Math.ceil((actualDist / speed) * 1000) + 50;
      const waited = Math.max(0, needMs - (Date.now() - client.lastPoseAt));
      if (waited > 0) await new Promise((r) => setTimeout(r, waited));
      const now = Date.now();
      const segMs = Math.min(1000, Math.max(needMs, now - client.lastPoseAt));
      client.n += 1;
      client.ws.sendJson({
        type: "pose",
        name: client.name,
        color: "#85daca",
        moving: true,
        points: [{ x: nx, y: ny, n: client.n, ms: segMs }],
      });
      const reply = await client.ws.nextJson((m) => (m.type === "ack" || m.type === "recover") && m.n >= 0, 6000);
      if (reply.type === "recover") {
        throw new Error(`walkWaypoints rejected at (${nx},${ny}) from (${client.pos.x},${client.pos.y})`);
      }
      client.pos = { x: reply.x, y: reply.y };
      client.n = reply.n;
      client.lastPoseAt = now;
    }
  }
}

function superActorId(account) {
  return "u-" + sha256Hex(`super:${account.actorId}`).slice(0, 32);
}

// ---------------------------------------------------------------------------
// Group 1: runs + mode: play vs next_tick + verify + league cohort/trust
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T3-PRL-01",
    feature: "A3-02",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY", "ORA-RANK-TRUST"],
    title: "Pairwise: clean rally play run verifies while next_tick rally run downgrades to self_reported",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const now = 1_700_100_000_000;
    const settings = { hz: 60, mode: "ranked" };

    // Clean continuous play run
    const cleanId = makeRunId("rly-clean");
    const cleanHeader = {
      format: "id.run/v1",
      runId: cleanId,
      appId: "rally",
      appVersion: "1",
      buildSha256: "rally-1",
      modeRoot: "super",
      seed: "11",
      settings,
      settingsHash: settingsDigest(settings),
      startedAt: now,
      participants: [{ seat: 1, playerId: alice.actorId }],
      offline: false,
      consent: { privateArchive: true, publicGraph: true },
    };
    const cleanFrames = buildRallyFrames({ seed: 11, ticks: 10, startedAt: now }).frames;
    const cleanUp = await uploadRun(target, alice, cleanHeader, cleanFrames);
    ctx.assert.equal(cleanUp.startRes.status, 200);
    ctx.assert.equal(cleanUp.framesRes.status, 200);

    const cleanVerRes = await httpFetch(target, `/try/runs/${cleanId}/verify`, {
      method: "POST",
      headers: jsonHeaders(target, alice),
      body: "{}",
    });
    ctx.assert.equal(cleanVerRes.status, 200);
    const cleanVer = await cleanVerRes.json();
    ctx.assert.equal(cleanVer.verified, true);
    ctx.assert.equal(cleanVer.replayed, true);
    ctx.assert.equal(cleanVer.trust, "verified");
    ctx.assert.equal(cleanVer.nextTickAssisted, false);
    ctx.assert.equal(cleanVer.status, "verified");

    // Step-assisted (next_tick) run on identical seed/settings
    const stepId = makeRunId("rly-step");
    const stepHeader = {
      ...cleanHeader,
      runId: stepId,
      startedAt: now + 10_000,
    };
    const stepFrames = buildRallyFrames({ seed: 11, ticks: 6, startedAt: now + 10_000, startPaused: true, nextTickSteps: 2 }).frames;
    const stepUp = await uploadRun(target, alice, stepHeader, stepFrames);
    ctx.assert.equal(stepUp.startRes.status, 200);
    ctx.assert.equal(stepUp.framesRes.status, 200);

    const stepVerRes = await httpFetch(target, `/try/runs/${stepId}/verify`, {
      method: "POST",
      headers: jsonHeaders(target, alice),
      body: "{}",
    });
    ctx.assert.equal(stepVerRes.status, 200);
    const stepVer = await stepVerRes.json();
    ctx.assert.equal(stepVer.replayed, true);
    ctx.assert.equal(stepVer.verified, false);
    ctx.assert.equal(stepVer.trust, "self_reported");
    ctx.assert.equal(stepVer.nextTickAssisted, true);

    ctx.assertOracle("ORA-RUN-REPLAY", { header: oracleHeader(cleanHeader), frames: cleanFrames }, "clean rally transcript invalid");
    ctx.assertOracle("ORA-RUN-REPLAY", { header: oracleHeader(stepHeader), frames: stepFrames }, "step rally transcript invalid");
    ctx.assertOracle(
      "ORA-RANK-TRUST",
      {
        appId: "rally",
        rows: [
          { trust: cleanVer.trust, nextTickAssisted: cleanVer.nextTickAssisted, score: 10, rank: 1 },
          { trust: stepVer.trust, nextTickAssisted: stepVer.nextTickAssisted, score: 10, rank: 2 },
        ],
      },
      "verified and next_tick runs must separate trust tiers",
    );
  },
);

defineSuperCase(
  {
    id: "T3-PRL-02",
    feature: "A3-02",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Pairwise: paused run rejects mode=play tick with 409 yet accepts mode=next_tick and resumes cleanly",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const startedAt = 1_700_101_000_000;
    const runId = makeRunId("pause-play");
    const settings = { hz: 60 };
    const header = {
      format: "id.run/v1",
      runId,
      appId: "rally",
      appVersion: "1",
      buildSha256: "rally-1",
      modeRoot: "player",
      seed: "5",
      settings,
      settingsHash: settingsDigest(settings),
      startedAt,
      participants: [{ seat: 1, playerId: alice.actorId }],
      offline: false,
      consent: { privateArchive: true, publicGraph: false },
    };

    const startRes = await httpFetch(target, "/try/runs/start", {
      method: "POST",
      headers: jsonHeaders(target, alice),
      body: JSON.stringify(header),
    });
    ctx.assert.equal(startRes.status, 200);

    const badBatch = [
      { seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, seat: 0, offline: false, payload: { paused: true } },
      { seq: 2, kind: "tick", mode: "play", dtMs: 16, nowMs: startedAt + 16, seat: 0, offline: false, payload: { interval: 16, now: startedAt + 16 } },
    ];
    const badRes = await httpFetch(target, `/try/runs/${runId}/frames`, {
      method: "POST",
      headers: jsonHeaders(target, alice),
      body: JSON.stringify({ frames: badBatch }),
    });
    ctx.assert.equal(badRes.status, 409);

    const goodBatch = [
      { seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, seat: 0, offline: false, payload: { paused: true } },
      { seq: 2, kind: "tick", mode: "next_tick", dtMs: 16, nowMs: startedAt + 16, seat: 0, offline: false, payload: { interval: 16, now: startedAt + 16 } },
      { seq: 3, kind: "resume", dtMs: 16, nowMs: startedAt + 32, seat: 0, offline: false, payload: {} },
      { seq: 4, kind: "tick", mode: "play", dtMs: 16, nowMs: startedAt + 48, seat: 0, offline: false, payload: { interval: 16, now: startedAt + 48 } },
      { seq: 5, kind: "end", dtMs: 16, nowMs: startedAt + 64, seat: 0, offline: false, payload: { reason: "done" } },
    ];
    const goodRes = await httpFetch(target, `/try/runs/${runId}/frames`, {
      method: "POST",
      headers: jsonHeaders(target, alice),
      body: JSON.stringify({ frames: goodBatch }),
    });
    ctx.assert.equal(goodRes.status, 200);
    const goodJson = await goodRes.json();
    ctx.assert.equal(goodJson.run.nextTickAssisted, true);
    ctx.assert.equal(goodJson.run.status, "ended");

    ctx.assertOracle(
      "ORA-RUN-REPLAY",
      { header: oracleHeader(header), frames: goodBatch, pausedPlayTickRejected: badRes.status === 409 },
      "paused play tick rejection failed",
    );
  },
);

defineSuperCase(
  {
    id: "T3-PRL-03",
    feature: "A3-07",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Pairwise: tampered stateHash in verified rally transcript halts at exact update step with HTTP 422",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const startedAt = 1_700_102_000_000;
    const runId = makeRunId("tamper");
    const settings = { hz: 60 };
    const header = {
      format: "id.run/v1",
      runId,
      appId: "rally",
      appVersion: "1",
      buildSha256: "rally-1",
      modeRoot: "super",
      seed: "19",
      settings,
      settingsHash: settingsDigest(settings),
      startedAt,
      participants: [{ seat: 1, playerId: alice.actorId }],
      offline: false,
      consent: { privateArchive: true, publicGraph: false },
    };
    const corruptAt = 6;
    const { frames } = buildRallyFrames({ seed: 19, ticks: 5, startedAt, corruptStep: corruptAt });
    const up = await uploadRun(target, alice, header, frames);
    ctx.assert.equal(up.framesRes.status, 200);

    const verRes = await httpFetch(target, `/try/runs/${runId}/verify`, {
      method: "POST",
      headers: jsonHeaders(target, alice),
      body: "{}",
    });
    ctx.assert.equal(verRes.status, 422);
    const ver = await verRes.json();
    ctx.assert.equal(ver.verified, false);
    ctx.assert.equal(ver.ok, false);
    ctx.assert.equal(ver.divergedAtUpdate, corruptAt);
    ctx.assert.match(ver.error || "", new RegExp(`State diverged at update ${corruptAt}\\b`, "i"));

    ctx.assertOracle(
      "ORA-RUN-REPLAY",
      {
        corruptedStep: corruptAt,
        haltedAtStep: ver.divergedAtUpdate,
        haltedMessage: ver.error,
      },
      "tampered rally run did not halt at corrupted step",
    );
  },
);

defineSuperCase(
  {
    id: "T3-PRL-04",
    feature: "A3-03",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY", "ORA-RANK-TRUST"],
    title: "Pairwise: settings change and restart inside rally run downgrade verification from verified to self_reported",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const startedAt = 1_700_103_000_000;
    const settings = { hz: 60 };

    const sRunId = makeRunId("adj-set");
    const sHeader = {
      format: "id.run/v1",
      runId: sRunId,
      appId: "rally",
      appVersion: "1",
      buildSha256: "rally-1",
      modeRoot: "player",
      seed: "7",
      settings,
      settingsHash: settingsDigest(settings),
      startedAt,
      participants: [{ seat: 1, playerId: alice.actorId }],
      offline: false,
      consent: { privateArchive: true, publicGraph: false },
    };
    const sBuilt = buildRallyFrames({ seed: 7, ticks: 4, startedAt, settingsChangeAt: 2 });
    const sUp = await uploadRun(target, alice, sHeader, sBuilt.frames);
    ctx.assert.equal(sUp.framesRes.status, 200);
    const sVerRes = await httpFetch(target, `/try/runs/${sRunId}/verify`, {
      method: "POST",
      headers: jsonHeaders(target, alice),
      body: "{}",
    });
    ctx.assert.equal(sVerRes.status, 200);
    const sVer = await sVerRes.json();
    ctx.assert.equal(sVer.replayed, true);
    ctx.assert.equal(sVer.verified, false);
    ctx.assert.equal(sVer.trust, "self_reported");
    ctx.assert.equal(sVer.adjusted, true);

    const rRunId = makeRunId("adj-rst");
    const rHeader = { ...sHeader, runId: rRunId, startedAt: startedAt + 5000 };
    const rBuilt = buildRallyFrames({ seed: 7, ticks: 4, startedAt: startedAt + 5000, restartAt: 2 });
    const rUp = await uploadRun(target, alice, rHeader, rBuilt.frames);
    ctx.assert.equal(rUp.framesRes.status, 200);
    const rVerRes = await httpFetch(target, `/try/runs/${rRunId}/verify`, {
      method: "POST",
      headers: jsonHeaders(target, alice),
      body: "{}",
    });
    ctx.assert.equal(rVerRes.status, 200);
    const rVer = await rVerRes.json();
    ctx.assert.equal(rVer.replayed, true);
    ctx.assert.equal(rVer.verified, false);
    ctx.assert.equal(rVer.trust, "self_reported");
    ctx.assert.equal(rVer.adjusted, true);
    ctx.assert.equal(rVer.rounds, 2);

    ctx.assertOracle("ORA-RUN-REPLAY", { header: oracleHeader(sHeader), frames: sBuilt.frames }, "settings-changed transcript invalid");
    ctx.assertOracle("ORA-RUN-REPLAY", { header: oracleHeader(rHeader), frames: rBuilt.frames }, "restarted transcript invalid");
  },
);

defineSuperCase(
  {
    id: "T3-PRL-05",
    feature: "A3-06",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST", "ORA-OFFLINE-SYNC"],
    title: "Pairwise: league separates selfReportedRows, stepAssistedRows, and offlineRows across includeOffline and mode/trust intersections",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const scope = `t3-prl-sep-${crypto.randomUUID().slice(0, 8)}`;

    const prof = await leaguePost(target, alice, `scope=${scope}`, { action: "profile", name: "Alice", avatar: "fox" });
    ctx.assert.equal(prof.res.status, 200);

    // Post clean online, step-assisted online, and offline scores into default cohort
    ctx.assert.equal((await leaguePost(target, alice, `scope=${scope}`, { action: "score", score: 120 })).res.status, 200);
    ctx.assert.equal((await leaguePost(target, alice, `scope=${scope}`, { action: "score", score: 340, nextTickAssisted: true })).res.status, 200);
    ctx.assert.equal((await leaguePost(target, alice, `scope=${scope}`, { action: "score", score: 999, offline: true })).res.status, 200);
    ctx.assert.equal((await leaguePost(target, alice, `scope=${scope}`, { action: "score", score: 1200, offline: true, nextTickAssisted: true })).res.status, 200);

    // Default verified-tier query (no trust=all / includeSelfReported=1) hides self-reported rows (Option 4)
    const hiddenRes = await httpFetch(target, `/try/league/api?scope=${scope}`);
    ctx.assert.equal(hiddenRes.status, 200);
    const hiddenBody = await hiddenRes.json();
    ctx.assert.equal(hiddenBody.includeSelfReported, false);
    ctx.assert.equal(hiddenBody.selfReportedRows.length, 0);
    ctx.assert.equal(hiddenBody.rows.length, 0);

    // Explicit includeSelfReported=1 reveals selfReportedRows while keeping offline excluded
    const optInRes = await httpFetch(target, `/try/league/api?scope=${scope}&includeSelfReported=1`);
    ctx.assert.equal(optInRes.status, 200);
    const optInBody = await optInRes.json();
    ctx.assert.equal(optInBody.includeSelfReported, true);
    ctx.assert.equal(optInBody.selfReportedRows.length, 1);
    ctx.assert.equal(optInBody.selfReportedRows[0].score, 120);
    ctx.assert.equal(optInBody.offlineRows.length, 0);

    // Default query (includeOffline=false) excludes offline rows
    const defRes = await httpFetch(target, `/try/league/api?scope=${scope}&trust=all`);
    ctx.assert.equal(defRes.status, 200);
    const defBody = await defRes.json();
    ctx.assert.equal(defBody.includeOffline, false);
    ctx.assert.equal(defBody.offlineRows.length, 0);
    ctx.assert.equal(defBody.selfReportedRows.length, 1);
    ctx.assert.equal(defBody.selfReportedRows[0].score, 120);
    ctx.assert.equal(defBody.stepAssistedRows.length, 1);
    ctx.assert.equal(defBody.stepAssistedRows[0].score, 340);

    // includeOffline=true populates offlineRows with '*' markers
    const offRes = await httpFetch(target, `/try/league/api?scope=${scope}&trust=all&includeOffline=true`);
    ctx.assert.equal(offRes.status, 200);
    const offBody = await offRes.json();
    ctx.assert.equal(offBody.includeOffline, true);
    ctx.assert.equal(offBody.offlineRows.length, 2);
    for (const r of offBody.offlineRows) {
      ctx.assert.equal(r.trust, "offline");
      ctx.assert.equal(r.offlineMarker, "*");
      ctx.assert.equal(r.badge.includes("*"), true);
    }

    // Strict intersection: mode=continuous&trust=step_assisted must be empty
    const emptyRes = await httpFetch(target, `/try/league/api?scope=${scope}&mode=continuous&trust=step_assisted`);
    ctx.assert.equal(emptyRes.status, 200);
    const emptyBody = await emptyRes.json();
    ctx.assert.deepEqual(emptyBody.rows, []);

    // mode=next_tick&trust=all&includeOffline=true returns only step-assisted rows
    const ntRes = await httpFetch(target, `/try/league/api?scope=${scope}&mode=next_tick&trust=all&includeOffline=true`);
    ctx.assert.equal(ntRes.status, 200);
    const ntBody = await ntRes.json();
    ctx.assert.equal(ntBody.rows.every((r) => r.nextTickAssisted === true), true);
    ctx.assert.equal(ntBody.rows.length, 2);

    ctx.assertOracle(
      "ORA-RANK-TRUST",
      { appId: scope, rows: defBody.selfReportedRows, includeOffline: false },
      "self-reported bucket leaked offline row",
    );
    ctx.assertOracle(
      "ORA-RANK-TRUST",
      { appId: scope, rows: defBody.stepAssistedRows, includeOffline: false },
      "step-assisted bucket leaked offline row",
    );
    ctx.assertOracle(
      "ORA-RANK-TRUST",
      {
        appId: scope,
        rows: offBody.offlineRows.filter((r) => !r.nextTickAssisted).map((r) => ({ ...r, title: r.displayName || "Alice" })),
        includeOffline: true,
        requireAsteriskForOffline: true,
      },
      "plain offline rows missing '*' marker",
    );
    ctx.assertOracle(
      "ORA-RANK-TRUST",
      {
        appId: scope,
        rows: offBody.offlineRows.filter((r) => r.nextTickAssisted).map((r) => ({ ...r, title: r.displayName || "Alice" })),
        includeOffline: true,
        requireAsteriskForOffline: true,
      },
      "step-assisted offline rows missing '*' marker",
    );
  },
);

defineSuperCase(
  {
    id: "T3-PRL-06",
    feature: "A3-07",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST", "ORA-RUN-REPLAY"],
    title: "Pairwise: league score bound to runs_public rejects flag downgrading, cross-owner theft, wrong app, and forged trust keys",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const bob = await signInLaunchpad(target);
    const scope = `t3-prl-bind-${crypto.randomUUID().slice(0, 8)}`;
    const now = 1_700_105_000_000;

    ctx.assert.equal((await leaguePost(target, alice, `scope=${scope}`, { action: "profile", name: "Alice", avatar: "fox" })).res.status, 200);
    ctx.assert.equal((await leaguePost(target, bob, `scope=${scope}`, { action: "profile", name: "Bob", avatar: "owl" })).res.status, 200);

    // Offline + step-assisted public run owned by Alice
    const offStepId = makeRunId("bind-os");
    const offStepRun = buildGenericRun({
      runId: offStepId,
      appId: scope,
      owner: alice.actorId,
      settings: { mode: "standard" },
      startedAt: now,
      publicGraph: true,
      offline: true,
      nextTick: true,
      score: 500,
    });
    const up1 = await uploadRun(target, alice, offStepRun.header, offStepRun.frames);
    ctx.assert.equal(up1.framesRes.status, 200);

    // Attempt to launder offline run as online -> 400
    const rLaunderOff = await leaguePost(target, alice, `scope=${scope}`, {
      action: "score", score: 500, runId: offStepId, offline: false, nextTickAssisted: true,
    });
    ctx.assert.equal(rLaunderOff.res.status, 400);

    // Attempt to launder step-assisted run as continuous -> 400
    const rLaunderStep = await leaguePost(target, alice, `scope=${scope}`, {
      action: "score", score: 500, runId: offStepId, offline: true, nextTickAssisted: false,
    });
    ctx.assert.equal(rLaunderStep.res.status, 400);

    // Bob tries to claim Alice's runId -> 403
    const rCrossOwner = await leaguePost(target, bob, `scope=${scope}`, {
      action: "score", score: 500, runId: offStepId, offline: true, nextTickAssisted: true,
    });
    ctx.assert.equal(rCrossOwner.res.status, 403);

    // Wrong app scope -> 403
    const rWrongApp = await leaguePost(target, alice, `scope=${scope}-other`, {
      action: "score", score: 500, runId: offStepId, offline: true, nextTickAssisted: true,
    });
    ctx.assert.equal(rWrongApp.res.status, 403);

    // Forged server-owned trust field -> 400
    const rForgedTrust = await leaguePost(target, alice, `scope=${scope}`, {
      action: "score", score: 9000, trust: "verified", replayed: true,
    });
    ctx.assert.equal(rForgedTrust.res.status, 400);

    // Honest submission matching flags succeeds -> 200
    const rHonest = await leaguePost(target, alice, `scope=${scope}`, {
      action: "score", score: 500, runId: offStepId, offline: true, nextTickAssisted: true,
    });
    ctx.assert.equal(rHonest.res.status, 200);

    ctx.assertOracle("ORA-RANK-TRUST", { appId: scope, tampered: true, status: rLaunderOff.res.status }, "offline flag laundering allowed");
    ctx.assertOracle("ORA-RANK-TRUST", { appId: scope, tampered: true, status: rCrossOwner.res.status }, "cross-owner runId theft allowed");
    ctx.assertOracle("ORA-RANK-TRUST", { appId: scope, tampered: true, status: rForgedTrust.res.status }, "forged trust field accepted");
  },
);

defineSuperCase(
  {
    id: "T3-PRL-07",
    feature: "A3-05",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST"],
    title: "Pairwise: league cohort isolation and withdrawal watermark prevent cross-cohort bleed and pre-withdraw resurrection",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const scope = `t3-prl-coh-${crypto.randomUUID().slice(0, 8)}`;

    ctx.assert.equal((await leaguePost(target, alice, `scope=${scope}`, { action: "profile", name: "Alice", avatar: "cat" })).res.status, 200);

    // Create two distinct cohorts
    ctx.assert.equal((await leaguePost(target, alice, `scope=${scope}&cohort=easy`, { action: "score", score: 500 })).res.status, 200);
    ctx.assert.equal((await leaguePost(target, alice, `scope=${scope}&cohort=hard`, { action: "score", score: 200 })).res.status, 200);

    // Query easy vs hard cohort independently
    const easyRes = await httpFetch(target, `/try/league/api?scope=${scope}&cohort=easy&trust=self_reported`);
    ctx.assert.equal(easyRes.status, 200);
    const easy = await easyRes.json();
    ctx.assert.equal(easy.rows.length, 1);
    ctx.assert.equal(easy.rows[0].score, 500);
    ctx.assert.equal(easy.rows[0].cohort, "easy");

    const hardRes = await httpFetch(target, `/try/league/api?scope=${scope}&cohort=hard&trust=self_reported`);
    ctx.assert.equal(hardRes.status, 200);
    const hard = await hardRes.json();
    ctx.assert.equal(hard.rows.length, 1);
    ctx.assert.equal(hard.rows[0].score, 200);
    ctx.assert.equal(hard.rows[0].cohort, "hard");

    // Upload a public run BEFORE withdrawal
    const preRunId = makeRunId("pre-wd");
    const preRun = buildGenericRun({
      runId: preRunId,
      appId: scope,
      owner: alice.actorId,
      settings: { diff: "hard" },
      startedAt: Date.now() - 2000,
      publicGraph: true,
      score: 777,
    });
    const preUp = await uploadRun(target, alice, preRun.header, preRun.frames);
    ctx.assert.equal(preUp.framesRes.status, 200);

    // Withdraw clears entries and records watermark
    const wd = await leaguePost(target, alice, `scope=${scope}`, { action: "withdraw" });
    ctx.assert.equal(wd.res.status, 200);
    const afterWd = await (await httpFetch(target, `/try/league/api?scope=${scope}&cohort=all&trust=all&includeOffline=true`)).json();
    ctx.assert.equal(afterWd.rows.length, 0);

    // Rejoin profile: pre-withdrawal runs_public row must NOT resurrect
    ctx.assert.equal((await leaguePost(target, alice, `scope=${scope}`, { action: "profile", name: "Alice2", avatar: "cat" })).res.status, 200);
    const afterRejoin = await (await httpFetch(target, `/try/league/api?scope=${scope}&cohort=all&trust=all&includeOffline=true`)).json();
    ctx.assert.equal(afterRejoin.rows.length, 0);

    ctx.assertOracle("ORA-RANK-TRUST", { appId: scope, rows: easy.rows, queryCohort: "easy" }, "easy cohort contaminated");
    ctx.assertOracle("ORA-RANK-TRUST", { appId: scope, rows: hard.rows, queryCohort: "hard" }, "hard cohort contaminated");
  },
);

defineSuperCase(
  {
    id: "T3-PRL-08",
    feature: "A3-05",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST"],
    title: "Pairwise: league filter=friends and filter=mine intersect cleanly with includeOffline and follow lifecycle",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const bob = await signInLaunchpad(target);
    const carol = await signInLaunchpad(target);
    const scope = `t3-prl-fr-${crypto.randomUUID().slice(0, 8)}`;

    for (const [acc, name] of [[alice, "Alice"], [bob, "Bob"], [carol, "Carol"]]) {
      ctx.assert.equal((await leaguePost(target, acc, `scope=${scope}`, { action: "profile", name, avatar: "frog" })).res.status, 200);
    }
    ctx.assert.equal((await leaguePost(target, alice, `scope=${scope}`, { action: "score", score: 100 })).res.status, 200);
    ctx.assert.equal((await leaguePost(target, bob, `scope=${scope}`, { action: "score", score: 250 })).res.status, 200);
    ctx.assert.equal((await leaguePost(target, bob, `scope=${scope}`, { action: "score", score: 800, offline: true })).res.status, 200);
    ctx.assert.equal((await leaguePost(target, carol, `scope=${scope}`, { action: "score", score: 900 })).res.status, 200);

    // Anonymous filter=friends/mine must return 401
    ctx.assert.equal((await httpFetch(target, `/try/league/api?scope=${scope}&filter=friends`)).status, 401);
    ctx.assert.equal((await httpFetch(target, `/try/league/api?scope=${scope}&filter=mine`)).status, 401);

    // Alice follows Bob (not Carol)
    ctx.assert.equal((await leaguePost(target, alice, `scope=${scope}`, { action: "follow", id: bob.actorId, follow: true })).res.status, 200);

    const friendsNoOff = await (await httpFetch(target, `/try/league/api?scope=${scope}&filter=friends&trust=all&includeOffline=false`, {
      headers: { cookie: alice.cookie },
    })).json();
    ctx.assert.deepEqual(friendsNoOff.rows.map((r) => r.playerId).sort(), [alice.actorId, bob.actorId].sort());

    const friendsWithOff = await (await httpFetch(target, `/try/league/api?scope=${scope}&filter=friends&trust=all&includeOffline=true`, {
      headers: { cookie: alice.cookie },
    })).json();
    ctx.assert.equal(friendsWithOff.offlineRows.length, 1);
    ctx.assert.equal(friendsWithOff.offlineRows[0].playerId, bob.actorId);

    // Unfollow Bob removes Bob from friends view
    ctx.assert.equal((await leaguePost(target, alice, `scope=${scope}`, { action: "follow", id: bob.actorId, follow: false })).res.status, 200);
    const afterUnfollow = await (await httpFetch(target, `/try/league/api?scope=${scope}&filter=friends&trust=all`, {
      headers: { cookie: alice.cookie },
    })).json();
    ctx.assert.deepEqual(afterUnfollow.rows.map((r) => r.playerId), [alice.actorId]);

    ctx.assertOracle("ORA-RANK-TRUST", { appId: scope, rows: friendsNoOff.rows, includeOffline: false }, "friends board leaked offline row or stranger");
  },
);

defineSuperCase(
  {
    id: "T3-PRL-09",
    feature: "A3-06",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY", "ORA-RANK-TRUST"],
    title: "Pairwise: offline rally run verifies as offline_replayed (never verified) and stays quarantined behind includeOffline",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const scope = "rally";
    const startedAt = 1_700_108_000_000;
    const runId = makeRunId("rly-off");
    const settings = { hz: 60 };
    const header = {
      format: "id.run/v1",
      runId,
      appId: scope,
      appVersion: "1",
      buildSha256: "rally-1",
      modeRoot: "super",
      seed: "23",
      settings,
      settingsHash: settingsDigest(settings),
      startedAt,
      participants: [{ seat: 1, playerId: alice.actorId }],
      offline: true,
      consent: { privateArchive: true, publicGraph: true },
    };
    const { frames } = buildRallyFrames({ seed: 23, ticks: 5, startedAt, offline: true });
    const up = await uploadRun(target, alice, header, frames);
    ctx.assert.equal(up.framesRes.status, 200);

    const verRes = await httpFetch(target, `/try/runs/${runId}/verify`, {
      method: "POST",
      headers: jsonHeaders(target, alice),
      body: "{}",
    });
    ctx.assert.equal(verRes.status, 200);
    const ver = await verRes.json();
    ctx.assert.equal(ver.replayed, true);
    ctx.assert.equal(ver.verified, false);
    ctx.assert.equal(ver.status, "offline_replayed");
    ctx.assert.equal(ver.trust, "offline");
    ctx.assert.equal(ver.offline, true);

    // Offline run appears in league only with includeOffline=true and trust=offline
    const boardHidden = await (await httpFetch(target, `/try/league/api?scope=rally&trust=verified_tier`)).json();
    ctx.assert.equal(boardHidden.rows.some((r) => r.runId === runId), false);

    ctx.assertOracle("ORA-RUN-REPLAY", { header: oracleHeader(header), frames }, "offline rally transcript invalid");
    ctx.assertOracle("ORA-RANK-TRUST", { appId: scope, rows: boardHidden.rows, includeOffline: false }, "offline rally leaked into verified board");
  },
);

defineSuperCase(
  {
    id: "T3-PRL-10",
    feature: "A3-07",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Pairwise: rally run with invalid control payload fails verification cleanly with HTTP 422 guest_error",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const startedAt = 1_700_109_000_000;
    const runId = makeRunId("rly-badctl");
    const settings = { hz: 60 };
    const header = {
      format: "id.run/v1",
      runId,
      appId: "rally",
      appVersion: "1",
      buildSha256: "rally-1",
      modeRoot: "super",
      seed: "9",
      settings,
      settingsHash: settingsDigest(settings),
      startedAt,
      participants: [{ seat: 1, playerId: alice.actorId }],
      offline: false,
      consent: { privateArchive: true, publicGraph: false },
    };
    const frames = [
      { seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, seat: 0, offline: false, payload: { paused: false } },
      { seq: 2, kind: "input", dtMs: 1, nowMs: startedAt + 1, seat: 1, offline: false, payload: { direction: 99 } },
      { seq: 3, kind: "tick", mode: "play", dtMs: 16, nowMs: startedAt + 17, seat: 0, offline: false, payload: { interval: 16, now: startedAt + 17 } },
      { seq: 4, kind: "end", dtMs: 1, nowMs: startedAt + 18, seat: 0, offline: false, payload: { reason: "done" } },
    ];
    const up = await uploadRun(target, alice, header, frames);
    ctx.assert.equal(up.framesRes.status, 200);

    const verRes = await httpFetch(target, `/try/runs/${runId}/verify`, {
      method: "POST",
      headers: jsonHeaders(target, alice),
      body: "{}",
    });
    ctx.assert.equal(verRes.status, 422);
    const ver = await verRes.json();
    ctx.assert.equal(ver.verified, false);
    ctx.assert.equal(ver.ok, false);
    ctx.assert.equal(typeof ver.status, "string");

    ctx.assertOracle("ORA-RUN-REPLAY", { header: oracleHeader(header), frames }, "structural check still valid for invalid guest input");
  },
);

// ---------------------------------------------------------------------------
// Group 2: runs + R2 public run digest + If-None-Match 304 + DELETE -> 404
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T3-PRL-11",
    feature: "A2-03",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-BAO-STREAM", "ORA-LIVE-DEPLOY"],
    title: "Pairwise: public run digest serves 200 with bounded cache policy, HEAD parity, ETag 304 (strong/weak/*), and mismatch 409",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const runId = makeRunId("r2-etag");
    const run = buildGenericRun({
      runId,
      appId: "pairwise-digest",
      owner: alice.actorId,
      settings: { level: 2 },
      startedAt: 1_700_110_000_000,
      publicGraph: true,
      score: 420,
    });
    const up = await uploadRun(target, alice, run.header, run.frames);
    ctx.assert.equal(up.framesRes.status, 200);

    const rawRes = await httpFetch(target, `/try/runs/${runId}?format=json`);
    ctx.assert.equal(rawRes.status, 200);
    const rawBytes = new Uint8Array(await rawRes.arrayBuffer());
    const digest = sha256Hex(rawBytes);

    const pubRes = await httpFetch(target, `/try/r2/public/run/${runId}?digest=${digest}`);
    ctx.assert.equal(pubRes.status, 200);
    ctx.assert.equal(pubRes.headers.get("cache-control"), "public, max-age=300, must-revalidate");
    ctx.assert.equal(pubRes.headers.get("x-content-type-options"), "nosniff");
    ctx.assert.equal(pubRes.headers.get("access-control-allow-origin"), "*");
    const etag = pubRes.headers.get("etag");
    ctx.assert.equal(etag, `"sha256-${digest}"`);
    const pubBytes = new Uint8Array(await pubRes.arrayBuffer());
    ctx.assert.equal(sha256Hex(pubBytes), digest);

    // HEAD matches headers with empty body
    const headRes = await httpFetch(target, `/try/r2/public/run/${runId}?digest=${digest}`, { method: "HEAD" });
    ctx.assert.equal(headRes.status, 200);
    ctx.assert.equal(headRes.headers.get("etag"), etag);
    ctx.assert.equal(headRes.headers.get("content-length"), String(rawBytes.byteLength));
    ctx.assert.equal((await headRes.arrayBuffer()).byteLength, 0);

    // Conditional If-None-Match hits: exact, weak, wildcard
    for (const inm of [etag, `W/${etag}`, "*"]) {
      const r304 = await httpFetch(target, `/try/r2/public/run/${runId}?digest=${digest}`, {
        headers: { "if-none-match": inm },
      });
      ctx.assert.equal(r304.status, 304);
      ctx.assert.equal(r304.headers.get("etag"), etag);
      ctx.assert.equal((await r304.arrayBuffer()).byteLength, 0);
    }

    // Mismatched If-None-Match returns 200
    const rMiss = await httpFetch(target, `/try/r2/public/run/${runId}?digest=${digest}`, {
      headers: { "if-none-match": '"sha256-' + "f".repeat(64) + '"' },
    });
    ctx.assert.equal(rMiss.status, 200);

    // 1-bit flipped digest returns 409 digest_mismatch
    const wrongDigest = (digest[0] === "0" ? "1" : "0") + digest.slice(1);
    const r409 = await httpFetch(target, `/try/r2/public/run/${runId}?digest=${wrongDigest}`);
    ctx.assert.equal(r409.status, 409);
    ctx.assert.equal((await r409.json()).error, "digest_mismatch");

    // Extra param or malformed digest -> 400
    ctx.assert.equal((await httpFetch(target, `/try/r2/public/run/${runId}?digest=${digest}&extra=1`)).status, 400);
    ctx.assert.equal((await httpFetch(target, `/try/r2/public/run/${runId}?digest=bad`)).status, 400);

    ctx.assertOracle(
      "ORA-BAO-STREAM",
      { expectedDigest: digest, actualDigest: sha256Hex(pubBytes) },
      "R2 public run digest mismatch",
    );
    ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: pubRes.status }, "R2 public run endpoint status failed");
  },
);

defineSuperCase(
  {
    id: "T3-PRL-12",
    feature: "A3-10",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-BAO-STREAM", "ORA-ACCESS-ACL"],
    title: "Pairwise: R2 offloaded run (>4 KiB batch) serves via public digest then DELETE invalidates both /try/runs and digest to 404",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const runId = makeRunId("r2-del");
    const run = buildGenericRun({
      runId,
      appId: "pairwise-r2del",
      owner: alice.actorId,
      settings: { size: "large" },
      startedAt: 1_700_111_000_000,
      publicGraph: true,
      paddingBytes: 6000, // Forces > 4096 B R2 offload in DO
    });
    const up = await uploadRun(target, alice, run.header, run.frames);
    ctx.assert.equal(up.framesRes.status, 200);
    ctx.assert.equal(up.framesJson.run.totalBytes > 4096, true);

    const rawBytes = new Uint8Array(await (await httpFetch(target, `/try/runs/${runId}?format=json`)).arrayBuffer());
    const digest = sha256Hex(rawBytes);

    const beforeDel = await httpFetch(target, `/try/r2/public/run/${runId}?digest=${digest}`);
    ctx.assert.equal(beforeDel.status, 200);

    // DELETE run by owner
    const delRes = await httpFetch(target, `/try/runs/${runId}`, {
      method: "DELETE",
      headers: jsonHeaders(target, alice),
    });
    ctx.assert.equal(delRes.status, 200);
    ctx.assert.equal((await delRes.json()).deleted, true);

    // Both primary endpoint and public digest endpoint return 404 immediately
    const runAfter = await httpFetch(target, `/try/runs/${runId}`);
    ctx.assert.equal(runAfter.status, 404);
    const digestAfter = await httpFetch(target, `/try/r2/public/run/${runId}?digest=${digest}`);
    ctx.assert.equal(digestAfter.status, 404);
    const digestConditionalAfter = await httpFetch(target, `/try/r2/public/run/${runId}?digest=${digest}`, {
      headers: { "if-none-match": `"sha256-${digest}"` },
    });
    ctx.assert.equal(digestConditionalAfter.status, 404);

    const beforeDelBytes = new Uint8Array(await beforeDel.arrayBuffer());
    ctx.assertOracle("ORA-BAO-STREAM", { expectedDigest: digest, actualDigest: sha256Hex(beforeDelBytes) }, "digest invalid before delete");
    ctx.assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: digestAfter.status === 200, status: digestAfter.status }, "deleted run digest remained accessible");
  },
);

defineSuperCase(
  {
    id: "T3-PRL-13",
    feature: "A2-03",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-ACCESS-ACL", "ORA-LIVE-DEPLOY"],
    title: "Pairwise: private run is denied (404) on /try/r2/public/run digest route even to signed-in owner and manifest matches policy",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const runId = makeRunId("r2-priv");
    const run = buildGenericRun({
      runId,
      appId: "pairwise-priv",
      owner: alice.actorId,
      settings: { private: true },
      startedAt: 1_700_112_000_000,
      publicGraph: false,
    });
    ctx.assert.equal((await uploadRun(target, alice, run.header, run.frames)).framesRes.status, 200);

    const ownerBytes = new Uint8Array(
      await (await httpFetch(target, `/try/runs/${runId}?format=json`, { headers: { cookie: alice.cookie } })).arrayBuffer(),
    );
    const digest = sha256Hex(ownerBytes);

    const privDigestRes = await httpFetch(target, `/try/r2/public/run/${runId}?digest=${digest}`, {
      headers: { cookie: alice.cookie },
    });
    ctx.assert.equal(privDigestRes.status, 404);
    ctx.assert.equal(privDigestRes.headers.get("cache-control"), "private, no-store");

    const manRes = await httpFetch(target, "/try/r2/manifest");
    ctx.assert.equal(manRes.status, 200);
    const manifest = await manRes.json();
    ctx.assert.equal(manifest.r2DevAllowed, false);
    ctx.assert.equal(manifest.cachePolicies.publicRunDigest, "public, max-age=300, must-revalidate");
    ctx.assert.equal(manifest.routes.publicRunDigest, "/try/r2/public/run/<id>?digest=<64hex>");

    ctx.assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: privDigestRes.status === 200, status: privDigestRes.status }, "private run leaked via R2 public digest");
    ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: manRes.status }, "R2 manifest unavailable");
  },
);

// ---------------------------------------------------------------------------
// Group 3: runs + graph (graphActionId) + multi-seat attribution
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T3-PRL-14",
    feature: "A3-09",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY", "ORA-GRAPH-QUERY"],
    title: "Pairwise: public multi-seat run creates graphActionId visible in /try/graph/api and preserves participants attribution",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const bob = await signInLaunchpad(target);
    const runId = makeRunId("graph-seats");
    const participants = [
      { seat: 1, playerId: alice.actorId, name: "Alice", actorType: "human" },
      { seat: 2, playerId: bob.actorId, name: "Bob", actorType: "human" },
      { seat: 3, playerId: "bot-alpha", name: "Bot", actorType: "ai", aiMode: "greedy" },
    ];
    const run = buildGenericRun({
      runId,
      appId: "pairwise-coop",
      owner: alice.actorId,
      settings: { mode: "coop-3" },
      startedAt: 1_700_113_000_000,
      publicGraph: true,
      participants,
      score: 650,
    });
    const up = await uploadRun(target, alice, run.header, run.frames);
    ctx.assert.equal(up.framesRes.status, 200);
    const actionId = up.framesJson.run.graphActionId;
    ctx.assert.equal(typeof actionId, "string");
    ctx.assert.equal(actionId.startsWith("content/raw-blake3-256."), true);

    // Fetch run back anonymously: participants and graphActionId preserved
    const bundleRes = await httpFetch(target, `/try/runs/${runId}?format=json`);
    ctx.assert.equal(bundleRes.status, 200);
    const bundle = await bundleRes.json();
    ctx.assert.equal(bundle.header.participants.length, 3);
    ctx.assert.deepEqual(bundle.header.participants, participants);
    ctx.assert.equal(bundle.summary.graphActionId, actionId);

    // Cross-link visible via /try/graph/api?room=runs&details=1 and ?id=<actionId>
    const roomRes = await httpFetch(target, "/try/graph/api?room=runs&details=1&limit=25");
    ctx.assert.equal(roomRes.status, 200);
    const roomJson = await roomRes.json();
    const matched = roomJson.items.find((it) => typeof it.text === "string" && it.text.includes(runId));
    ctx.assert.equal(Boolean(matched), true);
    const parsedSummary = JSON.parse(matched.text);
    ctx.assert.equal(parsedSummary.format, "id.run.graph/v1");
    ctx.assert.equal(parsedSummary.runId, runId);
    ctx.assert.equal(parsedSummary.runUrl, `/try/runs/${runId}`);

    // Query actionsFor on the published subject ref with verb=app.run.v1
    const objRes = await httpFetch(target, `/try/graph/api?id=${encodeURIComponent(actionId)}&details=1`);
    ctx.assert.equal(objRes.status, 200);
    const objJson = await objRes.json();
    ctx.assert.equal(objJson.id, actionId);

    const subject = matched.subject;
    if (subject) {
      const actRes = await httpFetch(target, `/try/graph/api?actionsFor=${encodeURIComponent(subject)}&verb=app.run.v1`);
      ctx.assert.equal(actRes.status, 200);
      const actJson = await actRes.json();
      ctx.assert.equal(actJson.items.some((a) => a.id === actionId), true);
    }

    ctx.assertOracle("ORA-RUN-REPLAY", { header: oracleHeader(bundle.header), frames: bundle.frames }, "multi-seat bundle invalid");
    ctx.assertOracle(
      "ORA-GRAPH-QUERY",
      {
        actualRows: [parsedSummary.runId],
        refEvalRows: [runId],
      },
      "graph action cross-link mismatch",
    );
  },
);

defineSuperCase(
  {
    id: "T3-PRL-15",
    feature: "A3-01",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-GRAPH-QUERY", "ORA-RUN-REPLAY"],
    title: "Pairwise: verifying a clean public rally run updates graphActionId in runs_public and indexes verification action in graph",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const startedAt = 1_700_114_000_000;
    const runId = makeRunId("rly-gver");
    const settings = { hz: 60 };
    const header = {
      format: "id.run/v1",
      runId,
      appId: "rally",
      appVersion: "1",
      buildSha256: "rally-1",
      modeRoot: "super",
      seed: "3",
      settings,
      settingsHash: settingsDigest(settings),
      startedAt,
      participants: [{ seat: 1, playerId: alice.actorId, actorType: "human" }],
      offline: false,
      consent: { privateArchive: true, publicGraph: true },
    };
    const { frames } = buildRallyFrames({ seed: 3, ticks: 6, startedAt });
    const up = await uploadRun(target, alice, header, frames);
    ctx.assert.equal(up.framesRes.status, 200);
    const endActionId = up.framesJson.run.graphActionId;
    ctx.assert.equal(typeof endActionId, "string");

    const verRes = await httpFetch(target, `/try/runs/${runId}/verify`, {
      method: "POST",
      headers: jsonHeaders(target, alice),
      body: "{}",
    });
    ctx.assert.equal(verRes.status, 200);
    const ver = await verRes.json();
    // Pre-R5 main (6082fa1bc1) verifies inline on /frames end; /verify idempotently preserves the verified graphActionId
    ctx.assert.equal(up.framesJson.verified, true);
    ctx.assert.equal(ver.verified, true);
    ctx.assert.equal(typeof ver.graphActionId, "string");
    ctx.assert.equal(ver.graphActionId, endActionId);

    const listRes = await httpFetch(target, "/try/runs?appId=rally&limit=50");
    ctx.assert.equal(listRes.status, 200);
    const listJson = await listRes.json();
    const row = listJson.items.find((it) => it.runId === runId);
    ctx.assert.equal(Boolean(row), true);
    ctx.assert.equal(row.trust, "verified");
    ctx.assert.equal(row.graphActionId, ver.graphActionId);

    ctx.assertOracle(
      "ORA-GRAPH-QUERY",
      { actualRows: [row.graphActionId], refEvalRows: [ver.graphActionId] },
      "runs_public graphActionId did not update after verify",
    );
    ctx.assertOracle("ORA-RUN-REPLAY", { header: oracleHeader(header), frames }, "verified rally run invalid");
  },
);

defineSuperCase(
  {
    id: "T3-PRL-16",
    feature: "A3-09",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-ACCESS-ACL", "ORA-RUN-REPLAY"],
    title: "Pairwise: private multi-seat run emits no graphActionId and duplicate frames retry is idempotent without viewer spoofing",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const bob = await signInLaunchpad(target);
    const runId = makeRunId("priv-idem");
    const run = buildGenericRun({
      runId,
      appId: "pairwise-priv-ms",
      owner: alice.actorId,
      settings: { mode: "private" },
      startedAt: 1_700_115_000_000,
      publicGraph: false,
      participants: [
        { seat: 1, playerId: alice.actorId, actorType: "human" },
        { seat: 2, playerId: bob.actorId, actorType: "human" },
      ],
    });
    const up = await uploadRun(target, alice, run.header, run.frames);
    ctx.assert.equal(up.framesRes.status, 200);
    ctx.assert.equal(up.framesJson.run.graphActionId, null);

    // Retry exact same batch -> idempotent duplicate: true
    const dupRes = await httpFetch(target, `/try/runs/${runId}/frames`, {
      method: "POST",
      headers: jsonHeaders(target, alice),
      body: JSON.stringify({ frames: run.frames }),
    });
    ctx.assert.equal(dupRes.status, 200);
    const dupJson = await dupRes.json();
    ctx.assert.equal(dupJson.duplicate, true);
    ctx.assert.equal(dupJson.nextSeq, up.framesJson.nextSeq);

    // Spoofed x-id-viewer -> 409
    const spoofRes = await httpFetch(target, `/try/runs/${runId}/frames`, {
      method: "POST",
      headers: jsonHeaders(target, alice, { "x-id-viewer": bob.actorId }),
      body: JSON.stringify({ frames: run.frames }),
    });
    ctx.assert.equal(spoofRes.status, 409);

    // Never visible in public list or graph room=runs
    const pubList = await (await httpFetch(target, "/try/runs?appId=pairwise-priv-ms")).json();
    ctx.assert.equal(pubList.items.length, 0);
    const graphRoom = await (await httpFetch(target, "/try/graph/api?room=runs&limit=50")).json();
    ctx.assert.equal(graphRoom.items.some((it) => typeof it.text === "string" && it.text.includes(runId)), false);

    const bobPrivStatus = (await httpFetch(target, `/try/runs/${runId}`, { headers: { cookie: bob.cookie } })).status;
    ctx.assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: bobPrivStatus === 200, status: bobPrivStatus }, "private run leaked to another user");
    ctx.assertOracle("ORA-RUN-REPLAY", { header: oracleHeader(run.header), frames: run.frames }, "private multi-seat run invalid");
  },
);

// ---------------------------------------------------------------------------
// Group 4: Pool exclusion across runs, league, R2 digest, graph, achievements, shop, places
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T3-PRL-17",
    feature: "A4-B02",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST", "ORA-BACKROOM-PROPS", "ORA-GRAPH-QUERY"],
    title: "Pairwise: Pool exclusion strips score across runs, R2 public digest, and graph app.run.v1",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const runId = makeRunId("pool-run");
    const run = buildGenericRun({
      runId,
      appId: "super-backroom-pool",
      owner: alice.actorId,
      settings: { felt: "green" },
      startedAt: 1_700_116_000_000,
      publicGraph: true,
      score: 9999,
      metric: "balls_pocketed",
    });
    const up = await uploadRun(target, alice, run.header, run.frames);
    ctx.assert.equal(up.startRes.status, 200);
    ctx.assert.deepEqual(up.startJson.leaderboard, { disabled: true, reason: "pool_has_no_score" });
    ctx.assert.equal(up.framesRes.status, 200);
    ctx.assert.equal(up.framesJson.run.score, null);
    ctx.assert.equal(up.framesJson.run.metric, null);
    ctx.assert.deepEqual(up.framesJson.leaderboard, { disabled: true, reason: "pool_has_no_score" });

    // Verify endpoint retains pool guard and null score
    const verRes = await httpFetch(target, `/try/runs/${runId}/verify`, {
      method: "POST",
      headers: jsonHeaders(target, alice),
      body: "{}",
    });
    ctx.assert.equal(verRes.status, 200);
    const ver = await verRes.json();
    ctx.assert.deepEqual(ver.leaderboard, { disabled: true, reason: "pool_has_no_score" });
    ctx.assert.equal(ver.run.score, null);

    // Pre-R5 main (d99aa32958) enforces publicGraph=false for Pool: private owner run strips score,
    // and Pool runs are NEVER mirrored to public R2 or public Graph room=runs.
    const ownerRunRes = await httpFetch(target, `/try/runs/${runId}`, { headers: { cookie: alice.cookie } });
    ctx.assert.equal(ownerRunRes.status, 200);
    const ownerRunJson = await ownerRunRes.json();
    ctx.assert.equal(ownerRunJson.summary.score, null);
    ctx.assert.equal(ownerRunJson.summary.metric, null);
    ctx.assert.equal(ownerRunJson.summary.graphActionId ?? null, null);
    ctx.assert.deepEqual(ownerRunJson.leaderboard, { disabled: true, reason: "pool_has_no_score" });

    const rawBytes = new Uint8Array(await (await httpFetch(target, `/try/runs/${runId}?format=json`, { headers: { cookie: alice.cookie } })).arrayBuffer());
    const digest = sha256Hex(rawBytes);
    const r2Res = await httpFetch(target, `/try/r2/public/run/${runId}?digest=${digest}`);
    ctx.assert.equal(r2Res.status, 404);

    // Graph room=runs MUST NOT contain Pool runs
    const graphRes = await httpFetch(target, "/try/graph/api?room=runs&limit=50");
    ctx.assert.equal(graphRes.status, 200);
    const graphJson = await graphRes.json();
    const entry = graphJson.items.find((it) => typeof it.text === "string" && it.text.includes(runId));
    ctx.assert.equal(Boolean(entry), false);

    const poolLeagueRes = await httpFetch(target, "/try/league/api?scope=super-backroom-pool");
    ctx.assert.equal(poolLeagueRes.status, 200);
    const poolLeagueJson = await poolLeagueRes.json();
    ctx.assertOracle("ORA-RANK-TRUST", { appId: "super-backroom-pool", writeResponse: ownerRunJson.leaderboard, rows: poolLeagueJson.rows }, "pool run leaked score");
    ctx.assertOracle("ORA-BACKROOM-PROPS", { poolLeaderboardRows: poolLeagueJson.rows.length }, "pool leaked leaderboard rows");
    ctx.assertOracle("ORA-GRAPH-QUERY", { actualRows: [ownerRunJson.summary.score], refEvalRows: [null] }, "graph leaked pool score");
  },
);

defineSuperCase(
  {
    id: "T3-PRL-18",
    feature: "A4-B02",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST"],
    title: "Pairwise: league blocks plain, percent-encoded, uppercase, separator-mutated, and zero-width Pool scopes on GET and POST",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const variants = [
      "super-backroom-pool",
      "super-backroom-%70ool",
      "SUPER_POOL",
      "pool-table",
      "super%2Dbackroom%2Dpool",
      `pool${encodeURIComponent("\u200b")}`,
    ];
    for (const v of variants) {
      const getRes = await httpFetch(target, `/try/league/api?scope=${v}`);
      ctx.assert.equal(getRes.status, 200);
      const getBody = await getRes.json();
      ctx.assert.equal(getBody.disabled, true);
      ctx.assert.equal(getBody.reason, "pool_has_no_score");
      ctx.assert.deepEqual(getBody.rows, []);
      ctx.assert.deepEqual(getBody.stepAssistedRows, []);
      ctx.assert.deepEqual(getBody.offlineRows, []);

      const postRes = await httpFetch(target, `/try/league/api?scope=${v}`, {
        method: "POST",
        headers: jsonHeaders(target, alice),
        body: JSON.stringify({ action: "score", score: 100 }),
      });
      ctx.assert.equal(postRes.status, 403);
      const postBody = await postRes.json();
      ctx.assert.equal(postBody.disabled, true);
      ctx.assert.equal(postBody.reason, "pool_has_no_score");

      ctx.assertOracle("ORA-RANK-TRUST", { appId: v, writeResponse: postBody, rows: getBody.rows }, `Pool bypass on variant ${v}`);
    }
  },
);

defineSuperCase(
  {
    id: "T3-PRL-19",
    feature: "A4-B02",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST", "ORA-AVATAR-CHAT", "ORA-ACCESS-ACL"],
    title: "Pairwise: SuperWorld refuses Pool-tainted achievements, shop trade items, and place requiredAchievements",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const bob = await signInLaunchpad(target);
    const aliceWorldId = superActorId(alice);
    const bobWorldId = superActorId(bob);

    // 1. Official hotel: walk legally to shop counter (-1140, 4580)
    const hotelClient = await connectWorld(target, alice, { name: "Alice" });
    // 2. Named place owned by Alice
    const placeClient = await connectWorld(target, alice, { place: aliceWorldId, name: "Alice" });
    try {
      await walkWaypoints(hotelClient, [
        { x: -550, y: 3200 },
        { x: 1040, y: 3200 },
        { x: 1040, y: 4580 },
        { x: -1140, y: 4580 },
      ]);
      // Forged / pool-tainted achievement-display rejected
      hotelClient.ws.sendJson({ type: "achievement-display", achievementId: "pool_master" });
      const achReply = await hotelClient.ws.nextJson("achievement-display");
      ctx.assert.equal(achReply.error, "Achievement unavailable.");

      hotelClient.ws.sendJson({ type: "achievement-display", achievementId: "arcade_champion" });
      const unEarned = await hotelClient.ws.nextJson("achievement-display");
      ctx.assert.equal(unEarned.error, "Achievement not earned.");

      // Pool-tainted item rejected by shop offer
      hotelClient.ws.sendJson({
        type: "shop",
        op: "offer",
        request: 1,
        taker: bobWorldId,
        makerItems: [{ itemId: "pool.cue", qty: 1 }],
        takerItems: [{ itemId: "thread.brass", qty: 1 }],
        idempotencyKey: `pool-offer-${Date.now()}`,
      });
      const shopReply = await hotelClient.ws.nextJson((m) => m.type === "shop" && m.request === 1);
      ctx.assert.equal(shopReply.error, "Invalid trade items.");

      // Pool-tainted requiredAchievements rejected by place configure
      placeClient.ws.sendJson({
        type: "place",
        op: "configure",
        request: 1,
        rev: placeClient.welcome.place.rev,
        name: "No Pool Allowed",
        public: true,
        allow: [],
        block: [],
        requiredAchievements: ["pool_shark"],
      });
      const placeReply = await placeClient.ws.nextJson((m) => m.type === "place" && m.request === 1);
      ctx.assert.equal(placeReply.error, "Invalid settings.");

      ctx.assertOracle("ORA-AVATAR-CHAT", { forgedAchievement: true, accepted: !achReply.error }, "pool/unearned achievement broadcast accepted");
      ctx.assertOracle("ORA-RANK-TRUST", { appId: "super-backroom-pool", tampered: true, rejected: Boolean(shopReply.error) }, "pool item accepted in shop");
      ctx.assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: !placeReply.error }, "pool requiredAchievements accepted in place");
    } finally {
      hotelClient.ws.close(1000, "done");
      placeClient.ws.close(1000, "done");
    }
  },
);

// ---------------------------------------------------------------------------
// Group 5: player replay viewer + ?embed=cabinet&cabinet=1 + CSP + auth visibility
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T3-PRL-20",
    feature: "A3-04",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-LIVE-DEPLOY", "ORA-ACCESS-ACL"],
    title: "Pairwise: replay viewer HTML negotiation, CSP headers, and signed-in vs anonymous visibility for public and private runs",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const bob = await signInLaunchpad(target);

    const pubId = makeRunId("html-pub");
    const privId = makeRunId("html-priv");
    const pubRun = buildGenericRun({ runId: pubId, appId: "pairwise-view", owner: alice.actorId, settings: {}, startedAt: 1_700_118_000_000, publicGraph: true });
    const privRun = buildGenericRun({ runId: privId, appId: "pairwise-view", owner: alice.actorId, settings: {}, startedAt: 1_700_118_001_000, publicGraph: false });
    ctx.assert.equal((await uploadRun(target, alice, pubRun.header, pubRun.frames)).framesRes.status, 200);
    ctx.assert.equal((await uploadRun(target, alice, privRun.header, privRun.frames)).framesRes.status, 200);

    // Public HTML viewer works anonymously with strict CSP
    const pubHtmlRes = await httpFetch(target, `/try/runs/${pubId}?format=html`);
    ctx.assert.equal(pubHtmlRes.status, 200);
    ctx.assert.match(pubHtmlRes.headers.get("content-type") || "", /text\/html/i);
    ctx.assert.equal(pubHtmlRes.headers.get("x-content-type-options"), "nosniff");
    ctx.assert.equal(pubHtmlRes.headers.get("referrer-policy"), "no-referrer");
    ctx.assert.equal(pubHtmlRes.headers.get("cache-control"), "private, no-store");
    const csp = parseCspDirectives(pubHtmlRes.headers.get("content-security-policy") || "");
    ctx.assert.deepEqual(csp.get("default-src"), ["'none'"]);
    ctx.assert.deepEqual(csp.get("frame-src"), ["'none'"]);
    ctx.assert.deepEqual(csp.get("form-action"), ["'none'"]);
    ctx.assert.deepEqual(csp.get("base-uri"), ["'none'"]);
    const pubHtml = await pubHtmlRes.text();
    ctx.assert.equal(pubHtml.includes(`data-run-id="${pubId}"`), true);

    // Accept q-weight negotiation: HTML preferred vs JSON preferred
    const qHtml = await httpFetch(target, `/try/runs/${pubId}`, {
      headers: { accept: "text/html;q=0.9, application/json;q=0.5" },
    });
    ctx.assert.equal(qHtml.status, 200);
    ctx.assert.match(qHtml.headers.get("content-type") || "", /text\/html/i);

    const qJson = await httpFetch(target, `/try/runs/${pubId}`, {
      headers: { accept: "application/json;q=1.0, text/html;q=0.5" },
    });
    ctx.assert.equal(qJson.status, 200);
    ctx.assert.match(qJson.headers.get("content-type") || "", /application\/json/i);

    // Private run HTML: owner 200, anonymous 404, Bob 404
    ctx.assert.equal((await httpFetch(target, `/try/runs/${privId}?format=html`, { headers: { cookie: alice.cookie } })).status, 200);
    const anonPriv = await httpFetch(target, `/try/runs/${privId}?format=html`);
    ctx.assert.equal(anonPriv.status, 404);
    const bobPriv = await httpFetch(target, `/try/runs/${privId}?format=html`, { headers: { cookie: bob.cookie } });
    ctx.assert.equal(bobPriv.status, 404);

    // Invalid format -> 400
    ctx.assert.equal((await httpFetch(target, `/try/runs/${pubId}?format=xml`)).status, 400);

    ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: pubHtmlRes.status }, "replay viewer HTML failed");
    ctx.assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: bobPriv.status === 200, status: bobPriv.status }, "private replay HTML leaked to another user");
  },
);

defineSuperCase(
  {
    id: "T3-PRL-21",
    feature: "A4-C02",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-LIVE-DEPLOY", "ORA-ACCESS-ACL"],
    title: "Pairwise: /try/player/?embed=cabinet&cabinet=1 rewrites data-cabinet, isolates signed-in vs anonymous save scope, and keeps strict CSP",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);

    const anonRes = await httpFetch(target, "/try/player/?app=midway&embed=cabinet&cabinet=1");
    ctx.assert.equal(anonRes.status, 200);
    const anonHtml = await anonRes.text();
    ctx.assert.equal(anonHtml.includes('data-cabinet="1"'), true);
    ctx.assert.equal(anonHtml.includes('data-private-saves="device"'), true);
    ctx.assert.equal(anonHtml.includes("/try/community/palette.mjs"), false);
    ctx.assert.equal(anonHtml.includes("/try/community/panel.mjs"), false);
    const anonCsp = parseCspDirectives(anonRes.headers.get("content-security-policy") || "");
    ctx.assert.deepEqual(anonCsp.get("default-src"), ["'none'"]);
    ctx.assert.deepEqual(anonCsp.get("frame-ancestors"), ["'self'"]);
    ctx.assert.equal((anonCsp.get("connect-src") || []).includes("'self'"), true);

    const authRes = await httpFetch(target, "/try/player/?app=midway&embed=cabinet&cabinet=1", {
      headers: { cookie: alice.cookie },
    });
    ctx.assert.equal(authRes.status, 200);
    ctx.assert.equal(authRes.headers.get("cache-control"), "private, no-store");
    const authHtml = await authRes.text();
    ctx.assert.equal(authHtml.includes('data-cabinet="1"'), true);
    ctx.assert.equal(authHtml.includes(`data-private-saves="${alice.actorId}"`), true);

    // Without cabinet=1, data-cabinet is absent and palette.mjs is mounted
    const normRes = await httpFetch(target, "/try/player/?app=midway");
    ctx.assert.equal(normRes.status, 200);
    const normHtml = await normRes.text();
    ctx.assert.equal(normHtml.includes('data-cabinet="1"'), false);
    ctx.assert.equal(normHtml.includes("/try/community/palette.mjs"), true);

    ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: authRes.status }, "cabinet player HTML failed");
    const anonMineStatus = (await httpFetch(target, "/try/runs/?mine=1")).status;
    ctx.assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: anonMineStatus === 200, status: anonMineStatus }, "anonymous mine=1 not rejected");
  },
);

defineSuperCase(
  {
    id: "T3-PRL-22",
    feature: "A3-04",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-A11Y-MOBILE", "ORA-LIVE-DEPLOY"],
    title: "Pairwise: Playwright Chromium opens standalone replay viewer for public run as anonymous and private run as owner",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const pubId = makeRunId("pw-pub");
    const privId = makeRunId("pw-priv");
    const pubRun = buildGenericRun({ runId: pubId, appId: "pairwise-pw", owner: alice.actorId, settings: {}, startedAt: 1_700_119_000_000, publicGraph: true });
    const privRun = buildGenericRun({ runId: privId, appId: "pairwise-pw", owner: alice.actorId, settings: {}, startedAt: 1_700_119_001_000, publicGraph: false });
    ctx.assert.equal((await uploadRun(target, alice, pubRun.header, pubRun.frames)).framesRes.status, 200);
    ctx.assert.equal((await uploadRun(target, alice, privRun.header, privRun.frames)).framesRes.status, 200);

    // Anonymous loads public replay viewer
    await withFreshPage(target, {}, async ({ page, pageErrors, consoleErrors, failedAssets }) => {
      const expectedValidatorUrl = `${target.origin}/try/validators/v1/sha256/${pubRun.header.buildSha256}.wasm`;
      const consoleErrorEntries = [];
      page.on("console", (msg) => {
        if (msg.type() === "error") {
          consoleErrorEntries.push({ text: msg.text(), url: msg.location()?.url || "" });
        }
      });
      const nav = await page.goto(`${target.origin}/try/runs/${pubId}?format=html`, { waitUntil: "networkidle" });
      ctx.assert.equal(nav.status(), 200);
      await page.locator(`main[data-run-viewer][data-run-id="${pubId}"]`).waitFor({ state: "visible" });
      await page.locator("#replay-verify-status").waitFor({ state: "attached", timeout: 10000 });
      const metrics = await page.evaluate(() => ({
        landmarksCount: document.querySelectorAll("main, header, nav, footer, [role='status']").length,
        scrollWidth: document.documentElement.scrollWidth,
        innerWidth: window.innerWidth,
        controlsVisible: Boolean(document.querySelector("main[data-run-viewer]")),
      }));
      ctx.assert.deepEqual(pageErrors, []);
      // replay-viewer looks up immutable validator WASM for non-rally buildSha256;
      // verify every application asset returned 200 and only the unpublished synthetic validator 404'd (never swallow 5xx or /favicon.ico).
      const nonValidator404s = failedAssets.filter(
        (a) => !(a.status === 404 && a.url === expectedValidatorUrl),
      );
      ctx.assert.deepEqual(nonValidator404s, []);
      ctx.assert.equal(consoleErrors.length, consoleErrorEntries.length);
      const unexpectedConsoleErrors = consoleErrorEntries.filter(
        (e) =>
          !(
            e.text === "Failed to load resource: the server responded with a status of 404 (Not Found)" &&
            e.url === expectedValidatorUrl
          ),
      );
      ctx.assert.deepEqual(unexpectedConsoleErrors, []);
      ctx.assertOracle("ORA-A11Y-MOBILE", metrics, "public replay viewer layout/a11y failed");
      ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: nav.status(), assetErrors: nonValidator404s }, "public replay viewer assets failed");
    });

    // Signed-in owner loads private replay viewer
    await withFreshPage(target, { cookie: alice.cookie }, async ({ page, pageErrors, failedAssets }) => {
      const nav = await page.goto(`${target.origin}/try/runs/${privId}?format=html`, { waitUntil: "domcontentloaded" });
      ctx.assert.equal(nav.status(), 200);
      await page.locator(`main[data-run-viewer][data-run-id="${privId}"]`).waitFor({ state: "visible" });
      ctx.assert.deepEqual(pageErrors, []);
      const privNonVal404 = failedAssets.filter(
        (a) => !(a.status === 404 && a.url.endsWith(`/try/validators/v1/sha256/${privRun.header.buildSha256}.wasm`)),
      );
      ctx.assert.deepEqual(privNonVal404, []);
    });
  },
);

defineSuperCase(
  {
    id: "T3-PRL-23",
    feature: "A4-C02",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-A11Y-MOBILE", "ORA-LIVE-DEPLOY"],
    title: "Pairwise: Playwright Chromium loads /try/player/?embed=cabinet&cabinet=1 applying both data-embed and data-cabinet without overflow",
  },
  async (ctx) => {
    const target = await getTarget();
    await withFreshPage(target, { viewport: { width: 1024, height: 720 } }, async ({ page, pageErrors }) => {
      const nav = await page.goto(`${target.origin}/try/player/?app=midway&embed=cabinet&cabinet=1`, { waitUntil: "domcontentloaded" });
      ctx.assert.equal(nav.status(), 200);
      await page.locator('body[data-cabinet="1"]').waitFor({ state: "attached" });
      await page.waitForFunction(() => document.body.dataset.embed === "cabinet" && document.body.dataset.state === "library", undefined, { timeout: 10000 });
      const metrics = await page.evaluate(() => ({
        embedAttr: document.body.dataset.embed,
        cabinetAttr: document.body.dataset.cabinet,
        privateSavesAttr: document.body.dataset.privateSaves,
        stateAttr: document.body.dataset.state,
        landmarksCount: document.querySelectorAll("main, header, nav, section, [role='status']").length,
        scrollWidth: document.documentElement.scrollWidth,
        innerWidth: window.innerWidth,
        controlsVisible: Boolean(document.querySelector("main") && document.body.innerText.includes("MIDWAY")),
      }));
      ctx.assert.equal(metrics.embedAttr, "cabinet");
      ctx.assert.equal(metrics.cabinetAttr, "1");
      ctx.assert.equal(metrics.privateSavesAttr, "device");
      ctx.assert.equal(metrics.stateAttr, "library");
      ctx.assert.deepEqual(pageErrors, []);
      ctx.assertOracle("ORA-A11Y-MOBILE", metrics, "cabinet embed layout/a11y failed");
      ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: nav.status() }, "cabinet embed status failed");
    });
  },
);

defineSuperCase(
  {
    id: "T3-PRL-24",
    feature: "A3-01",
    tier: 3,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY", "ORA-RANK-TRUST"],
    title: "Pairwise: public pagination cursor on /try/runs and owner-only /try/runs?mine=1 enforce strict isolation across accounts",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const bob = await signInLaunchpad(target);
    const appId = `t3-prl-pg-${crypto.randomUUID().slice(0, 8)}`;
    const baseTs = 1_700_120_000_000;

    for (let i = 0; i < 3; i++) {
      const r = buildGenericRun({
        runId: makeRunId(`pg-${i}`),
        appId,
        owner: alice.actorId,
        settings: { idx: i },
        startedAt: baseTs + i * 1000,
        publicGraph: i < 2,
      });
      ctx.assert.equal((await uploadRun(target, alice, r.header, r.frames)).framesRes.status, 200);
    }

    // Anonymous list sees only 2 public runs via keyset cursor pagination
    const p1 = await (await httpFetch(target, `/try/runs?appId=${appId}&limit=1`)).json();
    ctx.assert.equal(p1.items.length, 1);
    ctx.assert.equal(typeof p1.nextCursor, "string");
    const p2 = await (await httpFetch(target, `/try/runs?appId=${appId}&limit=1&before=${encodeURIComponent(p1.nextCursor)}`)).json();
    ctx.assert.equal(p2.items.length, 1);
    ctx.assert.equal(p2.nextCursor, null);
    ctx.assert.notEqual(p1.items[0].runId, p2.items[0].runId);

    // Owner mine=1 sees all 3; Bob mine=1 sees 0
    const aliceMine = await (await httpFetch(target, `/try/runs?mine=1&appId=${appId}`, { headers: { cookie: alice.cookie } })).json();
    ctx.assert.equal(aliceMine.items.length, 3);
    const bobMine = await (await httpFetch(target, `/try/runs?mine=1&appId=${appId}`, { headers: { cookie: bob.cookie } })).json();
    ctx.assert.equal(bobMine.items.length, 0);

    // Invalid cursor/limit rejected with 400
    ctx.assert.equal((await httpFetch(target, `/try/runs?appId=${appId}&before=not-a-cursor`)).status, 400);
    ctx.assert.equal((await httpFetch(target, `/try/runs?appId=${appId}&limit=51`)).status, 400);

    const p1BundleRes = await httpFetch(target, `/try/runs/${p1.items[0].runId}?format=json`);
    ctx.assert.equal(p1BundleRes.status, 200);
    const p1Bundle = await p1BundleRes.json();
    const leagueBody = await (await httpFetch(target, `/try/league/api?scope=${appId}`)).json();
    ctx.assertOracle(
      "ORA-RUN-REPLAY",
      {
        header: oracleHeader(p1Bundle.header),
        frames: p1Bundle.frames,
      },
      "paginated run header/frames invalid",
    );
    ctx.assertOracle("ORA-RANK-TRUST", { appId, rows: leagueBody.rows, includeOffline: false }, "league scope check failed");
  },
);
