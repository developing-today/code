import { createHash, randomBytes } from "node:crypto";
import { readFile } from "node:fs/promises";
import {
  acquireTarget,
  httpFetch,
  openBrowserSession,
  signInLaunchpad,
} from "../harness/clients.mjs";
import { defineSuperCase, onSuiteCleanup } from "../harness/oracles.mjs";

const utf8 = new TextEncoder();
const HEX64_RE = /^[0-9a-f]{64}$/;

let sharedTarget = null;
let targetPromise = null;
let sharedBrowser = null;
let browserPromise = null;
const actorCache = new Map();

async function getTarget() {
  if (sharedTarget) return sharedTarget;
  if (!targetPromise) {
    targetPromise = acquireTarget().then((t) => {
      sharedTarget = t;
      return t;
    });
  }
  return targetPromise;
}

async function getBrowser() {
  if (sharedBrowser) return sharedBrowser;
  if (!browserPromise) {
    const t = await getTarget();
    browserPromise = openBrowserSession(t, { viewport: { width: 1280, height: 800 } }).then((b) => {
      sharedBrowser = b;
      return b;
    });
  }
  return browserPromise;
}

onSuiteCleanup(async () => {
  if (sharedBrowser) {
    const b = sharedBrowser;
    sharedBrowser = null;
    await b.close();
  }
  if (sharedTarget) {
    const t = sharedTarget;
    sharedTarget = null;
    await t.dispose();
  }
});

async function getActor(label) {
  if (!actorCache.has(label)) {
    const t = await getTarget();
    actorCache.set(label, await signInLaunchpad(t));
  }
  return actorCache.get(label);
}

async function freshActor() {
  const t = await getTarget();
  return signInLaunchpad(t);
}

function sha256Hex(input) {
  return createHash("sha256").update(input).digest("hex");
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

function hashSettings(settings = {}) {
  return sha256Hex(canonicalJson(settings));
}

function makeRunId(prefix = "e2e") {
  return `${prefix}-${Date.now().toString(36)}-${randomBytes(6).toString("hex")}`.slice(0, 80);
}

// Independent fixed-step Rally reference oracle matching published cabinet rules.
const rallyClamp = (x, a, b) => Math.max(a, Math.min(x, b));
function rallyServe(seed = 0) {
  return {
    seed,
    tick: 0,
    x: 240,
    y: 312 - 15,
    vx: seed % 2 ? -1.25 : 1.25,
    vy: -3.4,
    pad: 240,
    score: 0,
    lives: 3,
    returns: 0,
    chain: 0,
    spark: -100,
  };
}
function rallyAdvance(s, { direction = 0, target = null } = {}) {
  if (s.lives === 0 || s.tick >= 1440) return s;
  const r = { ...s, tick: s.tick + 1 };
  const reach = Math.max(32, 53 - s.returns * 1.2);
  const move = target == null ? direction * 7 : rallyClamp(target - s.pad, -9, 9);
  r.pad = rallyClamp(s.pad + move, 26 + reach, 480 - 26 - reach);
  r.x += r.vx;
  r.y += r.vy;
  if (r.x < 26 || r.x > 480 - 26) {
    r.x = rallyClamp(r.x, 26, 480 - 26);
    r.vx = -r.vx;
  }
  if (r.y < 55) {
    r.y = 55;
    r.vy = -r.vy;
  }
  const hoopX = 240 + Math.round(146 * Math.sin(((s.seed % 300) + s.tick) * 0.028));
  if ((s.y < 120) !== (r.y < 120) && Math.abs(r.x - hoopX) < 34) {
    r.score += 4;
    r.spark = r.tick;
  }
  if (r.y >= 312 && s.y < 312 && Math.abs(r.x - r.pad) <= reach + 6) {
    const slice = rallyClamp((r.x - r.pad) / reach, -1, 1);
    r.vx = rallyClamp(slice * 3.9 + move * 0.15, -4.75, 4.75);
    r.vy = -Math.min(6, 3.4 + ++r.returns * 0.23);
    r.y = 312;
    r.score += Math.min(5, ++r.chain);
  }
  if (r.y >= 355) {
    r.lives--;
    r.chain = 0;
    r.x = r.pad;
    r.y = 312 - 15;
    r.vy = -3.4;
    r.vx = r.x > 240 ? -1.6 : 1.6;
  }
  return r;
}

function buildRallyRun({
  runId,
  seed = 7,
  startedAt = Date.now() - 2000,
  tickInputs = [],
  publicGraph = false,
  offline = false,
  includeNextTick = false,
  corruptFinalHash = false,
  buildSha256 = "rally-1",
}) {
  const settings = {};
  const header = {
    format: "id.run/v1",
    runId,
    appId: "rally",
    buildSha256,
    modeRoot: "arcade",
    seed: String(seed),
    settings,
    settingsHash: hashSettings(settings),
    startedAt,
    participants: [{ seat: 1, playerId: "local" }],
    offline,
    consent: { privateArchive: true, publicGraph },
  };
  let state = rallyServe(seed);
  let seq = 1;
  let nowMs = startedAt;
  const frames = [
    { seq: seq++, kind: "start", dtMs: 0, nowMs, seat: 0, offline, payload: { paused: false } },
  ];
  let curInput = {};
  for (let i = 0; i < tickInputs.length; i++) {
    const input = tickInputs[i];
    if (input) {
      curInput = input;
      frames.push({ seq: seq++, kind: "input", dtMs: 0, nowMs, seat: 1, offline, payload: input });
    }
    nowMs += 16;
    frames.push({
      seq: seq++,
      kind: "tick",
      mode: "play",
      dtMs: 16,
      nowMs,
      seat: 0,
      offline,
      payload: { interval: 16, now: nowMs },
    });
    state = rallyAdvance(state, curInput);
  }
  if (includeNextTick) {
    frames.push({ seq: seq++, kind: "pause", dtMs: 0, nowMs, seat: 0, offline, payload: {} });
    nowMs += 16;
    frames.push({
      seq: seq++,
      kind: "tick",
      mode: "next_tick",
      dtMs: 16,
      nowMs,
      seat: 0,
      offline,
      payload: { interval: 16, now: nowMs },
    });
    state = rallyAdvance(state, curInput);
    frames.push({ seq: seq++, kind: "resume", dtMs: 0, nowMs, seat: 0, offline, payload: {} });
  }
  let endHash = sha256Hex(canonicalJson(state));
  if (corruptFinalHash) {
    endHash = (endHash[0] === "0" ? "1" : "0") + endHash.slice(1);
  }
  frames.push({
    seq: seq++,
    kind: "end",
    dtMs: 0,
    nowMs,
    seat: 0,
    offline,
    payload: { reason: "complete" },
    stateHash: endHash,
  });
  return { header, frames, finalHash: endHash, finalState: state };
}

async function postJson(path, actor, body, extraHeaders = {}) {
  const target = await getTarget();
  const text = JSON.stringify(body);
  return httpFetch(target, path, {
    method: "POST",
    headers: {
      origin: target.origin,
      ...(actor ? { cookie: actor.cookie } : {}),
      "content-type": "application/json",
      "content-length": String(utf8.encode(text).length),
      ...extraHeaders,
    },
    body: text,
  });
}

async function startRun(actor, header, extra = {}) {
  return postJson("/try/runs/start", actor, { ...header, ...extra });
}

async function sendFrames(actor, runId, frames) {
  return postJson(`/try/runs/${encodeURIComponent(runId)}/frames`, actor, { frames });
}

async function verifyRun(actor, runId) {
  return postJson(`/try/runs/${encodeURIComponent(runId)}/verify`, actor, {});
}

async function deleteRun(actor, runId) {
  const target = await getTarget();
  return httpFetch(target, `/try/runs/${encodeURIComponent(runId)}`, {
    method: "DELETE",
    headers: {
      origin: target.origin,
      ...(actor ? { cookie: actor.cookie } : {}),
    },
  });
}

function makeStandardHeader({
  runId = makeRunId("std"),
  appId = "sokoban",
  seed = 12345,
  settings = { difficulty: "normal" },
  buildSha256 = "a".repeat(64),
  startedAt = Date.now() - 1000,
  offline = false,
  publicGraph = false,
  participants = [{ seat: 1, playerId: "local" }],
} = {}) {
  return {
    format: "id.run/v1",
    runId,
    appId,
    buildSha256,
    modeRoot: "player",
    seed: String(seed),
    settings,
    settingsHash: hashSettings(settings),
    startedAt,
    participants,
    offline,
    consent: { privateArchive: true, publicGraph },
  };
}

// ---------------------------------------------------------------------------
// A3-01: Run lifecycle, R2 offload, idempotency, pagination, HTML, DELETE
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M2-A301-01",
    feature: "A3-01",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Full id.run/v1 lifecycle persists all frame kinds and reads back identically",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const startedAt = Date.now() - 1000;
    const header = makeStandardHeader({ runId: makeRunId("life"), startedAt });
    const startRes = await startRun(actor, header);
    ctx.assert.equal(startRes.status, 200);
    const altSettings = { difficulty: "hard" };
    const frames = [
      { seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, seat: 0, offline: false, payload: {} },
      { seq: 2, kind: "input", dtMs: 10, nowMs: startedAt + 10, seat: 1, offline: false, payload: { text: "right" } },
      { seq: 3, kind: "tick", mode: "play", dtMs: 16, nowMs: startedAt + 26, seat: 0, offline: false, payload: { interval: 16, now: startedAt + 26 } },
      { seq: 4, kind: "pause", dtMs: 4, nowMs: startedAt + 30, seat: 0, offline: false, payload: {} },
      { seq: 5, kind: "tick", mode: "next_tick", dtMs: 16, nowMs: startedAt + 46, seat: 0, offline: false, payload: { interval: 16, now: startedAt + 46 } },
      { seq: 6, kind: "resume", dtMs: 4, nowMs: startedAt + 50, seat: 0, offline: false, payload: {} },
      { seq: 7, kind: "setting", dtMs: 0, nowMs: startedAt + 50, seat: 0, offline: false, payload: { settings: altSettings, settingsHash: hashSettings(altSettings) } },
      { seq: 8, kind: "checkpoint", dtMs: 0, nowMs: startedAt + 50, seat: 0, offline: false, payload: {}, stateHash: "b".repeat(64) },
      { seq: 9, kind: "restart", dtMs: 10, nowMs: startedAt + 60, seat: 0, offline: false, payload: { seed: "99" } },
      { seq: 10, kind: "end", dtMs: 10, nowMs: startedAt + 70, seat: 0, offline: false, payload: { reason: "done" }, stateHash: "c".repeat(64) },
    ];
    const fRes = await sendFrames(actor, header.runId, frames);
    ctx.assert.equal(fRes.status, 200);
    const fJson = await fRes.json();
    ctx.assert.equal(fJson.nextSeq, 11);
    ctx.assert.equal(fJson.run.status, "ended");
    ctx.assert.equal(fJson.run.nextTickAssisted, true);
    ctx.assert.equal(fJson.run.settingsChanged, true);
    ctx.assert.equal(fJson.run.restarted, true);
    ctx.assert.equal(fJson.run.ticks, 2);

    const getRes = await httpFetch(target, `/try/runs/${header.runId}?format=json`, {
      headers: { cookie: actor.cookie },
    });
    ctx.assert.equal(getRes.status, 200);
    const bundle = await getRes.json();
    ctx.assert.equal(bundle.frames.length, 10);
    ctx.assert.equal(bundle.summary.finalStateHash, "c".repeat(64));
    ctx.assertOracle(
      "ORA-RUN-REPLAY",
      {
        header: {
          runId: bundle.header.runId,
          appId: bundle.header.appId,
          seed: bundle.header.seed,
          settings: bundle.header.settings,
          buildSha256: bundle.header.buildSha256,
          offline: bundle.header.offline,
        },
        frames: bundle.frames,
      },
      "Full lifecycle transcript failed oracle",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M2-A301-02",
    feature: "A3-01",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY", "ORA-BAO-STREAM"],
    title: "Batch >4096 bytes offloads to R2 GRAPH_BLOBS and reads back byte-intact via GET /try/runs/:id",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const startedAt = Date.now() - 2000;
    const header = makeStandardHeader({ runId: makeRunId("r2off"), startedAt });
    ctx.assert.equal((await startRun(actor, header)).status, 200);

    const frames = [
      { seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, seat: 0, offline: false, payload: {} },
    ];
    for (let i = 2; i <= 55; i++) {
      const nowMs = startedAt + (i - 1) * 16;
      frames.push({
        seq: i,
        kind: "input",
        dtMs: 16,
        nowMs,
        seat: 1,
        offline: false,
        payload: { text: `step-${i}-${"x".repeat(48)}` },
      });
    }
    const endNow = startedAt + 55 * 16;
    frames.push({ seq: 56, kind: "end", dtMs: 16, nowMs: endNow, seat: 0, offline: false, payload: {}, stateHash: "d".repeat(64) });
    ctx.assert.equal(utf8.encode(canonicalJson(frames)).byteLength > 4096, true);

    const fRes = await sendFrames(actor, header.runId, frames);
    ctx.assert.equal(fRes.status, 200);

    const getRes = await httpFetch(target, `/try/runs/${header.runId}?format=json`, {
      headers: { cookie: actor.cookie },
    });
    ctx.assert.equal(getRes.status, 200);
    const bundle = await getRes.json();
    ctx.assert.equal(bundle.frames.length, 56);
    const expectedHash = sha256Hex(canonicalJson(frames.map((f) => f.payload)));
    const actualHash = sha256Hex(canonicalJson(bundle.frames.map((f) => f.payload)));
    ctx.assertOracle("ORA-RUN-REPLAY", { header: bundle.header, frames: bundle.frames }, "R2 offloaded run invalid");
    ctx.assertOracle("ORA-BAO-STREAM", { expectedDigest: expectedHash, actualDigest: actualHash }, "R2 offloaded payload digest mismatch");
  },
);

defineSuperCase(
  {
    id: "T1-M2-A301-03",
    feature: "A3-01",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Duplicate start/frames are idempotent while conflicting headers, batches, or gaps return 409",
  },
  async (ctx) => {
    const actor = await freshActor();
    const startedAt = Date.now() - 1000;
    const header = makeStandardHeader({ runId: makeRunId("idem"), startedAt });
    const s1 = await startRun(actor, header);
    ctx.assert.equal(s1.status, 200);

    const s2 = await startRun(actor, header);
    ctx.assert.equal(s2.status, 200);
    ctx.assert.equal((await s2.json()).duplicate, true);

    const conflictHeader = { ...header, seed: "99999" };
    const s3 = await startRun(actor, conflictHeader);
    ctx.assert.equal(s3.status, 409);

    const batch1 = [{ seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, seat: 0, offline: false, payload: {} }];
    ctx.assert.equal((await sendFrames(actor, header.runId, batch1)).status, 200);
    const dupBatch = await sendFrames(actor, header.runId, batch1);
    ctx.assert.equal(dupBatch.status, 200);
    ctx.assert.equal((await dupBatch.json()).duplicate, true);

    const conflictBatch = [{ seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, seat: 0, offline: false, payload: { paused: true } }];
    ctx.assert.equal((await sendFrames(actor, header.runId, conflictBatch)).status, 409);

    const gapBatch = [{ seq: 5, kind: "input", dtMs: 0, nowMs: startedAt, seat: 1, offline: false, payload: { text: "gap" } }];
    ctx.assert.equal((await sendFrames(actor, header.runId, gapBatch)).status, 409);

    const target = await getTarget();
    const bundle = await (await httpFetch(target, `/try/runs/${header.runId}?format=json`, { headers: { cookie: actor.cookie } })).json();
    ctx.assert.equal(bundle.frames.length, 1);
    ctx.assertOracle("ORA-RUN-REPLAY", { header: bundle.header, frames: bundle.frames }, "Idempotency server transcript check");
  },
);

defineSuperCase(
  {
    id: "T1-M2-A301-04",
    feature: "A3-01",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY", "ORA-PORT-CAP"],
    title: "GET /try/runs?mine=1 paginates owner runs and isolates private runs from other actors/anon",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await freshActor();
    const other = await freshActor();
    const ids = [];
    const baseTime = Date.now() - 5000;
    for (let i = 0; i < 3; i++) {
      const h = makeStandardHeader({ runId: makeRunId(`priv${i}`), startedAt: baseTime + i * 100, publicGraph: false });
      ctx.assert.equal((await startRun(owner, h)).status, 200);
      ids.push(h.runId);
    }

    const anonMine = await httpFetch(target, "/try/runs?mine=1");
    ctx.assert.equal(anonMine.status, 401);

    const otherGet = await httpFetch(target, `/try/runs/${ids[0]}?format=json`, { headers: { cookie: other.cookie } });
    ctx.assert.equal(otherGet.status, 404);

    const p1Res = await httpFetch(target, "/try/runs?mine=1&limit=2", { headers: { cookie: owner.cookie } });
    ctx.assert.equal(p1Res.status, 200);
    const p1 = await p1Res.json();
    ctx.assert.equal(p1.items.length, 2);
    ctx.assert.equal(typeof p1.nextCursor, "string");

    const p2Res = await httpFetch(target, `/try/runs?mine=1&limit=2&before=${encodeURIComponent(p1.nextCursor)}`, {
      headers: { cookie: owner.cookie },
    });
    ctx.assert.equal(p2Res.status, 200);
    const p2 = await p2Res.json();
    ctx.assert.equal(p2.items.length, 1);
    ctx.assert.equal(p2.nextCursor, null);

    const seen = [...p1.items, ...p2.items].map((r) => r.runId);
    ctx.assert.deepEqual(new Set(seen), new Set(ids));
    ctx.assertOracle(
      "ORA-PORT-CAP",
      { unauthorizedAllowed: anonMine.status < 400 || otherGet.status < 400 },
      "Private run ACL",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M2-A301-05",
    feature: "A3-01",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "publicGraph: true publishes ended run to anonymous GET /try/runs and /try/runs/:id with CORS *",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await freshActor();
    const appId = "sokoban";
    const r = buildRallyRun({ runId: makeRunId("pubrun"), publicGraph: true });
    r.header.appId = appId;
    r.header.buildSha256 = "e".repeat(64);
    ctx.assert.equal((await startRun(owner, r.header)).status, 200);
    ctx.assert.equal((await sendFrames(owner, r.header.runId, r.frames)).status, 200);

    const listRes = await httpFetch(target, `/try/runs?appId=${appId}&limit=50`);
    ctx.assert.equal(listRes.status, 200);
    ctx.assert.equal(listRes.headers.get("access-control-allow-origin"), "*");
    const listData = await listRes.json();
    ctx.assert.equal(listData.items.some((x) => x.runId === r.header.runId), true);

    const getRes = await httpFetch(target, `/try/runs/${r.header.runId}?format=json`);
    ctx.assert.equal(getRes.status, 200);
    ctx.assert.equal(getRes.headers.get("access-control-allow-origin"), "*");
    const bundle = await getRes.json();
    ctx.assert.equal(bundle.header.runId, r.header.runId);
    ctx.assertOracle("ORA-RUN-REPLAY", { header: bundle.header, frames: bundle.frames }, "Public run readable");
  },
);

defineSuperCase(
  {
    id: "T1-M2-A301-06",
    feature: "A3-01",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY", "ORA-PORT-CAP"],
    title: "GET /try/runs/:id?format=html and Accept: text/html serve CSP-locked replay viewer HTML",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await freshActor();
    const header = makeStandardHeader({ runId: makeRunId("htmlv"), publicGraph: true });
    ctx.assert.equal((await startRun(owner, header)).status, 200);

    const resQ = await httpFetch(target, `/try/runs/${header.runId}?format=html`);
    ctx.assert.equal(resQ.status, 200);
    ctx.assert.match(resQ.headers.get("content-type") || "", /text\/html/i);
    ctx.assert.equal(resQ.headers.get("x-content-type-options"), "nosniff");
    ctx.assert.equal(resQ.headers.get("referrer-policy"), "no-referrer");
    ctx.assert.match(resQ.headers.get("content-security-policy") || "", /default-src 'none'/);
    const html = await resQ.text();
    ctx.assert.match(html, new RegExp(`data-run-viewer data-run-id="${header.runId}"`));
    ctx.assert.match(html, /\/try\/player\/replay-viewer\.mjs/);

    const resAccept = await httpFetch(target, `/try/runs/${header.runId}`, {
      headers: { accept: "text/html,application/json;q=0.5" },
    });
    ctx.assert.equal(resAccept.status, 200);
    ctx.assert.match(resAccept.headers.get("content-type") || "", /text\/html/i);
  },
);

defineSuperCase(
  {
    id: "T1-M2-A301-07",
    feature: "A3-01",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY", "ORA-PORT-CAP"],
    title: "DELETE /try/runs/:id removes run from DO and D1, blocks non-owner/anon, and blocks post-end frames",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await freshActor();
    const other = await freshActor();
    const startedAt = Date.now() - 1000;
    const header = makeStandardHeader({ runId: makeRunId("delrun"), startedAt, publicGraph: true });
    ctx.assert.equal((await startRun(owner, header)).status, 200);
    const frames = [
      { seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, seat: 0, offline: false, payload: {} },
      { seq: 2, kind: "end", dtMs: 10, nowMs: startedAt + 10, seat: 0, offline: false, payload: {}, stateHash: "1".repeat(64) },
    ];
    ctx.assert.equal((await sendFrames(owner, header.runId, frames)).status, 200);

    const postEnd = await sendFrames(owner, header.runId, [
      { seq: 3, kind: "input", dtMs: 0, nowMs: startedAt + 10, seat: 1, offline: false, payload: { text: "late" } },
    ]);
    ctx.assert.equal(postEnd.status, 409);

    const anonDel = await deleteRun(null, header.runId);
    ctx.assert.equal(anonDel.status, 401);
    const otherDel = await deleteRun(other, header.runId);
    ctx.assert.equal(otherDel.status, 404);
    ctx.assert.equal((await deleteRun(owner, header.runId)).status, 200);

    const afterGet = await httpFetch(target, `/try/runs/${header.runId}?format=json`, { headers: { cookie: owner.cookie } });
    ctx.assert.equal(afterGet.status, 404);
    const afterAnon = await httpFetch(target, `/try/runs/${header.runId}?format=json`);
    ctx.assert.equal(afterAnon.status, 404);

    ctx.assertOracle(
      "ORA-PORT-CAP",
      { unauthorizedAllowed: anonDel.status < 400 || otherDel.status < 400 },
      "Delete ACL",
    );
  },
);

// ---------------------------------------------------------------------------
// A3-02: Distinct mode: "play" vs "next_tick" & nextTick normalization
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M2-A302-01",
    feature: "A3-02",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Continuous play run keeps nextTickAssisted=false while next_tick sets nextTickAssisted=true",
  },
  async (ctx) => {
    const actor = await freshActor();
    const t0 = Date.now() - 1000;
    const hPlay = makeStandardHeader({ runId: makeRunId("play"), startedAt: t0 });
    ctx.assert.equal((await startRun(actor, hPlay)).status, 200);
    const fPlay = [
      { seq: 1, kind: "start", dtMs: 0, nowMs: t0, seat: 0, offline: false, payload: {} },
      { seq: 2, kind: "tick", mode: "play", dtMs: 16, nowMs: t0 + 16, seat: 0, offline: false, payload: { interval: 16, now: t0 + 16 } },
      { seq: 3, kind: "end", dtMs: 0, nowMs: t0 + 16, seat: 0, offline: false, payload: {}, stateHash: "2".repeat(64) },
    ];
    const rPlay = await (await sendFrames(actor, hPlay.runId, fPlay)).json();
    ctx.assert.equal(rPlay.run.nextTickAssisted, false);

    const hStep = makeStandardHeader({ runId: makeRunId("step"), startedAt: t0 });
    ctx.assert.equal((await startRun(actor, hStep)).status, 200);
    const fStep = [
      { seq: 1, kind: "start", dtMs: 0, nowMs: t0, seat: 0, offline: false, payload: {} },
      { seq: 2, kind: "pause", dtMs: 0, nowMs: t0, seat: 0, offline: false, payload: {} },
      { seq: 3, kind: "tick", mode: "next_tick", dtMs: 16, nowMs: t0 + 16, seat: 0, offline: false, payload: { interval: 16, now: t0 + 16 } },
      { seq: 4, kind: "end", dtMs: 0, nowMs: t0 + 16, seat: 0, offline: false, payload: {}, stateHash: "3".repeat(64) },
    ];
    const rStep = await (await sendFrames(actor, hStep.runId, fStep)).json();
    ctx.assert.equal(rStep.run.nextTickAssisted, true);

    const target = await getTarget();
    const bPlay = await (await httpFetch(target, `/try/runs/${hPlay.runId}?format=json`, { headers: { cookie: actor.cookie } })).json();
    const bStep = await (await httpFetch(target, `/try/runs/${hStep.runId}?format=json`, { headers: { cookie: actor.cookie } })).json();
    ctx.assertOracle("ORA-RUN-REPLAY", { header: bPlay.header, frames: bPlay.frames }, "Play frames");
    ctx.assertOracle("ORA-RUN-REPLAY", { header: bStep.header, frames: bStep.frames }, "Next-tick frames");
  },
);

defineSuperCase(
  {
    id: "T1-M2-A302-02",
    feature: "A3-02",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Play tick while paused is rejected 409 and next_tick while playing is rejected 409",
  },
  async (ctx) => {
    const actor = await freshActor();
    const t0 = Date.now() - 1000;
    const h = makeStandardHeader({ runId: makeRunId("modeg"), startedAt: t0 });
    ctx.assert.equal((await startRun(actor, h)).status, 200);
    ctx.assert.equal(
      (await sendFrames(actor, h.runId, [{ seq: 1, kind: "start", dtMs: 0, nowMs: t0, seat: 0, offline: false, payload: {} }])).status,
      200,
    );

    const stepWhilePlaying = await sendFrames(actor, h.runId, [
      { seq: 2, kind: "tick", mode: "next_tick", dtMs: 16, nowMs: t0 + 16, seat: 0, offline: false, payload: { interval: 16, now: t0 + 16 } },
    ]);
    ctx.assert.equal(stepWhilePlaying.status, 409);

    ctx.assert.equal(
      (await sendFrames(actor, h.runId, [{ seq: 2, kind: "pause", dtMs: 0, nowMs: t0, seat: 0, offline: false, payload: {} }])).status,
      200,
    );
    const playWhilePaused = await sendFrames(actor, h.runId, [
      { seq: 3, kind: "tick", mode: "play", dtMs: 16, nowMs: t0 + 16, seat: 0, offline: false, payload: { interval: 16, now: t0 + 16 } },
    ]);
    ctx.assert.equal(playWhilePaused.status, 409);
    ctx.assertOracle("ORA-RUN-REPLAY", { pausedPlayTickRejected: playWhilePaused.status === 409 }, "Paused play tick rejected");
  },
);

defineSuperCase(
  {
    id: "T1-M2-A302-03",
    feature: "A3-02",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Legacy kind: nextTick normalizes to tick/next_tick; invalid tick/non-tick mode returns 400",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const t0 = Date.now() - 1000;
    const h = makeStandardHeader({ runId: makeRunId("norm"), startedAt: t0 });
    ctx.assert.equal((await startRun(actor, h)).status, 200);
    const res = await sendFrames(actor, h.runId, [
      { seq: 1, kind: "start", dtMs: 0, nowMs: t0, seat: 0, offline: false, payload: { paused: true } },
      { seq: 2, kind: "nextTick", dtMs: 16, nowMs: t0 + 16, seat: 0, offline: false, payload: { interval: 16, now: t0 + 16 } },
    ]);
    ctx.assert.equal(res.status, 200);
    const j = await res.json();
    ctx.assert.equal(j.run.nextTickAssisted, true);

    const bundle = await (await httpFetch(target, `/try/runs/${h.runId}?format=json`, { headers: { cookie: actor.cookie } })).json();
    ctx.assert.equal(bundle.frames[1].kind, "tick");
    ctx.assert.equal(bundle.frames[1].mode, "next_tick");

    const missingMode = await sendFrames(actor, h.runId, [
      { seq: 3, kind: "tick", dtMs: 16, nowMs: t0 + 32, seat: 0, offline: false, payload: {} },
    ]);
    ctx.assert.equal(missingMode.status, 400);

    const extraMode = await sendFrames(actor, h.runId, [
      { seq: 3, kind: "pause", mode: "play", dtMs: 0, nowMs: t0 + 16, seat: 0, offline: false, payload: {} },
    ]);
    ctx.assert.equal(extraMode.status, 400);
    ctx.assertOracle("ORA-RUN-REPLAY", { header: bundle.header, frames: bundle.frames }, "Normalized nextTick transcript");
  },
);

defineSuperCase(
  {
    id: "T1-M2-A302-04",
    feature: "A3-02",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Lifecycle invariants reject non-start first frame, bad dtMs/nowMs, double pause/resume, duplicate start",
  },
  async (ctx) => {
    const actor = await freshActor();
    const t0 = Date.now() - 1000;
    const h = makeStandardHeader({ runId: makeRunId("inv"), startedAt: t0 });
    ctx.assert.equal((await startRun(actor, h)).status, 200);

    const notStart = await sendFrames(actor, h.runId, [{ seq: 1, kind: "input", dtMs: 0, nowMs: t0, seat: 1, offline: false, payload: { text: "a" } }]);
    ctx.assert.equal(notStart.status, 400);

    const badDt = await sendFrames(actor, h.runId, [{ seq: 1, kind: "start", dtMs: 5, nowMs: t0, seat: 0, offline: false, payload: {} }]);
    ctx.assert.equal(badDt.status, 409);

    ctx.assert.equal((await sendFrames(actor, h.runId, [{ seq: 1, kind: "start", dtMs: 0, nowMs: t0, seat: 0, offline: false, payload: {} }])).status, 200);

    const dupStart = await sendFrames(actor, h.runId, [{ seq: 2, kind: "start", dtMs: 0, nowMs: t0, seat: 0, offline: false, payload: {} }]);
    ctx.assert.equal(dupStart.status, 409);

    const resumePlaying = await sendFrames(actor, h.runId, [{ seq: 2, kind: "resume", dtMs: 0, nowMs: t0, seat: 0, offline: false, payload: {} }]);
    ctx.assert.equal(resumePlaying.status, 409);

    const badDelta = await sendFrames(actor, h.runId, [{ seq: 2, kind: "input", dtMs: 10, nowMs: t0 + 50, seat: 1, offline: false, payload: { text: "x" } }]);
    ctx.assert.equal(badDelta.status, 409);

    ctx.assert.equal((await sendFrames(actor, h.runId, [{ seq: 2, kind: "pause", dtMs: 0, nowMs: t0, seat: 0, offline: false, payload: {} }])).status, 200);
    const doublePause = await sendFrames(actor, h.runId, [{ seq: 3, kind: "pause", dtMs: 0, nowMs: t0, seat: 0, offline: false, payload: {} }]);
    ctx.assert.equal(doublePause.status, 409);
  },
);

// ---------------------------------------------------------------------------
// A3-03: Immutable seed, settings, settingsHash, setting deltas, buildSha256
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M2-A303-01",
    feature: "A3-03",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Header canonicalizes seed & sorted-key settingsHash and rejects mismatched settingsHash (400)",
  },
  async (ctx) => {
    const actor = await freshActor();
    const sUnsorted = { z: 1, a: "two", nested: { b: true, a: false } };
    const canonicalHash = hashSettings(sUnsorted);
    const h = makeStandardHeader({ runId: makeRunId("seed"), seed: 42, settings: sUnsorted });
    h.settingsHash = canonicalHash;
    const okRes = await startRun(actor, h);
    ctx.assert.equal(okRes.status, 200);
    const okJson = await okRes.json();
    ctx.assert.equal(okJson.run.seed, "42");
    ctx.assert.equal(okJson.run.settingsHash, canonicalHash);

    const bad = makeStandardHeader({ runId: makeRunId("badsh"), settings: sUnsorted });
    bad.settingsHash = "0".repeat(64);
    ctx.assert.equal((await startRun(actor, bad)).status, 400);
    const target = await getTarget();
    const bundle = await (await httpFetch(target, `/try/runs/${h.runId}?format=json`, { headers: { cookie: actor.cookie } })).json();
    ctx.assertOracle("ORA-RUN-REPLAY", { header: bundle.header }, "Canonical settingsHash");
  },
);

defineSuperCase(
  {
    id: "T1-M2-A303-02",
    feature: "A3-03",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Mid-run setting delta sets settingsChanged=true while keeping header settings immutable",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const t0 = Date.now() - 1000;
    const initSettings = { level: 1, assist: false };
    const nextSettings = { level: 2, assist: true };
    const h = makeStandardHeader({ runId: makeRunId("setd"), startedAt: t0, settings: initSettings });
    ctx.assert.equal((await startRun(actor, h)).status, 200);

    const badDelta = await sendFrames(actor, h.runId, [
      { seq: 1, kind: "start", dtMs: 0, nowMs: t0, seat: 0, offline: false, payload: {} },
      { seq: 2, kind: "setting", dtMs: 0, nowMs: t0, seat: 0, offline: false, payload: { settings: nextSettings, settingsHash: "f".repeat(64) } },
    ]);
    ctx.assert.equal(badDelta.status, 400);

    const okRes = await sendFrames(actor, h.runId, [
      { seq: 1, kind: "start", dtMs: 0, nowMs: t0, seat: 0, offline: false, payload: {} },
      { seq: 2, kind: "settings", dtMs: 0, nowMs: t0, seat: 0, offline: false, payload: { settings: nextSettings, settingsHash: hashSettings(nextSettings) } },
    ]);
    ctx.assert.equal(okRes.status, 200);
    const j = await okRes.json();
    ctx.assert.equal(j.run.settingsChanged, true);

    const bundle = await (await httpFetch(target, `/try/runs/${h.runId}?format=json`, { headers: { cookie: actor.cookie } })).json();
    ctx.assert.deepEqual(bundle.header.settings, initSettings);
    ctx.assert.equal(bundle.header.settingsHash, hashSettings(initSettings));
    ctx.assert.equal(bundle.frames[1].kind, "setting");
    ctx.assertOracle("ORA-RUN-REPLAY", { header: bundle.header, frames: bundle.frames }, "Setting delta immutability");
  },
);

defineSuperCase(
  {
    id: "T1-M2-A303-03",
    feature: "A3-03",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Mismatched buildSha256 on rally run returns 422 build_mismatch on POST /verify",
  },
  async (ctx) => {
    const actor = await freshActor();
    const r = buildRallyRun({ runId: makeRunId("rbld"), buildSha256: "rally-999" });
    ctx.assert.equal((await startRun(actor, r.header)).status, 200);
    ctx.assert.equal((await sendFrames(actor, r.header.runId, r.frames)).status, 200);
    const vRes = await verifyRun(actor, r.header.runId);
    ctx.assert.equal(vRes.status, 422);
    const vJson = await vRes.json();
    ctx.assert.equal(vJson.status, "build_mismatch");
    ctx.assert.equal(vJson.expectedBuildSha256, "rally-1");
    ctx.assert.equal(vJson.actualBuildSha256, "rally-999");
  },
);

// ---------------------------------------------------------------------------
// A3-04: Playwright replay viewer UI on /try/runs/:id?format=html, /try/player/, /try/player/replays/
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M2-A304-01",
    feature: "A3-04",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY", "ORA-A11Y-MOBILE"],
    title: "Playwright /try/runs/:id?format=html mounts Play/Pause, Next Tick, speed, scrubber, verify, exports, and cache panel",
  },
  async (ctx) => {
    const owner = await freshActor();
    const r = buildRallyRun({
      runId: makeRunId("pwview"),
      tickInputs: [{ direction: 1 }, null, { direction: -1 }, null],
      publicGraph: true,
    });
    ctx.assert.equal((await startRun(owner, r.header)).status, 200);
    ctx.assert.equal((await sendFrames(owner, r.header.runId, r.frames)).status, 200);

    const browser = await getBrowser();
    browser.pageErrors.length = 0;
    await browser.goto(`/try/runs/${r.header.runId}?format=html`, { waitUntil: "networkidle" });
    await browser.page.waitForSelector("#replay-play");
    await browser.page.waitForFunction(() => document.querySelectorAll("#replay-timeline .replay-event").length > 0);

    const controlsOk = await browser.page.evaluate(() => {
      const ids = [
        "replay-play",
        "replay-step",
        "replay-speed",
        "replay-scrubber",
        "replay-verify",
        "replay-export-json",
        "replay-export-pack",
        "replay-export-html",
        "cache-panel",
        "cache-clear",
      ];
      return {
        allPresent: ids.every((id) => Boolean(document.getElementById(id))),
        timelineCount: document.querySelectorAll("#replay-timeline .replay-event").length,
        scrollWidth: document.documentElement.scrollWidth,
        innerWidth: window.innerWidth,
      };
    });
    ctx.assert.equal(controlsOk.allPresent, true);
    ctx.assert.equal(controlsOk.timelineCount, r.frames.length);
    ctx.assert.deepEqual(browser.pageErrors, []);
    ctx.assertOracle(
      "ORA-A11Y-MOBILE",
      { scrollWidth: controlsOk.scrollWidth, innerWidth: controlsOk.innerWidth, controlsVisible: controlsOk.allPresent },
      "Replay viewer controls visible without overflow",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M2-A304-02",
    feature: "A3-04",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Playwright interacts with Next Tick, speed, scrubber, Play/Pause, and Verify in standalone replay viewer",
  },
  async (ctx) => {
    const owner = await freshActor();
    const r = buildRallyRun({
      runId: makeRunId("pwctrl"),
      tickInputs: [{ direction: 1 }, null, { direction: 0 }, { direction: -1 }, null],
      publicGraph: true,
    });
    ctx.assert.equal((await startRun(owner, r.header)).status, 200);
    ctx.assert.equal((await sendFrames(owner, r.header.runId, r.frames)).status, 200);

    const browser = await getBrowser();
    await browser.goto(`/try/runs/${r.header.runId}?format=html`, { waitUntil: "networkidle" });
    await browser.page.waitForFunction(() => document.querySelectorAll("#replay-timeline .replay-event").length >= 3);

    await browser.page.selectOption("#replay-speed", "2");
    ctx.assert.equal(await browser.page.locator("#replay-speed").inputValue(), "2");

    await browser.page.locator("#replay-step").click();
    const afterStep = JSON.parse(await browser.page.locator("#replay-frame-detail").innerText());
    ctx.assert.equal(afterStep.seq >= 2, true);

    await browser.page.locator("#replay-scrubber").fill(String(r.frames.length - 1));
    await browser.page.locator("#replay-scrubber").dispatchEvent("input");
    const afterScrub = JSON.parse(await browser.page.locator("#replay-frame-detail").innerText());
    ctx.assert.equal(afterScrub.kind, "end");

    await browser.page.locator("#replay-scrubber").fill("0");
    await browser.page.locator("#replay-scrubber").dispatchEvent("input");
    await browser.page.locator("#replay-play").click();
    const playingLabel = await browser.page.locator("#replay-play").innerText();
    if (playingLabel === "Pause") {
      await browser.page.locator("#replay-play").click();
    }
    await browser.page.locator("#replay-verify").click();
    const statusText = await browser.page.locator("#replay-verify-status").innerText();
    ctx.assert.equal(statusText.length > 0, true);
  },
);

defineSuperCase(
  {
    id: "T1-M2-A304-03",
    feature: "A3-04",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Playwright loads /try/player/ shell cleanly with controls landmark and zero horizontal overflow",
  },
  async (ctx) => {
    const browser = await getBrowser();
    browser.pageErrors.length = 0;
    await browser.goto("/try/player/", { waitUntil: "domcontentloaded" });
    await browser.page.waitForSelector("#surface", { state: "attached" });
    const info = await browser.page.evaluate(() => ({
      hasSurface: Boolean(document.getElementById("surface")),
      hasStatus: Boolean(document.getElementById("status")),
      hasTitle: Boolean(document.getElementById("title")),
      scrollWidth: document.documentElement.scrollWidth,
      innerWidth: window.innerWidth,
      landmarksCount: document.querySelectorAll("main, nav, header").length,
    }));
    ctx.assert.equal(info.hasSurface, true);
    ctx.assert.equal(info.hasStatus, true);
    ctx.assert.equal(info.hasTitle, true);
    ctx.assert.deepEqual(browser.pageErrors, []);
    ctx.assertOracle(
      "ORA-A11Y-MOBILE",
      {
        scrollWidth: info.scrollWidth,
        innerWidth: info.innerWidth,
        controlsVisible: info.hasSurface,
        landmarksCount: info.landmarksCount,
      },
      "/try/player/ shell check",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M2-A304-04",
    feature: "A3-04",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-A11Y-MOBILE"],
    title: "Playwright loads /try/player/replays/ public library & peer verification UI without overflow",
  },
  async (ctx) => {
    const browser = await getBrowser();
    browser.pageErrors.length = 0;
    await browser.goto("/try/player/replays/", { waitUntil: "domcontentloaded" });
    await browser.page.waitForSelector("#notice");
    const info = await browser.page.evaluate(() => ({
      hasPin: Boolean(document.getElementById("pin")),
      hasPeerFiles: Boolean(document.getElementById("peer-files")),
      hasOpenPeer: Boolean(document.getElementById("open-peer")),
      hasObjects: Boolean(document.getElementById("objects")),
      notice: document.getElementById("notice")?.textContent || "",
      scrollWidth: document.documentElement.scrollWidth,
      innerWidth: window.innerWidth,
      landmarksCount: document.querySelectorAll("main").length,
    }));
    ctx.assert.equal(info.hasPin && info.hasPeerFiles && info.hasOpenPeer && info.hasObjects, true);
    ctx.assert.equal(info.notice.trim().length > 0, true);
    ctx.assert.deepEqual(browser.pageErrors, []);
    ctx.assertOracle(
      "ORA-A11Y-MOBILE",
      {
        scrollWidth: info.scrollWidth,
        innerWidth: info.innerWidth,
        controlsVisible: info.hasOpenPeer,
        landmarksCount: info.landmarksCount,
      },
      "/try/player/replays/ layout",
    );
  },
);

// ---------------------------------------------------------------------------
// A3-05: League generalized & legacy boards, follows, withdraw, Pool exclusion
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M2-A305-01",
    feature: "A3-05",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST"],
    title: "Generalized /try/league/api?scope= supports profile, higher-score upsert, and id.leaderboard/v1 reads",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const scope = `sc-${randomBytes(4).toString("hex")}`;

    const noProfile = await postJson(`/try/league/api?scope=${scope}`, actor, { action: "score", score: 100 });
    ctx.assert.equal(noProfile.status, 409);

    ctx.assert.equal(
      (await postJson(`/try/league/api?scope=${scope}`, actor, { action: "profile", name: "Nova", avatar: "fox" })).status,
      200,
    );
    ctx.assert.equal(
      (await postJson(`/try/league/api?scope=${scope}`, actor, { action: "score", score: 250 })).status,
      200,
    );
    ctx.assert.equal(
      (await postJson(`/try/league/api?scope=${scope}`, actor, { action: "score", score: 120 })).status,
      200,
    );

    const res = await httpFetch(target, `/try/league/api?scope=${scope}&trust=self_reported`);
    ctx.assert.equal(res.status, 200);
    const data = await res.json();
    ctx.assert.equal(data.format, "id.leaderboard/v1");
    ctx.assert.equal(data.rows.length, 1);
    ctx.assert.equal(data.rows[0].score, 250);
    ctx.assert.equal(data.rows[0].displayName, "Nova");
    ctx.assert.equal(data.rows[0].trust, "self_reported");
    ctx.assertOracle("ORA-RANK-TRUST", { appId: scope, rows: data.rows, includeOffline: false }, "Generalized board");
  },
);

defineSuperCase(
  {
    id: "T1-M2-A305-02",
    feature: "A3-05",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST"],
    title: "Legacy ?game=pacifism and ?game=ribbon-rush boards record profile, score, and standings",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    for (const [game, diff, score] of [["pacifism", 21, 500], ["ribbon-rush", 2, 18]]) {
      const base = `/try/league/api?game=${game}&difficulty=${diff}`;
      ctx.assert.equal((await postJson(base, actor, { action: "profile", name: "ArcadeAce", avatar: "owl" })).status, 200);
      ctx.assert.equal((await postJson(base, actor, { action: "score", score })).status, 200);
      const board = await (await httpFetch(target, base)).json();
      ctx.assert.equal(board.selfReported, true);
      const row = board.rows.find((r) => r.id === actor.actorId);
      ctx.assert.ok(row, `Missing ${game} row`);
      ctx.assert.equal(row.name, "ArcadeAce");
      ctx.assert.equal(row.avatar, "owl");
      ctx.assert.equal(row.score, score);
      ctx.assert.equal(Number.isInteger(row.rank) && row.rank >= 1, true);
      for (let i = 1; i < board.rows.length; i++) {
        const prev = board.rows[i - 1];
        const curr = board.rows[i];
        ctx.assert.equal(curr.score <= prev.score, true, `Legacy ${game} rows unsorted`);
        ctx.assert.equal(
          curr.score === prev.score ? curr.rank === prev.rank : curr.rank > prev.rank,
          true,
          `Legacy ${game} rank inconsistency`,
        );
      }
    }
  },
);

defineSuperCase(
  {
    id: "T1-M2-A305-03",
    feature: "A3-05",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST"],
    title: "Legacy ?game=wake-rush board accepts valid result and rejects out-of-range parameters",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const base = "/try/league/api?game=wake-rush&difficulty=0&stage=0&lap=0&control=all&sort=best";
    ctx.assert.equal((await postJson(base, actor, { action: "profile", name: "Pilot", avatar: "cat" })).status, 200);
    const res = await postJson(base, actor, { action: "result", score: 1200, frames: 900, control: "keyboard" });
    ctx.assert.equal(res.status, 200);
    const board = await res.json();
    ctx.assert.equal(board.selfReported, true);
    const wakeRow = board.rows.find((r) => r.id === actor.actorId && r.score === 1200);
    ctx.assert.ok(wakeRow, "Missing wake-rush row");
    ctx.assert.equal(Number.isInteger(wakeRow.rank) && wakeRow.rank >= 1, true);
    for (let i = 1; i < board.rows.length; i++) {
      ctx.assert.equal(board.rows[i].score <= board.rows[i - 1].score, true, "wake-rush rows unsorted");
    }

    const bad = await httpFetch(target, "/try/league/api?game=wake-rush&difficulty=9&stage=0&lap=0&control=all&sort=best");
    ctx.assert.equal(bad.status, 400);
  },
);

defineSuperCase(
  {
    id: "T1-M2-A305-04",
    feature: "A3-05",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST", "ORA-PORT-CAP"],
    title: "League follow/unfollow scopes filter=friends and enforces auth/self/unknown checks",
  },
  async (ctx) => {
    const target = await getTarget();
    const a1 = await freshActor();
    const a2 = await freshActor();
    const a3 = await freshActor();
    const scope = `fr-${randomBytes(4).toString("hex")}`;

    for (const [a, name, score] of [[a1, "One", 100], [a2, "Two", 400], [a3, "Three", 900]]) {
      ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, a, { action: "profile", name, avatar: "frog" })).status, 200);
      ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, a, { action: "score", score })).status, 200);
    }

    const unauthFriends = await httpFetch(target, `/try/league/api?scope=${scope}&filter=friends`);
    ctx.assert.equal(unauthFriends.status, 401);
    ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, a1, { action: "follow", id: a1.actorId, follow: true })).status, 400);
    ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, a1, { action: "follow", id: `u-${"9".repeat(64)}`, follow: true })).status, 404);
    ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, a1, { action: "follow", id: a2.actorId, follow: true })).status, 200);

    const friendsRes = await httpFetch(target, `/try/league/api?scope=${scope}&filter=friends&trust=self_reported`, {
      headers: { cookie: a1.cookie },
    });
    ctx.assert.equal(friendsRes.status, 200);
    const fData = await friendsRes.json();
    const ids = fData.rows.map((r) => r.playerId);
    ctx.assert.deepEqual(ids, [a2.actorId, a1.actorId]);
    ctx.assert.equal(ids.includes(a3.actorId), false);

    ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, a1, { action: "follow", id: a2.actorId, follow: false })).status, 200);
    const mineRes = await httpFetch(target, `/try/league/api?scope=${scope}&filter=mine&trust=self_reported`, {
      headers: { cookie: a1.cookie },
    });
    ctx.assert.equal(mineRes.status, 200);
    ctx.assert.deepEqual((await mineRes.json()).rows.map((r) => r.playerId), [a1.actorId]);

    ctx.assertOracle("ORA-RANK-TRUST", { appId: scope, rows: fData.rows }, "Friends filter standings");
    ctx.assertOracle("ORA-PORT-CAP", { unauthorizedAllowed: unauthFriends.status < 400 }, "Friends auth required");
  },
);

defineSuperCase(
  {
    id: "T1-M2-A305-05",
    feature: "A3-05",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST"],
    title: "League withdraw deletes profile and scores and allows clean re-registration",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const scope = `wd-${randomBytes(4).toString("hex")}`;
    ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, actor, { action: "profile", name: "Temp", avatar: "fox" })).status, 200);
    ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, actor, { action: "score", score: 777 })).status, 200);
    ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, actor, { action: "withdraw" })).status, 200);

    const afterWd = await (await httpFetch(target, `/try/league/api?scope=${scope}&trust=self_reported`)).json();
    ctx.assert.equal(afterWd.rows.some((r) => r.playerId === actor.actorId), false);

    ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, actor, { action: "score", score: 50 })).status, 409);
    ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, actor, { action: "profile", name: "Rejoined", avatar: "owl" })).status, 200);
    ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, actor, { action: "score", score: 50 })).status, 200);
    const afterRejoin = await (await httpFetch(target, `/try/league/api?scope=${scope}&trust=self_reported`)).json();
    ctx.assert.equal(afterRejoin.rows[0].score, 50);
    ctx.assertOracle("ORA-RANK-TRUST", { appId: scope, rows: afterRejoin.rows }, "Withdraw and rejoin");
  },
);

defineSuperCase(
  {
    id: "T1-M2-A305-06",
    feature: "A3-05",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST"],
    title: "HARD VETO: super-backroom-pool and normalized variants have no score or leaderboard in league or runs",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    for (const variant of ["super-backroom-pool", "pool", "backroom-pool", "super-backroom-%70ool", "SUPER_BACKROOM_POOL"]) {
      const getRes = await httpFetch(target, `/try/league/api?scope=${variant}`);
      ctx.assert.equal(getRes.status, 200);
      const getJson = await getRes.json();
      ctx.assert.deepEqual(getJson.rows, []);
      ctx.assert.equal(getJson.disabled, true);
      ctx.assert.equal(getJson.reason, "pool_has_no_score");

      const postRes = await postJson(`/try/league/api?scope=${variant}`, actor, { action: "score", score: 999 });
      ctx.assert.equal(postRes.status, 403);
      const postJsonBody = await postRes.json();
      ctx.assertOracle(
        "ORA-RANK-TRUST",
        { appId: variant, writeResponse: postJsonBody, rows: getJson.rows },
        `Pool exclusion failed for ${variant}`,
      );
    }

    const t0 = Date.now() - 1000;
    const poolRun = makeStandardHeader({ runId: makeRunId("pool"), appId: "super-backroom-pool", startedAt: t0 });
    const startRes = await (await startRun(actor, poolRun)).json();
    ctx.assert.deepEqual(startRes.leaderboard, { disabled: true, reason: "pool_has_no_score" });
    const endRes = await (await sendFrames(actor, poolRun.runId, [
      { seq: 1, kind: "start", dtMs: 0, nowMs: t0, seat: 0, offline: false, payload: {} },
      { seq: 2, kind: "end", dtMs: 10, nowMs: t0 + 10, seat: 0, offline: false, payload: { app_result: { score: 999, metric: "balls" } }, stateHash: "4".repeat(64) },
    ])).json();
    ctx.assert.equal(endRes.run.score, null);
    ctx.assert.equal(endRes.run.metric, null);
  },
);

// ---------------------------------------------------------------------------
// A3-06: Trust provenance, spoofing rejection, mode/trust intersection, ties
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M2-A306-01",
    feature: "A3-06",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST"],
    title: "Leaderboard POST rejects all server-owned trust/rank/badge spoofing fields with 400",
  },
  async (ctx) => {
    const actor = await freshActor();
    const scope = `sp-${randomBytes(4).toString("hex")}`;
    ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, actor, { action: "profile", name: "Guard", avatar: "fox" })).status, 200);
    const forbidden = ["trust", "replayed", "verified", "audited", "rank", "eligible", "playerId", "id", "owner", "badge", "offlineMarker"];
    for (const key of forbidden) {
      const res = await postJson(`/try/league/api?scope=${scope}`, actor, { action: "score", score: 500, [key]: "verified" });
      ctx.assert.equal(res.status, 400, `Expected 400 for spoofed field '${key}'`);
      ctx.assertOracle("ORA-RANK-TRUST", { appId: scope, tampered: true, status: res.status }, `Spoofed ${key} rejected`);
    }
  },
);

defineSuperCase(
  {
    id: "T1-M2-A306-02",
    feature: "A3-06",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST"],
    title: "Strict mode & trustFilter intersection separates self_reported, step_assisted, and offline * rows",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const scope = `tr-${randomBytes(4).toString("hex")}`;
    ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, actor, { action: "profile", name: "Runner", avatar: "cat" })).status, 200);
    ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, actor, { action: "score", score: 100 })).status, 200);
    ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, actor, { action: "score", score: 200, nextTickAssisted: true })).status, 200);
    ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, actor, { action: "score", score: 300, offline: true })).status, 200);

    const noOff = await (await httpFetch(target, `/try/league/api?scope=${scope}&trust=all&includeOffline=false`)).json();
    ctx.assert.equal(noOff.rows.some((r) => r.trust === "offline"), false);

    const onlyOff = await (await httpFetch(target, `/try/league/api?scope=${scope}&trust=offline&includeOffline=true`)).json();
    ctx.assert.equal(onlyOff.rows.length, 1);
    ctx.assert.equal(onlyOff.rows[0].trust, "offline");
    ctx.assert.equal(onlyOff.rows[0].badge.includes("*"), true);

    const stepOnly = await (await httpFetch(target, `/try/league/api?scope=${scope}&mode=next_tick&trust=step_assisted`)).json();
    ctx.assert.equal(stepOnly.rows.length, 1);
    ctx.assert.equal(stepOnly.rows[0].nextTickAssisted, true);

    const emptyIntersect = await (await httpFetch(target, `/try/league/api?scope=${scope}&mode=continuous&trust=step_assisted`)).json();
    ctx.assert.deepEqual(emptyIntersect.rows, []);

    ctx.assert.equal(typeof onlyOff.rows[0].displayName === "string" && onlyOff.rows[0].displayName.trim().length > 0, true);
    ctx.assertOracle("ORA-RANK-TRUST", { appId: scope, rows: noOff.selfReportedRows, includeOffline: false }, "Self-reported bucket");
    ctx.assertOracle("ORA-RANK-TRUST", { appId: scope, rows: stepOnly.rows, includeOffline: false }, "Step-assisted bucket");
    // Server schema uses displayName (not title); alias only displayName -> title without altering trust/nextTickAssisted/score/badge.
    ctx.assertOracle(
      "ORA-RANK-TRUST",
      { appId: scope, rows: onlyOff.rows.map((r) => ({ ...r, title: r.displayName })), includeOffline: true },
      "Offline asterisk marker",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M2-A306-03",
    feature: "A3-06",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST"],
    title: "Submitting score with another player's runId returns 403 and hiding offline flag on offline run returns 400",
  },
  async (ctx) => {
    const owner = await freshActor();
    const thief = await freshActor();
    const scope = `rn-${randomBytes(4).toString("hex")}`;
    ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, owner, { action: "profile", name: "Owner", avatar: "fox" })).status, 200);
    ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, thief, { action: "profile", name: "Thief", avatar: "owl" })).status, 200);

    const t0 = Date.now() - 1000;
    const h = makeStandardHeader({ runId: makeRunId("offr"), appId: scope, startedAt: t0, offline: true, publicGraph: true });
    ctx.assert.equal((await startRun(owner, h)).status, 200);
    ctx.assert.equal((await sendFrames(owner, h.runId, [
      { seq: 1, kind: "start", dtMs: 0, nowMs: t0, seat: 0, offline: true, payload: {} },
      { seq: 2, kind: "end", dtMs: 10, nowMs: t0 + 10, seat: 0, offline: true, payload: { app_result: { score: 42 } }, stateHash: "5".repeat(64) },
    ])).status, 200);

    const stealRes = await postJson(`/try/league/api?scope=${scope}`, thief, { action: "score", score: 42, runId: h.runId, offline: true });
    ctx.assert.equal(stealRes.status, 403);

    const launderRes = await postJson(`/try/league/api?scope=${scope}`, owner, { action: "score", score: 42, runId: h.runId, offline: false });
    ctx.assert.equal(launderRes.status, 400);

    const honestRes = await postJson(`/try/league/api?scope=${scope}`, owner, { action: "score", score: 42, runId: h.runId, offline: true });
    ctx.assert.equal(honestRes.status, 200);
    ctx.assertOracle("ORA-RANK-TRUST", { appId: scope, tampered: true, status: stealRes.status }, "Foreign runId rejected");
  },
);

defineSuperCase(
  {
    id: "T1-M2-A306-04",
    feature: "A3-06",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST"],
    title: "Competition ranking preserves ties (1,1,3) and isolates settings cohorts",
  },
  async (ctx) => {
    const target = await getTarget();
    const a1 = await freshActor();
    const a2 = await freshActor();
    const a3 = await freshActor();
    const scope = `rk-${randomBytes(4).toString("hex")}`;
    for (const [a, name, score, cohort] of [
      [a1, "TieA", 500, "alpha"],
      [a2, "TieB", 500, "alpha"],
      [a3, "Third", 300, "alpha"],
      [a3, "BetaTop", 999, "beta"],
    ]) {
      ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, a, { action: "profile", name, avatar: "frog" })).status, 200);
      ctx.assert.equal((await postJson(`/try/league/api?scope=${scope}`, a, { action: "score", score, cohort })).status, 200);
    }

    const alpha = await (await httpFetch(target, `/try/league/api?scope=${scope}&cohort=alpha&trust=self_reported`)).json();
    ctx.assert.deepEqual(alpha.rows.map((r) => r.rank), [1, 1, 3]);
    const beta = await (await httpFetch(target, `/try/league/api?scope=${scope}&cohort=beta&trust=self_reported`)).json();
    ctx.assert.equal(beta.rows.length, 1);
    ctx.assert.equal(beta.rows[0].score, 999);
    ctx.assertOracle("ORA-RANK-TRUST", { appId: scope, rows: alpha.rows, queryCohort: "alpha" }, "Competition ties & cohort");
  },
);

// ---------------------------------------------------------------------------
// A3-07: POST /verify, /try/r2/public/run/:id?digest=, /.well-known/id-run-keys.json
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M2-A307-01",
    feature: "A3-07",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "POST /try/runs/:id/verify rejects active run (409) and verifies valid ended rally run",
  },
  async (ctx) => {
    const actor = await freshActor();
    const t0 = Date.now() - 1000;
    const active = makeStandardHeader({ runId: makeRunId("actv"), appId: "rally", buildSha256: "rally-1", startedAt: t0 });
    ctx.assert.equal((await startRun(actor, active)).status, 200);
    ctx.assert.equal((await verifyRun(actor, active.runId)).status, 409);

    const r = buildRallyRun({
      runId: makeRunId("rvfy"),
      seed: 11,
      tickInputs: [{ direction: 1 }, null, null, { direction: -1 }, { target: 220 }],
    });
    ctx.assert.equal((await startRun(actor, r.header)).status, 200);
    ctx.assert.equal((await sendFrames(actor, r.header.runId, r.frames)).status, 200);
    const vRes = await verifyRun(actor, r.header.runId);
    ctx.assert.equal(vRes.status, 200);
    const vJson = await vRes.json();
    ctx.assert.equal(vJson.ok, true);
    ctx.assert.equal(vJson.verified, true);
    ctx.assert.equal(vJson.replayed, true);
    ctx.assert.equal(vJson.trust, "verified");
    ctx.assert.equal(vJson.status, "verified");
    ctx.assert.equal(vJson.finalStateHash, r.finalHash);
    ctx.assertOracle("ORA-RUN-REPLAY", { liveStateHash: r.finalHash, replayStateHash: vJson.finalStateHash }, "Rally verify hash");
  },
);

defineSuperCase(
  {
    id: "T1-M2-A307-02",
    feature: "A3-07",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Verified replay downgrades next_tick-assisted rally runs to self_reported and offline runs to offline",
  },
  async (ctx) => {
    const actor = await freshActor();
    const stepRun = buildRallyRun({
      runId: makeRunId("rstp"),
      seed: 5,
      tickInputs: [{ direction: 1 }, null],
      includeNextTick: true,
    });
    ctx.assert.equal((await startRun(actor, stepRun.header)).status, 200);
    ctx.assert.equal((await sendFrames(actor, stepRun.header.runId, stepRun.frames)).status, 200);
    const vStep = await (await verifyRun(actor, stepRun.header.runId)).json();
    ctx.assert.equal(vStep.replayed, true);
    ctx.assert.equal(vStep.verified, false);
    ctx.assert.equal(vStep.trust, "self_reported");
    ctx.assert.equal(vStep.nextTickAssisted, true);

    const offRun = buildRallyRun({
      runId: makeRunId("roff"),
      seed: 9,
      tickInputs: [{ direction: -1 }, null],
      offline: true,
    });
    ctx.assert.equal((await startRun(actor, offRun.header)).status, 200);
    ctx.assert.equal((await sendFrames(actor, offRun.header.runId, offRun.frames)).status, 200);
    const vOff = await (await verifyRun(actor, offRun.header.runId)).json();
    ctx.assert.equal(vOff.replayed, true);
    ctx.assert.equal(vOff.verified, false);
    ctx.assert.equal(vOff.trust, "offline");
    ctx.assert.equal(vOff.status, "offline_replayed");
    ctx.assert.equal(vOff.finalStateHash, offRun.finalHash);

    ctx.assertOracle("ORA-RUN-REPLAY", { liveStateHash: stepRun.finalHash, replayStateHash: vStep.finalStateHash }, "Assisted hash");
    ctx.assertOracle("ORA-RUN-REPLAY", { liveStateHash: offRun.finalHash, replayStateHash: vOff.finalStateHash }, "Offline rally verify hash");
  },
);

defineSuperCase(
  {
    id: "T1-M2-A307-03",
    feature: "A3-07",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-BAO-STREAM", "ORA-RUN-REPLAY"],
    title: "GET /try/r2/public/run/:id?digest= verifies SHA-256, serves ETag/304, and rejects mismatch with 409",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await freshActor();
    const r = buildRallyRun({ runId: makeRunId("r2pub"), publicGraph: true });
    ctx.assert.equal((await startRun(owner, r.header)).status, 200);
    ctx.assert.equal((await sendFrames(owner, r.header.runId, r.frames)).status, 200);

    const rawRes = await httpFetch(target, `/try/runs/${r.header.runId}?format=json`);
    ctx.assert.equal(rawRes.status, 200);
    const rawBytes = new Uint8Array(await rawRes.arrayBuffer());
    const digest = sha256Hex(rawBytes);

    const pubRes = await httpFetch(target, `/try/r2/public/run/${r.header.runId}?digest=${digest}`);
    ctx.assert.equal(pubRes.status, 200);
    ctx.assert.equal(pubRes.headers.get("cache-control"), "public, max-age=300, must-revalidate");
    ctx.assert.equal(pubRes.headers.get("access-control-allow-origin"), "*");
    const etag = pubRes.headers.get("etag");
    ctx.assert.equal(etag, `"sha256-${digest}"`);
    const pubBytes = new Uint8Array(await pubRes.arrayBuffer());
    ctx.assert.equal(sha256Hex(pubBytes), digest);

    const hit304 = await httpFetch(target, `/try/r2/public/run/${r.header.runId}?digest=${digest}`, {
      headers: { "if-none-match": etag },
    });
    ctx.assert.equal(hit304.status, 304);

    const badDigest = (digest[0] === "0" ? "1" : "0") + digest.slice(1);
    const mismatch = await httpFetch(target, `/try/r2/public/run/${r.header.runId}?digest=${badDigest}`);
    ctx.assert.equal(mismatch.status, 409);

    const pubJson = JSON.parse(new TextDecoder().decode(pubBytes));
    ctx.assertOracle(
      "ORA-BAO-STREAM",
      {
        expectedDigest: digest,
        actualDigest: sha256Hex(pubBytes),
        tampered: true,
        accepted: mismatch.status < 400,
        rejected: mismatch.status === 409,
      },
      "Public run digest",
    );
    ctx.assertOracle(
      "ORA-RUN-REPLAY",
      { liveStateHash: r.finalHash, replayStateHash: pubJson.summary?.finalStateHash },
      "Public run verified",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M2-A307-04",
    feature: "A3-07",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-PORT-CAP", "ORA-ACCESS-ACL"],
    title: "/try/r2/public/run/ rejects invalid params (400), private runs (404), and POST (405)",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await freshActor();
    const priv = makeStandardHeader({ runId: makeRunId("r2priv"), publicGraph: false });
    ctx.assert.equal((await startRun(owner, priv)).status, 200);
    const zeroDigest = "0".repeat(64);

    ctx.assert.equal((await httpFetch(target, `/try/r2/public/run/bad?digest=${zeroDigest}`)).status, 400);
    ctx.assert.equal((await httpFetch(target, `/try/r2/public/run/${priv.runId}?digest=short`)).status, 400);
    ctx.assert.equal((await httpFetch(target, `/try/r2/public/run/${priv.runId}?digest=${zeroDigest}&x=1`)).status, 400);
    const privRes = await httpFetch(target, `/try/r2/public/run/${priv.runId}?digest=${zeroDigest}`);
    ctx.assert.equal(privRes.status, 404);
    ctx.assert.equal((await httpFetch(target, `/try/r2/public/run/${priv.runId}?digest=${zeroDigest}`, { method: "POST" })).status, 405);

    ctx.assertOracle(
      "ORA-ACCESS-ACL",
      { authorized: false, status: privRes.status, admitted: privRes.status === 200 },
      "Private run hidden from R2 public route",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M2-A307-05",
    feature: "A3-07",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-PORT-CAP"],
    title: "/.well-known/id-run-keys.json and /try/replay-objects/v1/ fail closed 503 when RUN_SERVICES is absent",
  },
  async (ctx) => {
    const target = await getTarget();
    const keysRes = await httpFetch(target, "/.well-known/id-run-keys.json");
    ctx.assert.equal(keysRes.status, 503);
    ctx.assert.equal(keysRes.headers.get("cache-control"), "private, no-store");
    ctx.assert.equal(keysRes.headers.get("x-content-type-options"), "nosniff");

    const objRes = await httpFetch(target, "/try/replay-objects/v1/");
    ctx.assert.equal(objRes.status, 503);
    ctx.assert.equal(objRes.headers.get("cache-control"), "private, no-store");
  },
);

// ---------------------------------------------------------------------------
// A3-08: Playwright real downloads (.idrun.json, .idpack, .bundle.html)
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M2-A308-01",
    feature: "A3-08",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY", "ORA-BAO-STREAM"],
    title: "Export .idrun.json download contains canonical envelope whose SHA-256 matches serialized core",
  },
  async (ctx) => {
    const owner = await freshActor();
    const r = buildRallyRun({ runId: makeRunId("expj"), tickInputs: [{ direction: 1 }, null], publicGraph: true });
    ctx.assert.equal((await startRun(owner, r.header)).status, 200);
    ctx.assert.equal((await sendFrames(owner, r.header.runId, r.frames)).status, 200);

    const browser = await getBrowser();
    await browser.goto(`/try/runs/${r.header.runId}?format=html`, { waitUntil: "networkidle" });
    await browser.page.waitForFunction(() => document.querySelectorAll("#replay-timeline .replay-event").length > 0);
    const [download] = await Promise.all([
      browser.page.waitForEvent("download"),
      browser.page.locator("#replay-export-json").click(),
    ]);
    ctx.assert.match(download.suggestedFilename(), /\.idrun\.json$/);
    const text = await readFile(await download.path(), "utf8");
    const parsed = JSON.parse(text);
    ctx.assert.equal(parsed.format, "id.run/v1");
    ctx.assert.match(parsed.sha256, HEX64_RE);
    const core = {
      header: parsed.header,
      frames: parsed.frames,
      ...(parsed.summary !== undefined ? { summary: parsed.summary } : {}),
    };
    const recomputed = sha256Hex(canonicalJson(core));
    ctx.assert.equal(parsed.sha256, recomputed);
    ctx.assertOracle("ORA-BAO-STREAM", { expectedDigest: parsed.sha256, actualDigest: recomputed }, ".idrun.json digest");
    ctx.assertOracle("ORA-RUN-REPLAY", { header: { runId: parsed.header.runId, appId: parsed.header.appId, seed: parsed.header.seed, settings: parsed.header.settings }, frames: parsed.frames }, ".idrun.json schema");
  },
);

defineSuperCase(
  {
    id: "T1-M2-A308-02",
    feature: "A3-08",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY", "ORA-BAO-STREAM"],
    title: "Export .idpack download uses IDRUNPK1 magic header with verified totalSha256 and chunk digests",
  },
  async (ctx) => {
    const owner = await freshActor();
    const r = buildRallyRun({ runId: makeRunId("expp"), tickInputs: [{ direction: -1 }, null], publicGraph: true });
    ctx.assert.equal((await startRun(owner, r.header)).status, 200);
    ctx.assert.equal((await sendFrames(owner, r.header.runId, r.frames)).status, 200);

    const browser = await getBrowser();
    await browser.goto(`/try/runs/${r.header.runId}?format=html`, { waitUntil: "networkidle" });
    await browser.page.waitForFunction(() => document.querySelectorAll("#replay-timeline .replay-event").length > 0);
    const [download] = await Promise.all([
      browser.page.waitForEvent("download"),
      browser.page.locator("#replay-export-pack").click(),
    ]);
    ctx.assert.match(download.suggestedFilename(), /\.idpack$/);
    const buf = new Uint8Array(await readFile(await download.path()));
    const nl1 = buf.indexOf(10);
    const nl2 = buf.indexOf(10, nl1 + 1);
    const magic = new TextDecoder().decode(buf.subarray(0, nl1));
    ctx.assert.equal(magic, "IDRUNPK1");
    const manifest = JSON.parse(new TextDecoder().decode(buf.subarray(nl1 + 1, nl2)));
    const payload = buf.subarray(nl2 + 1);
    ctx.assert.equal(payload.byteLength, manifest.totalBytes);
    const actualSha = sha256Hex(payload);
    ctx.assert.equal(actualSha, manifest.totalSha256);
    ctx.assert.equal(manifest.runId, r.header.runId);
    ctx.assert.equal(manifest.appId, r.header.appId);
    ctx.assertOracle("ORA-BAO-STREAM", { expectedDigest: manifest.totalSha256, actualDigest: actualSha }, ".idpack SHA-256");
  },
);

defineSuperCase(
  {
    id: "T1-M2-A308-03",
    feature: "A3-08",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY", "ORA-PORT-CAP"],
    title: "Export bundle.html produces self-contained HTML with CSP meta tag and embedded run payload",
  },
  async (ctx) => {
    const owner = await freshActor();
    const r = buildRallyRun({ runId: makeRunId("exph"), tickInputs: [{ direction: 0 }], publicGraph: true });
    ctx.assert.equal((await startRun(owner, r.header)).status, 200);
    ctx.assert.equal((await sendFrames(owner, r.header.runId, r.frames)).status, 200);

    const browser = await getBrowser();
    await browser.goto(`/try/runs/${r.header.runId}?format=html`, { waitUntil: "networkidle" });
    await browser.page.waitForFunction(() => document.querySelectorAll("#replay-timeline .replay-event").length > 0);
    const [download] = await Promise.all([
      browser.page.waitForEvent("download"),
      browser.page.locator("#replay-export-html").click(),
    ]);
    ctx.assert.match(download.suggestedFilename(), /\.bundle\.html$/);
    const html = await readFile(await download.path(), "utf8");
    ctx.assert.match(html, /^<!doctype html>/i);
    ctx.assert.match(html, /http-equiv="Content-Security-Policy"/i);
    ctx.assert.match(html, /default-src 'none'/);
    ctx.assert.equal(html.includes(r.header.runId), true);
  },
);

// ---------------------------------------------------------------------------
// A3-09: Multi-seat participants (1..16)
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M2-A309-01",
    feature: "A3-09",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Multi-seat run preserves all 16 participant descriptors and seat attribution on frames",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const t0 = Date.now() - 1000;
    const participants = Array.from({ length: 16 }, (_, idx) => ({
      seat: idx + 1,
      playerId: `p-${idx + 1}`,
      name: `Seat ${idx + 1}`,
      actorType: idx % 2 === 0 ? "human" : "ai",
      ...(idx % 2 === 1 ? { aiMode: "greedy" } : {}),
    }));
    const h = makeStandardHeader({ runId: makeRunId("seat16"), startedAt: t0, participants });
    ctx.assert.equal((await startRun(actor, h)).status, 200);
    const frames = [
      { seq: 1, kind: "start", dtMs: 0, nowMs: t0, seat: 0, offline: false, payload: {} },
      { seq: 2, kind: "input", dtMs: 5, nowMs: t0 + 5, seat: 1, playerId: "p-1", offline: false, payload: { text: "s1" } },
      { seq: 3, kind: "input", dtMs: 5, nowMs: t0 + 10, seat: 8, playerId: "p-8", offline: false, payload: { text: "s8" } },
      { seq: 4, kind: "input", dtMs: 5, nowMs: t0 + 15, seat: 16, playerId: "p-16", offline: false, payload: { text: "s16" } },
      { seq: 5, kind: "end", dtMs: 0, nowMs: t0 + 15, seat: 0, offline: false, payload: {}, stateHash: "6".repeat(64) },
    ];
    ctx.assert.equal((await sendFrames(actor, h.runId, frames)).status, 200);
    const bundle = await (await httpFetch(target, `/try/runs/${h.runId}?format=json`, { headers: { cookie: actor.cookie } })).json();
    ctx.assert.equal(bundle.header.participants.length, 16);
    ctx.assert.deepEqual(bundle.frames.slice(1, 4).map((f) => f.seat), [1, 8, 16]);
    ctx.assertOracle("ORA-RUN-REPLAY", { header: bundle.header, frames: bundle.frames }, "16-seat attribution");
  },
);

defineSuperCase(
  {
    id: "T1-M2-A309-02",
    feature: "A3-09",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Multi-seat validator rejects 0 or 17 participants, duplicate seats, and out-of-range frame seat",
  },
  async (ctx) => {
    const actor = await freshActor();
    ctx.assert.equal((await startRun(actor, makeStandardHeader({ runId: makeRunId("s0"), participants: [] }))).status, 400);
    const seventeen = Array.from({ length: 17 }, (_, i) => ({ seat: i + 1, playerId: `p-${i}` }));
    ctx.assert.equal((await startRun(actor, makeStandardHeader({ runId: makeRunId("s17"), participants: seventeen }))).status, 400);
    ctx.assert.equal((await startRun(actor, makeStandardHeader({ runId: makeRunId("sdup"), participants: [{ seat: 1 }, { seat: 1 }] }))).status, 400);

    const h = makeStandardHeader({ runId: makeRunId("sfbad") });
    ctx.assert.equal((await startRun(actor, h)).status, 200);
    const badSeatFrame = await sendFrames(actor, h.runId, [
      { seq: 1, kind: "start", dtMs: 0, seat: 17, offline: false, payload: {} },
    ]);
    ctx.assert.equal(badSeatFrame.status, 400);
  },
);

// ---------------------------------------------------------------------------
// A3-10: Cache retention UI & multi-page list pagination
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M2-A310-01",
    feature: "A3-10",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-OFFLINE-SYNC"],
    title: "Playwright cache panel measures and clears run cache with 0 B verified while preserving unrelated storage",
  },
  async (ctx) => {
    const owner = await freshActor();
    const r = buildRallyRun({ runId: makeRunId("cache"), publicGraph: true });
    ctx.assert.equal((await startRun(owner, r.header)).status, 200);
    ctx.assert.equal((await sendFrames(owner, r.header.runId, r.frames)).status, 200);

    const browser = await getBrowser();
    await browser.goto(`/try/runs/${r.header.runId}?format=html`, { waitUntil: "networkidle" });
    await browser.page.waitForSelector("#cache-panel");
    await browser.page.evaluate(() => {
      localStorage.setItem("id-launchpad-device", "keep-me-intact");
      localStorage.setItem("id-activity/v1/temp-test", "temporary-activity-entry");
      const panel = document.getElementById("cache-panel");
      if (panel) panel.open = true;
    });
    await browser.page.locator("#cache-refresh").click();
    await browser.page.waitForFunction(
      () => /^Measured /.test(document.getElementById("cache-status")?.textContent || ""),
      { timeout: 10000 },
    );
    const measured = await browser.page.locator("#cache-status").innerText();
    ctx.assert.match(measured, /^Measured /);

    let dialogMessage = "";
    browser.page.once("dialog", async (dialog) => {
      dialogMessage = dialog.message();
      await dialog.accept();
    });
    await browser.page.locator("#cache-clear").click();
    await browser.page.waitForFunction(() => (document.getElementById("cache-status")?.textContent || "").includes("0 B verified"));
    ctx.assert.match(dialogMessage, /Clear /i);
    ctx.assert.match(dialogMessage, /untouched/i);
    const preserved = await browser.page.evaluate(() => ({
      device: localStorage.getItem("id-launchpad-device"),
      activity: localStorage.getItem("id-activity/v1/temp-test"),
    }));
    ctx.assert.equal(preserved.device, "keep-me-intact");
    ctx.assert.equal(preserved.activity, null);
    ctx.assertOracle("ORA-OFFLINE-SYNC", { clearWithUnsynced: true, clearUnsyncedWarned: dialogMessage.length > 0 }, "Cache cleared safely");
  },
);

defineSuperCase(
  {
    id: "T1-M2-A310-02",
    feature: "A3-10",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Multi-page list_mine cursor pagination covers 55 runs across page cap (limit=50) including pinned flag",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const t0 = Date.now() - 60000;
    const expectedIds = [];
    for (let i = 0; i < 55; i++) {
      const h = makeStandardHeader({ runId: makeRunId(`pg${i}`), startedAt: t0 + i * 10 });
      const res = await startRun(actor, h, { pinned: i === 0 });
      ctx.assert.equal(res.status, 200);
      expectedIds.push(h.runId);
    }

    const p1Res = await httpFetch(target, "/try/runs?mine=1&limit=50", { headers: { cookie: actor.cookie } });
    ctx.assert.equal(p1Res.status, 200);
    const p1 = await p1Res.json();
    ctx.assert.equal(p1.items.length, 50);
    ctx.assert.equal(typeof p1.nextCursor, "string");

    const p2Res = await httpFetch(target, `/try/runs?mine=1&limit=50&before=${encodeURIComponent(p1.nextCursor)}`, {
      headers: { cookie: actor.cookie },
    });
    ctx.assert.equal(p2Res.status, 200);
    const p2 = await p2Res.json();
    ctx.assert.equal(p2.items.length, 5);
    ctx.assert.equal(p2.nextCursor, null);

    const allIds = [...p1.items, ...p2.items].map((x) => x.runId);
    ctx.assert.equal(new Set(allIds).size, 55);
    ctx.assert.deepEqual(new Set(allIds), new Set(expectedIds));
    ctx.assert.equal((await httpFetch(target, "/try/runs?mine=1&limit=51", { headers: { cookie: actor.cookie } })).status, 400);
  },
);

// ---------------------------------------------------------------------------
// QB-06: Replay tamper detection & determinism verification
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M2-QB06-01",
    feature: "QB-06",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "QB-06: Tampered rally stateHash is rejected 422 with State diverged at update N",
  },
  async (ctx) => {
    const actor = await freshActor();
    const r = buildRallyRun({
      runId: makeRunId("tamp"),
      seed: 13,
      tickInputs: [{ direction: 1 }, null, { direction: -1 }],
      corruptFinalHash: true,
    });
    ctx.assert.equal((await startRun(actor, r.header)).status, 200);
    ctx.assert.equal((await sendFrames(actor, r.header.runId, r.frames)).status, 200);

    const vRes = await verifyRun(actor, r.header.runId);
    ctx.assert.equal(vRes.status, 422);
    const vJson = await vRes.json();
    ctx.assert.equal(vJson.ok, false);
    ctx.assert.equal(vJson.verified, false);
    ctx.assert.equal(vJson.status, "diverged");
    ctx.assertOracle(
      "ORA-RUN-REPLAY",
      {
        corruptedStep: vJson.divergedAtUpdate,
        haltedAtStep: vJson.divergedAtUpdate,
        haltedMessage: vJson.error,
      },
      "Tampered stateHash divergence check",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M2-QB06-02",
    feature: "QB-06",
    tier: 1,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "QB-06: Identical 15-tick rally input sequence produces bit-exact finalStateHash across two runs",
  },
  async (ctx) => {
    const actor = await freshActor();
    const inputs = Array.from({ length: 15 }, (_, i) => (i % 3 === 0 ? { direction: (i % 2 === 0 ? 1 : -1) } : i === 7 ? { target: 300 } : null));
    const r1 = buildRallyRun({ runId: makeRunId("det1"), seed: 29, tickInputs: inputs });
    const r2 = buildRallyRun({ runId: makeRunId("det2"), seed: 29, tickInputs: inputs });

    ctx.assert.equal((await startRun(actor, r1.header)).status, 200);
    ctx.assert.equal((await sendFrames(actor, r1.header.runId, r1.frames)).status, 200);
    ctx.assert.equal((await startRun(actor, r2.header)).status, 200);
    ctx.assert.equal((await sendFrames(actor, r2.header.runId, r2.frames)).status, 200);

    const v1 = await (await verifyRun(actor, r1.header.runId)).json();
    const v2 = await (await verifyRun(actor, r2.header.runId)).json();
    ctx.assert.equal(v1.verified, true);
    ctx.assert.equal(v2.verified, true);
    ctx.assertOracle(
      "ORA-RUN-REPLAY",
      { liveStateHash: v1.finalStateHash, replayStateHash: v2.finalStateHash },
      "Deterministic replay hash across independent runs",
    );
  },
);
