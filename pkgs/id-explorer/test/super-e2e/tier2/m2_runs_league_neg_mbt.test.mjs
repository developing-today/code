import { acquireTarget, httpFetch, signInLaunchpad } from "../harness/clients.mjs";
import { createSeededRng } from "../harness/env.mjs";
import { defineSuperCase, onSuiteCleanup } from "../harness/oracles.mjs";

const encoder = new TextEncoder();
let sharedTarget = null;
const cachedActors = new Map();

async function getTarget() {
  if (!sharedTarget) {
    sharedTarget = await acquireTarget();
  }
  return sharedTarget;
}

onSuiteCleanup(async () => {
  if (sharedTarget) {
    await sharedTarget.dispose();
    sharedTarget = null;
  }
  cachedActors.clear();
});

async function getActor(target, label) {
  const key = `${target.origin}:${label}`;
  if (!cachedActors.has(key)) {
    cachedActors.set(key, await signInLaunchpad(target));
  }
  return cachedActors.get(key);
}

function canonicalJson(value) {
  if (value === null || typeof value !== "object") return JSON.stringify(value);
  if (Array.isArray(value)) return `[${value.map(canonicalJson).join(",")}]`;
  const keys = Object.keys(value).sort();
  return `{${keys.map((k) => `${JSON.stringify(k)}:${canonicalJson(value[k])}`).join(",")}}`;
}

async function sha256Hex(text) {
  const digest = await crypto.subtle.digest("SHA-256", encoder.encode(text));
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

function uniqueRunId(prefix) {
  return `${prefix}-${crypto.randomUUID().replaceAll("-", "").slice(0, 16)}`;
}

async function startRun(target, actor, overrides = {}) {
  const startedAt = overrides.startedAt ?? Date.now() - 2000;
  const body = {
    format: "id.run/v1",
    runId: overrides.runId ?? uniqueRunId("t2-run"),
    appId: overrides.appId ?? "rally",
    buildSha256: overrides.buildSha256 ?? "rally-1",
    seed: overrides.seed ?? "101",
    settings: overrides.settings ?? { level: 1 },
    startedAt,
    offline: Boolean(overrides.offline),
    consent: overrides.consent ?? { privateArchive: true, publicGraph: false },
  };
  const raw = JSON.stringify(body);
  const res = await httpFetch(target, "/try/runs/start", {
    method: "POST",
    headers: {
      ...actor.headers,
      "content-type": "application/json",
      "content-length": String(encoder.encode(raw).byteLength),
    },
    body: raw,
  });
  return { res, body, startedAt };
}

async function postFrames(target, actor, runId, frames, extraHeaders = {}) {
  const raw = JSON.stringify({ frames });
  return httpFetch(target, `/try/runs/${runId}/frames`, {
    method: "POST",
    headers: {
      ...actor.headers,
      "content-type": "application/json",
      "content-length": String(encoder.encode(raw).byteLength),
      ...extraHeaders,
    },
    body: raw,
  });
}

async function postLeague(target, actor, query, payload, extraHeaders = {}) {
  const raw = typeof payload === "string" ? payload : JSON.stringify(payload);
  return httpFetch(target, `/try/league/api${query}`, {
    method: "POST",
    headers: {
      ...(actor ? actor.headers : { origin: target.origin }),
      "content-type": "application/json",
      "content-length": String(encoder.encode(raw).byteLength),
      ...extraHeaders,
    },
    body: raw,
  });
}

async function ensureProfile(target, actor, name, avatar = "fox") {
  const res = await postLeague(target, actor, "?scope=midway", { action: "profile", name, avatar });
  if (res.status !== 200) {
    throw new Error(`league profile failed (${res.status}): ${await res.text()}`);
  }
}

async function assertPoolVetoed(ctx, target, actor, encodedScope) {
  const getRes = await httpFetch(target, `/try/league/api?scope=${encodedScope}`, { method: "GET" });
  const getBody = await getRes.json().catch(() => null);
  ctx.assert.equal(getRes.status, 200, `GET scope=${encodedScope} expected 200, got ${getRes.status} (${JSON.stringify(getBody)})`);
  ctx.assert.equal(getBody?.disabled, true, `GET scope=${encodedScope} must be disabled`);
  ctx.assert.equal(getBody?.reason, "pool_has_no_score", `GET scope=${encodedScope} wrong reason`);
  ctx.assert.deepEqual(getBody?.rows, [], `GET scope=${encodedScope} leaked rows`);

  const postRes = await postLeague(target, actor, `?scope=${encodedScope}`, { action: "score", score: 999 });
  const postBody = await postRes.json().catch(() => null);
  ctx.assert.equal(postRes.status, 403, `POST scope=${encodedScope} expected 403, got ${postRes.status} (${JSON.stringify(postBody)})`);
  ctx.assert.equal(postBody?.disabled, true, `POST scope=${encodedScope} must be disabled`);
  ctx.assert.equal(postBody?.reason, "pool_has_no_score", `POST scope=${encodedScope} wrong reason`);

  ctx.assertOracle("ORA-RANK-TRUST", {
    appId: encodedScope,
    writeResponse: postBody,
    rows: getBody.rows,
    status: postRes.status,
    rejected: postRes.status === 403 && postBody?.disabled === true && postBody?.reason === "pool_has_no_score",
  });
}

// ============================================================================
// 1. Run lifecycle state-machine MBT (MBT-06)
// ============================================================================

defineSuperCase(
  {
    id: "T2-M2-RUN-01",
    feature: "A1-10",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-PORT-CAP"],
    title: "POST /try/runs/start rejects unauth (401), bad Origin (403), wrong Content-Type (403), and X-ID-Viewer mismatch (409)",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "runs-auth");
    const other = await getActor(target, "runs-other");
    const body = JSON.stringify({ format: "id.run/v1", runId: uniqueRunId("auth"), appId: "rally", startedAt: Date.now() });
    const len = String(encoder.encode(body).byteLength);

    const unauth = await httpFetch(target, "/try/runs/start", {
      method: "POST",
      headers: { origin: target.origin, "content-type": "application/json", "content-length": len },
      body,
    });
    const badOrigin = await httpFetch(target, "/try/runs/start", {
      method: "POST",
      headers: { cookie: actor.cookie, origin: "https://evil.example", "content-type": "application/json", "content-length": len },
      body,
    });
    const badCt = await httpFetch(target, "/try/runs/start", {
      method: "POST",
      headers: { ...actor.headers, "content-type": "text/plain", "content-length": len },
      body,
    });
    const mismatch = await httpFetch(target, "/try/runs/start", {
      method: "POST",
      headers: { ...actor.headers, "x-id-viewer": other.actorId, "content-type": "application/json", "content-length": len },
      body,
    });
    ctx.assert.equal(unauth.status, 401);
    ctx.assert.equal(badOrigin.status, 403);
    ctx.assert.equal(badCt.status, 403);
    ctx.assert.equal(mismatch.status, 409);
    ctx.assertOracle("ORA-PORT-CAP", {
      unauthorizedAllowed: unauth.status >= 200 && unauth.status < 300,
      tokenAuthStatus: unauth.status,
      tokenValid: false,
    });
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-02",
    feature: "A3-01",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Start frame with dtMs !== 0 is rejected with 409",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "runs-mbt");
    const { res, body, startedAt } = await startRun(target, actor);
    ctx.assert.equal(res.status, 200);
    const bad = await postFrames(target, actor, body.runId, [
      { seq: 1, kind: "start", dtMs: 16, nowMs: startedAt, payload: {} },
    ]);
    ctx.assert.equal(bad.status, 409);
    ctx.assert.match((await bad.json()).error, /dtMs === 0/i);
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-03",
    feature: "A3-01",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Non-start first frame returns 400 and duplicate start frame returns 409",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "runs-mbt");
    const { body, startedAt } = await startRun(target, actor);
    const nonStart = await postFrames(target, actor, body.runId, [
      { seq: 1, kind: "tick", mode: "play", dtMs: 0, nowMs: startedAt, payload: {} },
    ]);
    ctx.assert.equal(nonStart.status, 400);

    const okStart = await postFrames(target, actor, body.runId, [
      { seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, payload: {} },
    ]);
    ctx.assert.equal(okStart.status, 200);

    const dupStart = await postFrames(target, actor, body.runId, [
      { seq: 2, kind: "start", dtMs: 16, nowMs: startedAt + 16, payload: {} },
    ]);
    ctx.assert.equal(dupStart.status, 409);
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-04",
    feature: "A3-01",
    tier: 2,
    milestone: "m2",
    mbtId: "MBT-06",
    oracle: ["ORA-RUN-REPLAY"],
    title: "MBT-06: pause while already paused is rejected with 409",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "runs-mbt");
    const { body, startedAt } = await startRun(target, actor);
    const r1 = await postFrames(target, actor, body.runId, [
      { seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, payload: {} },
      { seq: 2, kind: "pause", dtMs: 10, nowMs: startedAt + 10, payload: {} },
    ]);
    ctx.assert.equal(r1.status, 200);
    const badPause = await postFrames(target, actor, body.runId, [
      { seq: 3, kind: "pause", dtMs: 10, nowMs: startedAt + 20, payload: {} },
    ]);
    ctx.assert.equal(badPause.status, 409);
    ctx.assert.match((await badPause.json()).error, /playing state/i);
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-05",
    feature: "A3-01",
    tier: 2,
    milestone: "m2",
    mbtId: "MBT-06",
    oracle: ["ORA-RUN-REPLAY"],
    title: "MBT-06: resume while already playing is rejected with 409",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "runs-mbt");
    const { body, startedAt } = await startRun(target, actor);
    ctx.assert.equal(
      (await postFrames(target, actor, body.runId, [{ seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, payload: {} }])).status,
      200,
    );
    const badResume = await postFrames(target, actor, body.runId, [
      { seq: 2, kind: "resume", dtMs: 10, nowMs: startedAt + 10, payload: {} },
    ]);
    ctx.assert.equal(badResume.status, 409);
    ctx.assert.match((await badResume.json()).error, /paused state/i);
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-06",
    feature: "A3-02",
    tier: 2,
    milestone: "m2",
    mbtId: "MBT-06",
    oracle: ["ORA-RUN-REPLAY"],
    title: "MBT-06: play tick while paused is rejected with 409",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "runs-mbt");
    const { body, startedAt } = await startRun(target, actor);
    ctx.assert.equal(
      (await postFrames(target, actor, body.runId, [
        { seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, payload: {} },
        { seq: 2, kind: "pause", dtMs: 10, nowMs: startedAt + 10, payload: {} },
      ])).status,
      200,
    );
    const badTick = await postFrames(target, actor, body.runId, [
      { seq: 3, kind: "tick", mode: "play", dtMs: 16, nowMs: startedAt + 26, payload: {} },
    ]);
    ctx.assert.equal(badTick.status, 409);
    ctx.assert.match((await badTick.json()).error, /next_tick/i);
    ctx.assertOracle("ORA-RUN-REPLAY", { pausedPlayTickRejected: badTick.status === 409 });
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-07",
    feature: "A3-02",
    tier: 2,
    milestone: "m2",
    mbtId: "MBT-06",
    oracle: ["ORA-RUN-REPLAY"],
    title: "MBT-06: next_tick while playing returns 409; missing/unexpected mode returns 400",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "runs-mbt");
    const { body, startedAt } = await startRun(target, actor);
    ctx.assert.equal(
      (await postFrames(target, actor, body.runId, [{ seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, payload: {} }])).status,
      200,
    );
    const ntPlaying = await postFrames(target, actor, body.runId, [
      { seq: 2, kind: "tick", mode: "next_tick", dtMs: 16, nowMs: startedAt + 16, payload: {} },
    ]);
    const missingMode = await postFrames(target, actor, body.runId, [
      { seq: 2, kind: "tick", dtMs: 16, nowMs: startedAt + 16, payload: {} },
    ]);
    const extraMode = await postFrames(target, actor, body.runId, [
      { seq: 2, kind: "pause", mode: "play", dtMs: 16, nowMs: startedAt + 16, payload: {} },
    ]);
    ctx.assert.equal(ntPlaying.status, 409);
    ctx.assert.equal(missingMode.status, 400);
    ctx.assert.equal(extraMode.status, 400);
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-08",
    feature: "A3-01",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "MBT-06: sequence gap rejects with 409 and returns expectedSeq",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "runs-mbt");
    const { body, startedAt } = await startRun(target, actor);
    ctx.assert.equal(
      (await postFrames(target, actor, body.runId, [{ seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, payload: {} }])).status,
      200,
    );
    const gap = await postFrames(target, actor, body.runId, [
      { seq: 3, kind: "tick", mode: "play", dtMs: 16, nowMs: startedAt + 16, payload: {} },
    ]);
    ctx.assert.equal(gap.status, 409);
    const err = await gap.json();
    ctx.assert.equal(err.expectedSeq, 2);
    ctx.assert.equal(err.receivedSeq, 3);
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-09",
    feature: "A3-01",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "MBT-06: identical duplicate batch is idempotent (200 duplicate:true), conflicting payload returns 409",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "runs-mbt");
    const { body, startedAt } = await startRun(target, actor);
    const f1 = [{ seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, payload: {} }];
    const ok = await postFrames(target, actor, body.runId, f1);
    const dup = await postFrames(target, actor, body.runId, f1);
    const conflict = await postFrames(target, actor, body.runId, [
      { seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, payload: { paused: true } },
    ]);
    ctx.assert.equal(ok.status, 200);
    ctx.assert.equal(dup.status, 200);
    ctx.assert.equal((await dup.json()).duplicate, true);
    ctx.assert.equal(conflict.status, 409);
    ctx.assertOracle("ORA-RUN-REPLAY", { frames: f1 });
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-10",
    feature: "A3-01",
    tier: 2,
    milestone: "m2",
    mbtId: "MBT-06",
    oracle: ["ORA-RUN-REPLAY"],
    title: "MBT-06: frame appended after end is rejected with 409",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "runs-mbt");
    const { body, startedAt } = await startRun(target, actor);
    const frames = [
      { seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, payload: {} },
      { seq: 2, kind: "end", dtMs: 16, nowMs: startedAt + 16, payload: {} },
    ];
    ctx.assert.equal((await postFrames(target, actor, body.runId, frames)).status, 200);
    const afterEnd = await postFrames(target, actor, body.runId, [
      { seq: 3, kind: "tick", mode: "play", dtMs: 16, nowMs: startedAt + 32, payload: {} },
    ]);
    ctx.assert.equal(afterEnd.status, 409);
    ctx.assert.match((await afterEnd.json()).error, /already ended/i);
    ctx.assertOracle("ORA-RUN-REPLAY", { frames });
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-11",
    feature: "A3-01",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Clock invariants reject non-monotonic nowMs, dtMs delta mismatch, and mixed nowMs presence with 409",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "runs-mbt");
    const { body, startedAt } = await startRun(target, actor);
    ctx.assert.equal(
      (await postFrames(target, actor, body.runId, [{ seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, payload: {} }])).status,
      200,
    );
    const backward = await postFrames(target, actor, body.runId, [
      { seq: 2, kind: "tick", mode: "play", dtMs: 0, nowMs: startedAt - 1, payload: {} },
    ]);
    const badDelta = await postFrames(target, actor, body.runId, [
      { seq: 2, kind: "tick", mode: "play", dtMs: 5, nowMs: startedAt + 16, payload: {} },
    ]);
    const missingNow = await postFrames(target, actor, body.runId, [
      { seq: 2, kind: "tick", mode: "play", dtMs: 16, payload: {} },
    ]);
    ctx.assert.equal(backward.status, 409);
    ctx.assert.equal(badDelta.status, 409);
    ctx.assert.equal(missingNow.status, 409);
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-12",
    feature: "A3-10",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-PORT-CAP"],
    title: "Oversized /try/runs/start header (> 64 KiB) is rejected with 413",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "runs-size");
    const raw = JSON.stringify({
      format: "id.run/v1",
      runId: uniqueRunId("big-hdr"),
      appId: "rally",
      startedAt: Date.now(),
      settings: { pad: "x".repeat(70 * 1024) },
    });
    const res = await httpFetch(target, "/try/runs/start", {
      method: "POST",
      headers: {
        ...actor.headers,
        "content-type": "application/json",
        "content-length": String(encoder.encode(raw).byteLength),
      },
      body: raw,
    });
    ctx.assert.equal(res.status, 413);
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-13",
    feature: "A3-10",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-PORT-CAP"],
    title: "Oversized /try/runs/:id/frames batch (> 1 MiB) is rejected with 413",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "runs-size");
    const { body, startedAt } = await startRun(target, actor);
    const huge = JSON.stringify({
      frames: [{ seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, payload: { pad: "a".repeat(1024 * 1024 + 256) } }],
    });
    const res = await httpFetch(target, `/try/runs/${body.runId}/frames`, {
      method: "POST",
      headers: {
        ...actor.headers,
        "content-type": "application/json",
        "content-length": String(encoder.encode(huge).byteLength),
      },
      body: huge,
    });
    ctx.assert.equal(res.status, 413);
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-14",
    feature: "A3-10",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Batch containing > 1024 frames (1025) is rejected with 400",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "runs-size");
    const { body, startedAt } = await startRun(target, actor);
    const frames = [{ seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, payload: {} }];
    for (let i = 2; i <= 1025; i++) {
      frames.push({ seq: i, kind: "tick", mode: "play", dtMs: 1, nowMs: startedAt + i - 1, payload: {} });
    }
    const res = await postFrames(target, actor, body.runId, frames);
    ctx.assert.equal(res.status, 400);
    ctx.assert.match((await res.json()).error, /1\.\.1024/);
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-15",
    feature: "A3-07",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "POST /try/runs/:id/verify on a non-ended run is rejected with 409",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "runs-verify");
    const { body, startedAt } = await startRun(target, actor);
    ctx.assert.equal(
      (await postFrames(target, actor, body.runId, [{ seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, payload: {} }])).status,
      200,
    );
    const res = await httpFetch(target, `/try/runs/${body.runId}/verify`, {
      method: "POST",
      headers: { ...actor.headers, "content-type": "application/json", "content-length": "2" },
      body: "{}",
    });
    ctx.assert.equal(res.status, 409);
    ctx.assert.match((await res.json()).error, /ended runs/i);
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-16",
    feature: "A3-10",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-PORT-CAP"],
    title: "DELETE /try/runs/:id rejects unauth (401), non-owner (404), and X-ID-Viewer mismatch (409)",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await getActor(target, "runs-del-owner");
    const other = await getActor(target, "runs-del-other");
    const { body } = await startRun(target, owner);

    const unauth = await httpFetch(target, `/try/runs/${body.runId}`, {
      method: "DELETE",
      headers: { origin: target.origin },
    });
    const wrongOwner = await httpFetch(target, `/try/runs/${body.runId}`, {
      method: "DELETE",
      headers: other.headers,
    });
    const viewerMismatch = await httpFetch(target, `/try/runs/${body.runId}`, {
      method: "DELETE",
      headers: { ...owner.headers, "x-id-viewer": other.actorId },
    });
    ctx.assert.equal(unauth.status, 401);
    ctx.assert.equal(wrongOwner.status, 404);
    ctx.assert.equal(viewerMismatch.status, 409);
    ctx.assertOracle("ORA-PORT-CAP", {
      unauthorizedAllowed: unauth.status >= 200 && unauth.status < 300,
      tokenAuthStatus: unauth.status,
      tokenValid: false,
    });
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-17",
    feature: "A3-10",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-PORT-CAP"],
    title: "GET /try/runs enforces mine=1 auth (401), limit bounds (400), cursor validation (400), and method 405",
  },
  async (ctx) => {
    const target = await getTarget();
    const mineUnauth = await httpFetch(target, "/try/runs?mine=1", { method: "GET" });
    ctx.assert.equal(mineUnauth.status, 401);
    ctx.assert.equal((await httpFetch(target, "/try/runs?limit=51", { method: "GET" })).status, 400);
    ctx.assert.equal((await httpFetch(target, "/try/runs?limit=0", { method: "GET" })).status, 400);
    ctx.assert.equal((await httpFetch(target, "/try/runs?before=badcursor", { method: "GET" })).status, 400);
    ctx.assert.equal((await httpFetch(target, "/try/runs", { method: "PUT" })).status, 405);
    ctx.assertOracle("ORA-PORT-CAP", {
      unauthorizedAllowed: mineUnauth.status >= 200 && mineUnauth.status < 300,
      tokenAuthStatus: mineUnauth.status,
      tokenValid: false,
    });
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-18",
    feature: "A3-02",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "Full lifecycle walk (start/pause/next_tick/resume/play/restart/setting/end) records exact flags",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "runs-full-walk");
    const { body, startedAt } = await startRun(target, actor);
    const nextSettings = { level: 2 };
    const nextSettingsHash = await sha256Hex(canonicalJson(nextSettings));
    const frames = [
      { seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, payload: {} },
      { seq: 2, kind: "pause", dtMs: 10, nowMs: startedAt + 10, payload: {} },
      { seq: 3, kind: "tick", mode: "next_tick", dtMs: 16, nowMs: startedAt + 26, payload: {} },
      { seq: 4, kind: "resume", dtMs: 10, nowMs: startedAt + 36, payload: {} },
      { seq: 5, kind: "tick", mode: "play", dtMs: 16, nowMs: startedAt + 52, payload: {} },
      { seq: 6, kind: "setting", dtMs: 5, nowMs: startedAt + 57, payload: { settings: nextSettings, settingsHash: nextSettingsHash } },
      { seq: 7, kind: "restart", dtMs: 5, nowMs: startedAt + 62, payload: {} },
      { seq: 8, kind: "end", dtMs: 10, nowMs: startedAt + 72, payload: {} },
    ];
    const res = await postFrames(target, actor, body.runId, frames);
    ctx.assert.equal(res.status, 200);
    const data = await res.json();
    ctx.assert.equal(data.run.status, "ended");
    ctx.assert.equal(data.run.nextTickAssisted, true);
    ctx.assert.equal(data.run.settingsChanged, true);
    ctx.assert.equal(data.run.restarted, true);
    ctx.assert.equal(data.run.ticks, 2);
    ctx.assert.equal(data.run.rounds, 2);
    ctx.assertOracle("ORA-RUN-REPLAY", { frames });
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-19",
    feature: "A3-03",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-RUN-REPLAY"],
    title: "setting frame with mismatched settingsHash is rejected with 400",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "runs-mbt");
    const { body, startedAt } = await startRun(target, actor);
    ctx.assert.equal(
      (await postFrames(target, actor, body.runId, [{ seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, payload: {} }])).status,
      200,
    );
    const bad = await postFrames(target, actor, body.runId, [
      { seq: 2, kind: "setting", dtMs: 10, nowMs: startedAt + 10, payload: { settings: { level: 9 }, settingsHash: "0".repeat(64) } },
    ]);
    ctx.assert.equal(bad.status, 400);
    ctx.assert.match((await bad.json()).error, /settings hash mismatch/i);
  },
);

defineSuperCase(
  {
    id: "T2-M2-RUN-20",
    feature: "A3-07",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-PORT-CAP"],
    title: "Prototype-pollution key (__proto__) in run header is rejected with 400",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "runs-mbt");
    const raw = `{"format":"id.run/v1","runId":"${uniqueRunId("proto")}","appId":"rally","__proto__":{"admin":true}}`;
    const res = await httpFetch(target, "/try/runs/start", {
      method: "POST",
      headers: {
        ...actor.headers,
        "content-type": "application/json",
        "content-length": String(encoder.encode(raw).byteLength),
      },
      body: raw,
    });
    ctx.assert.equal(res.status, 400);
  },
);

// ============================================================================
// 2. League Pool veto fuzzing across ALL encodings
// ============================================================================

const POOL_CASES = [
  ["T2-M2-POOL-01", "super-backroom-pool", "canonical super-backroom-pool"],
  ["T2-M2-POOL-02", "pool", "short alias pool"],
  ["T2-M2-POOL-03", "backroom-pool", "alias backroom-pool"],
  ["T2-M2-POOL-04", "super-pool", "alias super-pool"],
  ["T2-M2-POOL-05", "pool-table", "alias pool-table"],
  ["T2-M2-POOL-06", "SUPER-BACKROOM-POOL", "uppercase SUPER-BACKROOM-POOL"],
  ["T2-M2-POOL-07", "%70ool", "percent-encoded %70ool"],
  ["T2-M2-POOL-08", encodeURIComponent("\uff50\uff4f\uff4f\uff4c"), "NFKC fullwidth pool"],
  ["T2-M2-POOL-09", encodeURIComponent("po\u00adol"), "soft hyphen po\\u00adol"],
  ["T2-M2-POOL-10", encodeURIComponent("super\u2013backroom\u2014pool"), "Unicode en-dash/em-dash super-backroom-pool"],
  ["T2-M2-POOL-11", encodeURIComponent("pool\u2212table"), "Unicode minus sign pool-table"],
  ["T2-M2-POOL-12", encodeURIComponent(" super-backroom-pool/ "), "leading/trailing whitespace and slash"],
];

for (const [id, encodedScope, desc] of POOL_CASES) {
  defineSuperCase(
    {
      id,
      feature: "A4-B02",
      tier: 2,
      milestone: "m2",
      edgeCases: ["EC-09"],
      oracle: ["ORA-RANK-TRUST"],
      title: `Pool veto rejects leaderboard GET (200 disabled) and POST (403) for ${desc}`,
    },
    async (ctx) => {
      const target = await getTarget();
      const actor = await getActor(target, "pool-fuzz");
      await assertPoolVetoed(ctx, target, actor, encodedScope);
    },
  );
}

// ============================================================================
// 3. League query / POST negatives
// ============================================================================

defineSuperCase(
  {
    id: "T2-M2-LG-01",
    feature: "A3-05",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST"],
    title: "League rejects both scope and game (400) and PUT method (405)",
  },
  async (ctx) => {
    const target = await getTarget();
    const both = await httpFetch(target, "/try/league/api?scope=midway&game=pacifism&difficulty=21", { method: "GET" });
    const put = await httpFetch(target, "/try/league/api?scope=midway", { method: "PUT" });
    ctx.assert.equal(both.status, 400);
    ctx.assert.equal(put.status, 405);
  },
);

defineSuperCase(
  {
    id: "T2-M2-LG-02",
    feature: "A3-05",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-PORT-CAP"],
    title: "League filter=friends and filter=mine require authentication (401)",
  },
  async (ctx) => {
    const target = await getTarget();
    const friends = await httpFetch(target, "/try/league/api?scope=midway&filter=friends", { method: "GET" });
    const mine = await httpFetch(target, "/try/league/api?scope=midway&filter=mine", { method: "GET" });
    ctx.assert.equal(friends.status, 401);
    ctx.assert.equal(mine.status, 401);
    ctx.assertOracle("ORA-PORT-CAP", {
      unauthorizedAllowed: friends.status >= 200 && friends.status < 300,
      tokenAuthStatus: friends.status,
      tokenValid: false,
    });
  },
);

defineSuperCase(
  {
    id: "T2-M2-LG-03",
    feature: "A3-06",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST"],
    title: "League rejects invalid build, revision, since, until, reversed range, and unverified release window (400)",
  },
  async (ctx) => {
    const target = await getTarget();
    for (const qs of [
      "?scope=midway&build=xyz",
      "?scope=midway&revision=1234",
      "?scope=midway&since=-1",
      "?scope=midway&until=abc",
      "?scope=midway&since=2000&until=1000",
      "?scope=midway&since=1000&trust=self_reported",
    ]) {
      const res = await httpFetch(target, `/try/league/api${qs}`, { method: "GET" });
      ctx.assert.equal(res.status, 400, `expected 400 for ${qs}, got ${res.status}`);
    }
  },
);

defineSuperCase(
  {
    id: "T2-M2-LG-04",
    feature: "A3-07",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST"],
    title: "League POST rejects forged server-owned ranking fields (trust, replayed, verified, rank) with 400",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "lg-neg");
    await ensureProfile(target, actor, "TamperProbe");
    for (const extra of [
      { trust: "verified" },
      { replayed: true },
      { verified: true },
      { rank: 1 },
      { audited: true },
    ]) {
      const res = await postLeague(target, actor, "?scope=midway", { action: "score", score: 500, ...extra });
      ctx.assert.equal(res.status, 400, `expected 400 for forged field ${JSON.stringify(extra)}`);
      ctx.assertOracle("ORA-RANK-TRUST", { tampered: true, status: res.status });
    }
  },
);

defineSuperCase(
  {
    id: "T2-M2-LG-05",
    feature: "A3-07",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST"],
    title: "League POST rejects >2048 B body (413), wrong Content-Type (415), cross-origin (403), and unauth (401)",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "lg-neg-2");
    const big = JSON.stringify({ action: "profile", name: "x".repeat(2100), avatar: "fox" });
    const tooBig = await postLeague(target, actor, "?scope=midway", big);
    const badCt = await postLeague(target, actor, "?scope=midway", { action: "score", score: 10 }, { "content-type": "text/plain" });
    const csrf = await postLeague(target, actor, "?scope=midway", { action: "score", score: 10 }, { origin: "https://evil.example" });
    const unauth = await postLeague(target, null, "?scope=midway", { action: "score", score: 10 });
    ctx.assert.equal(tooBig.status, 413);
    ctx.assert.equal(badCt.status, 415);
    ctx.assert.equal(csrf.status, 403);
    ctx.assert.equal(unauth.status, 401);
  },
);

defineSuperCase(
  {
    id: "T2-M2-LG-06",
    feature: "A3-07",
    tier: 2,
    milestone: "m2",
    oracle: ["ORA-RANK-TRUST"],
    title: "League POST rate-limit enforces 30 updates/minute per isolated actor (429 on #31)",
  },
  async (ctx) => {
    const target = await getTarget();
    const isolated = await signInLaunchpad(target);
    for (let i = 1; i <= 30; i++) {
      const res = await postLeague(target, isolated, "?scope=midway", { action: "bogus" });
      ctx.assert.equal(res.status, 400, `attempt ${i} expected 400 after admission, got ${res.status}`);
    }
    const limited = await postLeague(target, isolated, "?scope=midway", { action: "bogus" });
    ctx.assert.equal(limited.status, 429);
    ctx.assertOracle("ORA-RANK-TRUST", { overRateLimit: true, status: limited.status });
  },
);

// ============================================================================
// 4. Deterministic seeded PBT (PBT-05, PBT-06)
// ============================================================================

defineSuperCase(
  {
    id: "T2-M2-PBT-01",
    feature: "A3-07",
    tier: 2,
    milestone: "m2",
    pbtId: "PBT-05",
    oracle: ["ORA-RUN-REPLAY"],
    title: "PBT-05: Seeded valid rally run sequences verify cleanly, while build mismatch and bogus stateHash fail with 422",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "pbt-runs");
    const rng = createSeededRng(20261221);

    for (let trial = 0; trial < 8; trial++) {
      const { body, startedAt } = await startRun(target, actor, {
        appId: "demo-pbt-app",
        buildSha256: "a".repeat(64),
        seed: String(1 + Math.floor(rng() * 10000)),
      });
      const frames = [{ seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, payload: {} }];
      let seq = 2;
      let t = startedAt;
      let paused = false;
      const steps = 4 + Math.floor(rng() * 8);
      for (let s = 0; s < steps; s++) {
        const roll = rng();
        if (!paused && roll < 0.2) {
          t += 10;
          frames.push({ seq: seq++, kind: "pause", dtMs: 10, nowMs: t, payload: {} });
          paused = true;
        } else if (paused && roll < 0.5) {
          t += 16;
          frames.push({ seq: seq++, kind: "tick", mode: "next_tick", dtMs: 16, nowMs: t, payload: { now: t } });
        } else if (paused) {
          t += 10;
          frames.push({ seq: seq++, kind: "resume", dtMs: 10, nowMs: t, payload: {} });
          paused = false;
        } else if (roll < 0.65) {
          const dir = [-1, 0, 1][Math.floor(rng() * 3)];
          t += 8;
          frames.push({ seq: seq++, kind: "input", dtMs: 8, nowMs: t, payload: { input: { direction: dir } } });
        } else {
          t += 16;
          frames.push({ seq: seq++, kind: "tick", mode: "play", dtMs: 16, nowMs: t, payload: { now: t } });
        }
      }
      t += 10;
      frames.push({ seq: seq++, kind: "end", dtMs: 10, nowMs: t, payload: {} });

      const appendRes = await postFrames(target, actor, body.runId, frames);
      ctx.assert.equal(appendRes.status, 200, `trial ${trial} frames failed`);

      const verifyRes = await httpFetch(target, `/try/runs/${body.runId}/verify`, {
        method: "POST",
        headers: { ...actor.headers, "content-type": "application/json", "content-length": "2" },
        body: "{}",
      });
      const verifyBody = await verifyRes.json();
      ctx.assert.equal(verifyRes.status, 200, `trial ${trial} verify failed: ${JSON.stringify(verifyBody)}`);
      ctx.assert.equal(verifyBody.ok, true);
      ctx.assert.equal(verifyBody.structureOk, true);
      ctx.assert.equal(verifyBody.status, "unverified_no_server_engine");
      ctx.assert.equal(verifyBody.trust, "self_reported");
      ctx.assertOracle("ORA-RUN-REPLAY", {
        frames,
        header: { runId: body.runId, appId: "demo-pbt-app", seed: body.seed, settings: body.settings, buildSha256: body.buildSha256, offline: false },
      });
    }

    // Build mismatch fails closed with 422 on authoritative rally reducer
    const mismatchRun = await startRun(target, actor, { appId: "rally", buildSha256: "rally-999" });
    ctx.assert.equal(
      (await postFrames(target, actor, mismatchRun.body.runId, [
        { seq: 1, kind: "start", dtMs: 0, nowMs: mismatchRun.startedAt, payload: {} },
        { seq: 2, kind: "end", dtMs: 10, nowMs: mismatchRun.startedAt + 10, payload: {} },
      ])).status,
      200,
    );
    const misVerify = await httpFetch(target, `/try/runs/${mismatchRun.body.runId}/verify`, {
      method: "POST",
      headers: { ...actor.headers, "content-type": "application/json", "content-length": "2" },
      body: "{}",
    });
    ctx.assert.equal(misVerify.status, 422);
    ctx.assert.equal((await misVerify.json()).status, "build_mismatch");

    // Missing end checkpoint fails closed with 422 on authoritative rally reducer
    const missingCpRun = await startRun(target, actor, { appId: "rally", buildSha256: "rally-1", seed: "77" });
    ctx.assert.equal(
      (await postFrames(target, actor, missingCpRun.body.runId, [
        { seq: 1, kind: "start", dtMs: 0, nowMs: missingCpRun.startedAt, payload: {} },
        { seq: 2, kind: "tick", mode: "play", dtMs: 16, nowMs: missingCpRun.startedAt + 16, payload: { now: missingCpRun.startedAt + 16 } },
        { seq: 3, kind: "end", dtMs: 10, nowMs: missingCpRun.startedAt + 26, payload: {} },
      ])).status,
      200,
    );
    const missingCpVerify = await httpFetch(target, `/try/runs/${missingCpRun.body.runId}/verify`, {
      method: "POST",
      headers: { ...actor.headers, "content-type": "application/json", "content-length": "2" },
      body: "{}",
    });
    ctx.assert.equal(missingCpVerify.status, 422);
    ctx.assert.equal((await missingCpVerify.json()).status, "missing_checkpoint");

    // Corrupted stateHash fails closed with 422 on authoritative rally reducer
    const badHashRun = await startRun(target, actor, { appId: "rally", buildSha256: "rally-1", seed: "77" });
    ctx.assert.equal(
      (await postFrames(target, actor, badHashRun.body.runId, [
        { seq: 1, kind: "start", dtMs: 0, nowMs: badHashRun.startedAt, payload: {}, stateHash: "0".repeat(64) },
        { seq: 2, kind: "tick", mode: "play", dtMs: 16, nowMs: badHashRun.startedAt + 16, payload: { now: badHashRun.startedAt + 16 }, stateHash: "0".repeat(64) },
        { seq: 3, kind: "end", dtMs: 10, nowMs: badHashRun.startedAt + 26, payload: {}, stateHash: "0".repeat(64) },
      ])).status,
      200,
    );
    const badHashVerify = await httpFetch(target, `/try/runs/${badHashRun.body.runId}/verify`, {
      method: "POST",
      headers: { ...actor.headers, "content-type": "application/json", "content-length": "2" },
      body: "{}",
    });
    ctx.assert.equal(badHashVerify.status, 422);
    const badHashBody = await badHashVerify.json();
    ctx.assert.equal(badHashBody.ok, false);
    ctx.assert.match(badHashBody.error || "", /diverg|mismatch/i);
  },
);

defineSuperCase(
  {
    id: "T2-M2-PBT-02",
    feature: "A3-06",
    tier: 2,
    milestone: "m2",
    pbtId: "PBT-06",
    oracle: ["ORA-RANK-TRUST"],
    title: "PBT-06: Seeded leaderboard submissions enforce cohort isolation, trust ordering, ties, and offline '*' marker",
  },
  async (ctx) => {
    const target = await getTarget();
    const rng = createSeededRng(20261222);
    const scope = `pbt-board-${crypto.randomUUID().slice(0, 8)}`;
    const cohorts = ["default", "hard-v2"];

    for (let i = 0; i < 10; i++) {
      const player = await signInLaunchpad(target);
      await ensureProfile(target, player, `Player${i}`, ["fox", "owl", "cat", "frog"][i % 4]);
      const cohort = cohorts[i % 2];
      const offline = i % 3 === 0;
      const nextTickAssisted = !offline && i % 4 === 1;
      const score = 100 + Math.floor(rng() * 5) * 50; // deliberate ties
      const res = await postLeague(target, player, `?scope=${scope}&cohort=${cohort}`, {
        action: "score",
        score,
        offline,
        nextTickAssisted,
      });
      ctx.assert.equal(res.status, 200, `player ${i} post failed`);
    }

    const tierKey = (r) => {
      const trustOrder = r.trust === "audited" ? 0 : r.trust === "verified" ? 1 : r.trust === "self_reported" ? 2 : 3;
      return trustOrder * 4 + (r.nextTickAssisted ? 2 : 0) + (r.offline ? 1 : 0);
    };
    const checkTierPrecedence = (rows) => {
      for (let i = 1; i < rows.length; i++) {
        ctx.assert.equal(
          tierKey(rows[i]) >= tierKey(rows[i - 1]),
          true,
          `tier precedence violated at ${i}: ${JSON.stringify(rows[i - 1])} -> ${JSON.stringify(rows[i])}`,
        );
      }
    };

    for (const cohort of cohorts) {
      const noOffline = await (await httpFetch(target, `/try/league/api?scope=${scope}&cohort=${cohort}&trust=all&includeOffline=false`, { method: "GET" })).json();
      ctx.assert.deepEqual(noOffline.offlineRows, []);
      ctx.assert.equal(noOffline.rows.every((r) => r.trust !== "offline"), true);
      checkTierPrecedence(noOffline.rows);
      ctx.assertOracle("ORA-RANK-TRUST", {
        appId: scope,
        queryCohort: cohort,
        includeOffline: false,
        rows: noOffline.rows.map((r) => ({ ...r, title: r.displayName })),
      });
      if (noOffline.stepAssistedRows.length) {
        ctx.assertOracle("ORA-RANK-TRUST", {
          appId: scope,
          queryCohort: cohort,
          includeOffline: false,
          rows: noOffline.stepAssistedRows.map((r) => ({ ...r, title: r.displayName })),
        });
      }

      const withOffline = await (await httpFetch(target, `/try/league/api?scope=${scope}&cohort=${cohort}&trust=all&includeOffline=true`, { method: "GET" })).json();
      checkTierPrecedence(withOffline.rows);
      for (const r of withOffline.offlineRows) {
        ctx.assert.equal(r.offlineMarker, "*");
        ctx.assert.match(r.badge || "", /\*/);
      }
      ctx.assertOracle("ORA-RANK-TRUST", {
        appId: scope,
        queryCohort: cohort,
        includeOffline: true,
        rows: withOffline.selfReportedRows.map((r) => ({ ...r, title: r.displayName })),
      });
      if (withOffline.offlineRows.length) {
        ctx.assertOracle("ORA-RANK-TRUST", {
          appId: scope,
          queryCohort: cohort,
          includeOffline: true,
          rows: withOffline.offlineRows.map((r) => ({ ...r, title: r.displayName })),
        });
      }
    }
  },
);
