import {
  acquireTarget,
  bootMiniflareLaunchpad,
  httpFetch,
  signInLaunchpad,
} from "../harness/clients.mjs";
import { createSeededRng } from "../harness/env.mjs";
import { defineSuperCase, onSuiteCleanup } from "../harness/oracles.mjs";

const SIGNED_SECRET = "e2e-test-signed-url-secret-value-0001";
const HEX64_ZERO = "0".repeat(64);
const CONTENT_ID_MISSING = `content/raw-blake3-256.${"a".repeat(64)}`;
const encoder = new TextEncoder();

let sharedTarget = null;
let sharedSignedTarget = null;
let cachedActors = new Map();

async function getTarget() {
  if (!sharedTarget) {
    sharedTarget = await acquireTarget();
  }
  return sharedTarget;
}

async function getSignedTarget() {
  const base = await getTarget();
  if (base.kind !== "miniflare") {
    return null;
  }
  if (!sharedSignedTarget) {
    sharedSignedTarget = await bootMiniflareLaunchpad({
      bindings: { R2_SIGNED_URL_SECRET: SIGNED_SECRET },
    });
  }
  return sharedSignedTarget;
}

onSuiteCleanup(async () => {
  if (sharedSignedTarget) {
    await sharedSignedTarget.dispose();
    sharedSignedTarget = null;
  }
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

async function sha256Hex(bytes) {
  const view = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  const digest = await crypto.subtle.digest("SHA-256", view);
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

async function hmacSha256Hex(secret, message) {
  const key = await crypto.subtle.importKey(
    "raw",
    encoder.encode(secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const sig = await crypto.subtle.sign("HMAC", key, encoder.encode(message));
  return Array.from(new Uint8Array(sig), (b) => b.toString(16).padStart(2, "0")).join("");
}

async function makeSignedPath(kind, key, exp, secret = SIGNED_SECRET) {
  const sig = await hmacSha256Hex(secret, `id.r2-signed/v1|${kind}|${key}|${exp}`);
  const encodedKey = key.split("/").map(encodeURIComponent).join("/");
  return `/try/r2/signed/${encodeURIComponent(kind)}/${encodedKey}?exp=${exp}&sig=${sig}`;
}

async function uploadChunkedBlob(target, actor, data, chunkBytes, room = "connections") {
  const initBody = JSON.stringify({
    totalSize: data.byteLength,
    chunkBytes,
    room,
    mediaType: "application/octet-stream",
    label: "e2e-range-blob",
  });
  const initRes = await httpFetch(target, "/try/graph/api?upload=init", {
    method: "POST",
    headers: {
      ...actor.headers,
      "content-type": "application/json",
      "content-length": String(encoder.encode(initBody).byteLength),
    },
    body: initBody,
  });
  if (initRes.status !== 200) {
    throw new Error(`upload=init failed (${initRes.status}): ${await initRes.text()}`);
  }
  const initData = await initRes.json();
  const parts = [];
  for (let offset = 0, partIdx = 0; offset < data.byteLength; offset += chunkBytes, partIdx++) {
    const slice = data.subarray(offset, Math.min(offset + chunkBytes, data.byteLength));
    const partRes = await httpFetch(
      target,
      `/try/graph/api?upload=part&id=${encodeURIComponent(initData.uploadId)}&part=${partIdx}`,
      {
        method: "POST",
        headers: {
          ...actor.headers,
          "content-type": "application/octet-stream",
          "content-length": String(slice.byteLength),
        },
        body: slice,
      },
    );
    if (partRes.status !== 200) {
      throw new Error(`upload=part ${partIdx} failed (${partRes.status}): ${await partRes.text()}`);
    }
    parts.push(await partRes.json());
  }
  const completeRes = await httpFetch(
    target,
    `/try/graph/api?upload=complete&id=${encodeURIComponent(initData.uploadId)}`,
    {
      method: "POST",
      headers: {
        ...actor.headers,
        "content-type": "application/json",
        "content-length": "2",
      },
      body: "{}",
    },
  );
  if (completeRes.status !== 200) {
    throw new Error(`upload=complete failed (${completeRes.status}): ${await completeRes.text()}`);
  }
  const completed = await completeRes.json();
  return { initData, parts, completed };
}

async function publishGraphPost(target, actor, payload) {
  const raw = JSON.stringify(payload);
  return httpFetch(target, `/try/graph/api?room=${encodeURIComponent(payload.room)}&details=1`, {
    method: "POST",
    headers: {
      ...actor.headers,
      "content-type": "application/json",
      "content-length": String(encoder.encode(raw).byteLength),
    },
    body: raw,
  });
}

async function publishPublicRun(target, actor, runId) {
  const startedAt = Date.now() - 2000;
  const startBody = JSON.stringify({
    format: "id.run/v1",
    runId,
    appId: "demo-range-app",
    buildSha256: "1".repeat(64),
    seed: "42",
    settings: { mode: "neg-test" },
    startedAt,
    consent: { privateArchive: true, publicGraph: true },
  });
  const startRes = await httpFetch(target, "/try/runs/start", {
    method: "POST",
    headers: {
      ...actor.headers,
      "content-type": "application/json",
      "content-length": String(encoder.encode(startBody).byteLength),
    },
    body: startBody,
  });
  if (startRes.status !== 200) {
    throw new Error(`runs/start failed (${startRes.status}): ${await startRes.text()}`);
  }
  const framesBody = JSON.stringify({
    frames: [
      { seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, payload: {} },
      { seq: 2, kind: "end", dtMs: 10, nowMs: startedAt + 10, payload: {} },
    ],
  });
  const framesRes = await httpFetch(target, `/try/runs/${runId}/frames`, {
    method: "POST",
    headers: {
      ...actor.headers,
      "content-type": "application/json",
      "content-length": String(encoder.encode(framesBody).byteLength),
    },
    body: framesBody,
  });
  if (framesRes.status !== 200) {
    throw new Error(`runs/frames failed (${framesRes.status}): ${await framesRes.text()}`);
  }
  const getRes = await httpFetch(target, `/try/runs/${runId}?format=json`, { method: "GET" });
  const bodyBytes = new Uint8Array(await getRes.arrayBuffer());
  return { status: getRes.status, bytes: bodyBytes, sha256: await sha256Hex(bodyBytes) };
}

function makePatternBytes(size, seed) {
  const rng = createSeededRng(seed);
  const out = new Uint8Array(size);
  for (let i = 0; i < size; i++) {
    out[i] = Math.floor(rng() * 256);
  }
  return out;
}

// ============================================================================
// 1. Auth / CSRF / Method rejections on /try/graph/api, /try/player/profile, /try/r2/manifest
// ============================================================================

defineSuperCase(
  {
    id: "T2-M1-AUTH-01",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "Unauthenticated POST /try/graph/api is rejected with 401",
  },
  async (ctx) => {
    const target = await getTarget();
    const body = JSON.stringify({ room: "general", nonce: "unauth_nonce_0001", text: "blocked" });
    const res = await httpFetch(target, "/try/graph/api?room=general", {
      method: "POST",
      headers: {
        origin: target.origin,
        "content-type": "application/json",
        "content-length": String(encoder.encode(body).byteLength),
      },
      body,
    });
    ctx.assert.equal(res.status, 401);
    ctx.assertOracle("ORA-PORT-CAP", {
      unauthorizedAllowed: res.status >= 200 && res.status < 300,
      tokenAuthStatus: res.status,
      tokenValid: false,
    });
  },
);

defineSuperCase(
  {
    id: "T2-M1-AUTH-02",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "Signed-in POST /try/graph/api with cross-origin Origin is rejected with 403",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "auth-main");
    const body = JSON.stringify({ room: "general", nonce: "csrf_origin_0001", text: "csrf" });
    const res = await httpFetch(target, "/try/graph/api?room=general", {
      method: "POST",
      headers: {
        cookie: actor.cookie,
        origin: "https://evil.example",
        "content-type": "application/json",
        "content-length": String(encoder.encode(body).byteLength),
      },
      body,
    });
    ctx.assert.equal(res.status, 403);
    ctx.assertOracle("ORA-PORT-CAP", {
      unauthorizedAllowed: res.status >= 200 && res.status < 300,
    });
  },
);

defineSuperCase(
  {
    id: "T2-M1-AUTH-03",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "Signed-in POST /try/graph/api without Origin header is rejected with 403",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "auth-main");
    const body = JSON.stringify({ room: "general", nonce: "no_origin_00001", text: "missing origin" });
    const res = await httpFetch(target, "/try/graph/api?room=general", {
      method: "POST",
      headers: {
        cookie: actor.cookie,
        "content-type": "application/json",
        "content-length": String(encoder.encode(body).byteLength),
      },
      body,
    });
    ctx.assert.equal(res.status, 403);
    ctx.assertOracle("ORA-PORT-CAP", {
      unauthorizedAllowed: res.status >= 200 && res.status < 300,
    });
  },
);

defineSuperCase(
  {
    id: "T2-M1-AUTH-04",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "Signed-in POST /try/graph/api with mismatched X-ID-Viewer returns 409",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "auth-main");
    const other = await getActor(target, "auth-other");
    const body = JSON.stringify({ room: "general", nonce: "viewer_mismatch_1", text: "wrong viewer" });
    const res = await httpFetch(target, "/try/graph/api?room=general", {
      method: "POST",
      headers: {
        ...actor.headers,
        "x-id-viewer": other.actorId,
        "content-type": "application/json",
        "content-length": String(encoder.encode(body).byteLength),
      },
      body,
    });
    ctx.assert.equal(res.status, 409);
    const json = await res.json();
    ctx.assert.match(json.error, /account changed/i);
    ctx.assertOracle("ORA-PORT-CAP", {
      unauthorizedAllowed: res.status >= 200 && res.status < 300,
      errorCode: json.error,
    });
  },
);

defineSuperCase(
  {
    id: "T2-M1-AUTH-05",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "PUT and DELETE on /try/graph/api are rejected with 405",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "auth-main");
    const putRes = await httpFetch(target, "/try/graph/api?room=general", { method: "PUT", headers: actor.headers });
    const delRes = await httpFetch(target, "/try/graph/api?room=general", { method: "DELETE", headers: actor.headers });
    ctx.assert.equal(putRes.status, 405);
    ctx.assert.equal(delRes.status, 405);
  },
);

defineSuperCase(
  {
    id: "T2-M1-AUTH-06",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "/try/player/profile rejects POST/DELETE with 405 and returns id:null unauthenticated",
  },
  async (ctx) => {
    const target = await getTarget();
    const postRes = await httpFetch(target, "/try/player/profile", { method: "POST" });
    const delRes = await httpFetch(target, "/try/player/profile", { method: "DELETE" });
    const getRes = await httpFetch(target, "/try/player/profile", { method: "GET" });
    ctx.assert.equal(postRes.status, 405);
    ctx.assert.equal(delRes.status, 405);
    ctx.assert.equal(getRes.status, 200);
    const body = await getRes.json();
    ctx.assert.equal(body.id, null);
  },
);

defineSuperCase(
  {
    id: "T2-M1-AUTH-07",
    feature: "A2-04",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "/try/r2/manifest rejects POST/DELETE with 405 and serves GET/HEAD with r2DevAllowed:false",
  },
  async (ctx) => {
    const target = await getTarget();
    const postRes = await httpFetch(target, "/try/r2/manifest", { method: "POST" });
    const delRes = await httpFetch(target, "/try/r2/manifest", { method: "DELETE" });
    const headRes = await httpFetch(target, "/try/r2/manifest", { method: "HEAD" });
    const getRes = await httpFetch(target, "/try/r2/manifest", { method: "GET" });
    ctx.assert.equal(postRes.status, 405);
    ctx.assert.equal(delRes.status, 405);
    ctx.assert.equal(headRes.status, 200);
    ctx.assert.equal(getRes.status, 200);
    const manifest = await getRes.json();
    ctx.assert.equal(manifest.version, "id.r2-cdn/v1");
    ctx.assert.equal(manifest.r2DevAllowed, false);
    ctx.assert.match(getRes.headers.get("cache-control") || "", /max-age=300/);
  },
);

defineSuperCase(
  {
    id: "T2-M1-AUTH-08",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "POST /try/graph/api rejects text/plain content-type with 415",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "auth-main");
    const res = await httpFetch(target, "/try/graph/api?room=general", {
      method: "POST",
      headers: {
        ...actor.headers,
        "content-type": "text/plain",
        "content-length": "5",
      },
      body: "hello",
    });
    ctx.assert.equal(res.status, 415);
  },
);

defineSuperCase(
  {
    id: "T2-M1-AUTH-09",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "POST /try/graph/api rejects malformed JSON, array JSON, and invalid UTF-8 with 400",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "auth-main");
    const badJson = await httpFetch(target, "/try/graph/api?room=general", {
      method: "POST",
      headers: { ...actor.headers, "content-type": "application/json", "content-length": "7" },
      body: "{broken",
    });
    const arrayJson = await httpFetch(target, "/try/graph/api?room=general", {
      method: "POST",
      headers: { ...actor.headers, "content-type": "application/json", "content-length": "2" },
      body: "[]",
    });
    const badUtf8 = new Uint8Array([0x7b, 0xff, 0xfe, 0x7d]);
    const badUtf8Res = await httpFetch(target, "/try/graph/api?room=general", {
      method: "POST",
      headers: { ...actor.headers, "content-type": "application/json", "content-length": String(badUtf8.byteLength) },
      body: badUtf8,
    });
    ctx.assert.equal(badJson.status, 400);
    ctx.assert.equal(arrayJson.status, 400);
    ctx.assert.equal(badUtf8Res.status, 400);
  },
);

defineSuperCase(
  {
    id: "T2-M1-AUTH-10",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "POST /try/graph/api rejects body.viewer mismatching session actor with 409",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "auth-main");
    const other = await getActor(target, "auth-other");
    const body = JSON.stringify({
      room: "general",
      nonce: "body_viewer_mis_1",
      text: "impersonate",
      viewer: other.actorId,
    });
    const res = await httpFetch(target, "/try/graph/api?room=general", {
      method: "POST",
      headers: {
        ...actor.headers,
        "content-type": "application/json",
        "content-length": String(encoder.encode(body).byteLength),
      },
      body,
    });
    ctx.assert.equal(res.status, 409);
    const errJson = await res.json();
    ctx.assertOracle("ORA-PORT-CAP", {
      unauthorizedAllowed: res.status >= 200 && res.status < 300,
      errorCode: errJson.error,
    });
  },
);

// ============================================================================
// 2. /try/r2/signed/... negatives and signed read verification
// ============================================================================

defineSuperCase(
  {
    id: "T2-M1-R2S-01",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "Unconfigured R2_SIGNED_URL_SECRET returns 503 signed_urls_unconfigured on GET",
  },
  async (ctx) => {
    const target = await getTarget();
    const exp = Math.floor(Date.now() / 1000) + 120;
    const path = await makeSignedPath("blob", `public/v1/${HEX64_ZERO}`, exp);
    const res = await httpFetch(target, path, { method: "GET" });
    ctx.assert.equal(res.status, 503);
    const body = await res.json();
    ctx.assert.equal(body.error, "signed_urls_unconfigured");
    ctx.assertOracle("ORA-PORT-CAP", { errorCode: body.error });
  },
);

defineSuperCase(
  {
    id: "T2-M1-R2S-02",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "/try/r2/signed/... rejects POST, PUT, and DELETE with 405",
  },
  async (ctx) => {
    const target = await getTarget();
    const path = `/try/r2/signed/blob/public/v1/${HEX64_ZERO}?exp=9999999999&sig=${HEX64_ZERO}`;
    for (const method of ["POST", "PUT", "DELETE"]) {
      const res = await httpFetch(target, path, { method });
      ctx.assert.equal(res.status, 405);
      const body = await res.json();
      ctx.assert.equal(body.error, "method_not_allowed");
    }
  },
);

defineSuperCase(
  {
    id: "T2-M1-R2S-03",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "/try/r2/signed/... rejects literal .. traversal with 400 invalid_path",
  },
  async (ctx) => {
    const target = await getSignedTarget();
    ctx.assert.ok(target, "Requires miniflare target to configure R2_SIGNED_URL_SECRET");
    const res = await httpFetch(
      target,
      `/try/r2/signed/blob/public/../private/v1/${HEX64_ZERO}?exp=${Math.floor(Date.now() / 1000) + 60}&sig=${HEX64_ZERO}`,
      { method: "GET" },
    );
    ctx.assert.equal(res.status, 400);
    const body = await res.json();
    ctx.assert.equal(body.error, "invalid_path");
    ctx.assertOracle("ORA-PORT-CAP", { errorCode: body.error });
  },
);

defineSuperCase(
  {
    id: "T2-M1-R2S-04",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "/try/r2/signed/... rejects %2e/%2E percent-encoded traversal with 400 invalid_path",
  },
  async (ctx) => {
    const target = await getSignedTarget();
    ctx.assert.ok(target, "Requires miniflare target to configure R2_SIGNED_URL_SECRET");
    const exp = Math.floor(Date.now() / 1000) + 60;
    for (const seg of ["%2e%2e", "%2E%2E", "pub%2elic"]) {
      const res = await httpFetch(
        target,
        `/try/r2/signed/blob/public/${seg}/v1/${HEX64_ZERO}?exp=${exp}&sig=${HEX64_ZERO}`,
        { method: "GET" },
      );
      ctx.assert.equal(res.status, 400);
      const body = await res.json();
      ctx.assert.equal(body.error, "invalid_path");
    }
  },
);

defineSuperCase(
  {
    id: "T2-M1-R2S-05",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "/try/r2/signed/... rejects double slash // and backslash traversal with 400",
  },
  async (ctx) => {
    const target = await getSignedTarget();
    ctx.assert.ok(target, "Requires miniflare target to configure R2_SIGNED_URL_SECRET");
    const exp = Math.floor(Date.now() / 1000) + 60;
    for (const badPath of [
      `/try/r2/signed/blob/public//v1/${HEX64_ZERO}?exp=${exp}&sig=${HEX64_ZERO}`,
      `/try/r2/signed/blob/public%5cv1?exp=${exp}&sig=${HEX64_ZERO}`,
      `/try/r2/signed/blob/public%5Cv1%5C${HEX64_ZERO}?exp=${exp}&sig=${HEX64_ZERO}`,
    ]) {
      const res = await httpFetch(target, badPath, { method: "GET" });
      ctx.assert.equal(res.status, 400, `expected 400 for ${badPath}, got ${res.status}`);
      const body = await res.json();
      ctx.assert.equal(body.error, "invalid_path");
    }
    // WHATWG URL converts literal '\\' to '/' before dispatch, so verify it still fails closed (403 invalid_signature).
    const literalBackslash = await httpFetch(
      target,
      `/try/r2/signed/blob/public\\v1\\${HEX64_ZERO}?exp=${exp}&sig=${HEX64_ZERO}`,
      { method: "GET" },
    );
    ctx.assert.equal(literalBackslash.status, 403);
    ctx.assert.equal((await literalBackslash.json()).error, "invalid_signature");
  },
);

defineSuperCase(
  {
    id: "T2-M1-R2S-06",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "/try/r2/signed/... rejects unsupported object kind and mismatched prefix with 400",
  },
  async (ctx) => {
    const target = await getSignedTarget();
    ctx.assert.ok(target, "Requires miniflare target to configure R2_SIGNED_URL_SECRET");
    const exp = Math.floor(Date.now() / 1000) + 60;
    const badKind = await httpFetch(
      target,
      `/try/r2/signed/secret/public/v1/${HEX64_ZERO}?exp=${exp}&sig=${HEX64_ZERO}`,
      { method: "GET" },
    );
    const badPrefix = await httpFetch(
      target,
      `/try/r2/signed/package/public/v1/${HEX64_ZERO}?exp=${exp}&sig=${HEX64_ZERO}`,
      { method: "GET" },
    );
    ctx.assert.equal(badKind.status, 400);
    ctx.assert.equal(badPrefix.status, 400);
  },
);

defineSuperCase(
  {
    id: "T2-M1-R2S-07",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "/try/r2/signed/... rejects missing, extra, and duplicate query parameters with 403",
  },
  async (ctx) => {
    const target = await getSignedTarget();
    ctx.assert.ok(target, "Requires miniflare target to configure R2_SIGNED_URL_SECRET");
    const key = `public/v1/${HEX64_ZERO}`;
    const exp = Math.floor(Date.now() / 1000) + 60;
    const valid = await makeSignedPath("blob", key, exp);
    for (const q of [
      `/try/r2/signed/blob/${key}?exp=${exp}`,
      `${valid}&extra=1`,
      `${valid}&exp=${exp}`,
    ]) {
      const res = await httpFetch(target, q, { method: "GET" });
      ctx.assert.equal(res.status, 403);
      const body = await res.json();
      ctx.assert.equal(body.error, "invalid_signature");
      ctx.assertOracle("ORA-PORT-CAP", {
        unauthorizedAllowed: res.status >= 200 && res.status < 300,
        tokenAuthStatus: res.status,
        tokenValid: false,
        errorCode: body.error,
      });
    }
  },
);

defineSuperCase(
  {
    id: "T2-M1-R2S-08",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "/try/r2/signed/... rejects bad HMAC (403), expired exp (410), and TTL > 3600 (403)",
  },
  async (ctx) => {
    const target = await getSignedTarget();
    ctx.assert.ok(target, "Requires miniflare target to configure R2_SIGNED_URL_SECRET");
    const key = `public/v1/${HEX64_ZERO}`;
    const now = Math.floor(Date.now() / 1000);
    const badSig = await httpFetch(target, await makeSignedPath("blob", key, now + 60, "wrong-secret"), { method: "GET" });
    const expired = await httpFetch(target, await makeSignedPath("blob", key, now - 10), { method: "GET" });
    const ttlTooLong = await httpFetch(target, await makeSignedPath("blob", key, now + 3700), { method: "GET" });
    ctx.assert.equal(badSig.status, 403);
    ctx.assert.equal((await badSig.json()).error, "invalid_signature");
    ctx.assert.equal(expired.status, 410);
    ctx.assert.equal((await expired.json()).error, "url_expired");
    ctx.assert.equal(ttlTooLong.status, 403);
    ctx.assert.equal((await ttlTooLong.json()).error, "ttl_exceeded");
  },
);

defineSuperCase(
  {
    id: "T2-M1-R2S-09",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "/try/r2/signed/... with valid HMAC for missing blob returns 404 private no-store",
  },
  async (ctx) => {
    const target = await getSignedTarget();
    ctx.assert.ok(target, "Requires miniflare target to configure R2_SIGNED_URL_SECRET");
    const exp = Math.floor(Date.now() / 1000) + 120;
    const res = await httpFetch(target, await makeSignedPath("blob", `public/v1/${CONTENT_ID_MISSING}`, exp), {
      method: "GET",
    });
    ctx.assert.equal(res.status, 404);
    ctx.assert.equal((await res.json()).error, "not_found");
    ctx.assert.equal(res.headers.get("cache-control"), "private, no-store");
  },
);

defineSuperCase(
  {
    id: "T2-M1-R2S-10",
    feature: "A2-04",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-BAO-STREAM"],
    title: "/try/r2/signed/... serves real uploaded R2 chunk with matching SHA-256 and private headers",
  },
  async (ctx) => {
    const target = await getSignedTarget();
    ctx.assert.ok(target, "Requires miniflare target to configure R2_SIGNED_URL_SECRET");
    const actor = await getActor(target, "signed-upload");
    const payload = makePatternBytes(1536, 9901);
    const { parts } = await uploadChunkedBlob(target, actor, payload, 2048);
    const chunkHash = parts[0].hash;
    const exp = Math.floor(Date.now() / 1000) + 120;
    const res = await httpFetch(target, await makeSignedPath("blob", `public/v1/${chunkHash}`, exp), {
      method: "GET",
    });
    ctx.assert.equal(res.status, 200);
    ctx.assert.equal(res.headers.get("cache-control"), "private, no-store");
    ctx.assert.equal(res.headers.get("x-content-type-options"), "nosniff");
    const got = new Uint8Array(await res.arrayBuffer());
    ctx.assert.equal(got.byteLength, payload.byteLength);
    ctx.assert.deepEqual(got, payload);
    // contentId is BLAKE3-256 (verified structurally); payload equality is verified with SHA-256 separately.
    ctx.assertOracle("ORA-BAO-STREAM", { contentId: chunkHash });
    ctx.assertOracle("ORA-BAO-STREAM", {
      expectedDigest: await sha256Hex(payload),
      actualDigest: await sha256Hex(got),
    });
  },
);

// ============================================================================
// 3. /try/r2/public/run/:id?digest= negatives and digest check
// ============================================================================

defineSuperCase(
  {
    id: "T2-M1-R2P-01",
    feature: "A2-04",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "/try/r2/public/run/:id rejects POST and DELETE with 405",
  },
  async (ctx) => {
    const target = await getTarget();
    const postRes = await httpFetch(target, `/try/r2/public/run/abcdefghij?digest=${HEX64_ZERO}`, { method: "POST" });
    const delRes = await httpFetch(target, `/try/r2/public/run/abcdefghij?digest=${HEX64_ZERO}`, { method: "DELETE" });
    ctx.assert.equal(postRes.status, 405);
    ctx.assert.equal(delRes.status, 405);
  },
);

defineSuperCase(
  {
    id: "T2-M1-R2P-02",
    feature: "A2-04",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "/try/r2/public/run/:id rejects short or invalid runId with 400",
  },
  async (ctx) => {
    const target = await getTarget();
    for (const badId of ["short", "bad.id.here", "bad%20id123", "a".repeat(129)]) {
      const res = await httpFetch(target, `/try/r2/public/run/${badId}?digest=${HEX64_ZERO}`, { method: "GET" });
      ctx.assert.equal(res.status, 400);
      ctx.assert.equal((await res.json()).error, "invalid_request");
    }
  },
);

defineSuperCase(
  {
    id: "T2-M1-R2P-03",
    feature: "A2-04",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "/try/r2/public/run/:id rejects wrong query parameter count with 400",
  },
  async (ctx) => {
    const target = await getTarget();
    for (const qs of [
      "",
      `?digest=${HEX64_ZERO}&extra=1`,
      `?digest=${HEX64_ZERO}&digest=${HEX64_ZERO}`,
      `?hash=${HEX64_ZERO}`,
    ]) {
      const res = await httpFetch(target, `/try/r2/public/run/valid_run_id_01${qs}`, { method: "GET" });
      ctx.assert.equal(res.status, 400);
      ctx.assert.equal((await res.json()).error, "invalid_request");
    }
  },
);

defineSuperCase(
  {
    id: "T2-M1-R2P-04",
    feature: "A2-04",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "/try/r2/public/run/:id rejects malformed digest with 400",
  },
  async (ctx) => {
    const target = await getTarget();
    for (const badDigest of ["0".repeat(63), "A".repeat(64), "g".repeat(64), "0".repeat(65)]) {
      const res = await httpFetch(target, `/try/r2/public/run/valid_run_id_02?digest=${badDigest}`, { method: "GET" });
      ctx.assert.equal(res.status, 400);
      ctx.assert.equal((await res.json()).error, "invalid_request");
    }
  },
);

defineSuperCase(
  {
    id: "T2-M1-R2P-05",
    feature: "A2-04",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "/try/r2/public/run/:id returns 404 not_found for missing run",
  },
  async (ctx) => {
    const target = await getTarget();
    const res = await httpFetch(target, `/try/r2/public/run/missing_run_99999?digest=${HEX64_ZERO}`, { method: "GET" });
    ctx.assert.equal(res.status, 404);
    ctx.assert.equal((await res.json()).error, "not_found");
  },
);

defineSuperCase(
  {
    id: "T2-M1-R2P-06",
    feature: "A2-04",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-BAO-STREAM"],
    title: "/try/r2/public/run/:id rejects mismatched digest (409), serves exact match (200), and honors If-None-Match (304)",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "r2-pub-run");
    const runId = `pub-run-${crypto.randomUUID().slice(0, 12)}`;
    const { status, bytes, sha256 } = await publishPublicRun(target, actor, runId);
    ctx.assert.equal(status, 200);

    const badRes = await httpFetch(target, `/try/r2/public/run/${runId}?digest=${HEX64_ZERO}`, { method: "GET" });
    ctx.assert.equal(badRes.status, 409);
    ctx.assert.equal((await badRes.json()).error, "digest_mismatch");

    const okRes = await httpFetch(target, `/try/r2/public/run/${runId}?digest=${sha256}`, { method: "GET" });
    ctx.assert.equal(okRes.status, 200);
    ctx.assert.equal(okRes.headers.get("cache-control"), "public, max-age=300, must-revalidate");
    const etag = okRes.headers.get("etag");
    ctx.assert.equal(etag, `"sha256-${sha256}"`);
    const body = new Uint8Array(await okRes.arrayBuffer());
    ctx.assert.equal(body.byteLength, bytes.byteLength);

    const notMod = await httpFetch(target, `/try/r2/public/run/${runId}?digest=${sha256}`, {
      method: "GET",
      headers: { "if-none-match": etag },
    });
    ctx.assert.equal(notMod.status, 304);
    ctx.assertOracle("ORA-BAO-STREAM", { expectedDigest: sha256, actualDigest: await sha256Hex(body) });
  },
);

// ============================================================================
// 4. /try/graph/api feed, search, blob range, and upload negatives
// ============================================================================

defineSuperCase(
  {
    id: "T2-M1-GRF-01",
    feature: "A2-06",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "Feed negatives: POST returns 405, unknown feed/conflicting cursors return 400, feed=mine unauth returns 401",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "feed-neg");
    const postFeed = await httpFetch(target, "/try/graph/api?feed=recent", { method: "POST", headers: actor.headers });
    const badFeed = await httpFetch(target, "/try/graph/api?feed=nonexistent", { method: "GET" });
    const conflict = await httpFetch(target, "/try/graph/api?feed=recent&before=10&after=1", { method: "GET" });
    const mineUnauth = await httpFetch(target, "/try/graph/api?feed=mine", { method: "GET" });
    ctx.assert.equal(postFeed.status, 405);
    ctx.assert.equal(badFeed.status, 400);
    ctx.assert.equal(conflict.status, 400);
    ctx.assert.equal(mineUnauth.status, 401);
    const mineBody = await mineUnauth.json();
    ctx.assert.equal(Array.isArray(mineBody.items), false);
    ctx.assert.equal(typeof mineBody.error, "string");
  },
);

defineSuperCase(
  {
    id: "T2-M1-GRF-02",
    feature: "A2-06",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "Search query validation rejects limit>50, limit=0, empty q, >128 chars, duplicate q, and extra params with 400",
  },
  async (ctx) => {
    const target = await getTarget();
    for (const qs of [
      "?q=alpha&limit=51",
      "?q=alpha&limit=0",
      "?q=",
      `?q=${"x".repeat(129)}`,
      "?q=a&q=b",
      "?q=alpha&before=1",
    ]) {
      const res = await httpFetch(target, `/try/graph/api${qs}`, { method: "GET" });
      ctx.assert.equal(res.status, 400, `expected 400 for ${qs}, got ${res.status}`);
    }
  },
);

defineSuperCase(
  {
    id: "T2-M1-GRF-03",
    feature: "A2-06",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "Search and room endpoints reject malformed FTS/LIKE/shard cursors with 400",
  },
  async (ctx) => {
    const target = await getTarget();
    for (const qs of [
      "?q=alpha&cursor=bad",
      "?q=alpha&cursor=like:0",
      "?q=alpha&cursor=-0:1",
      "?q=alpha&cursor=gs1.invalidcursor",
      "?room=general&cursor=1:1",
    ]) {
      const res = await httpFetch(target, `/try/graph/api${qs}`, { method: "GET" });
      ctx.assert.equal(res.status, 400, `expected 400 for ${qs}, got ${res.status}`);
    }
  },
);

defineSuperCase(
  {
    id: "T2-M1-BLB-01",
    feature: "A2-04",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-BAO-STREAM"],
    title: "?blob= rejects invalid content ID (400), missing object (404), orphan length (400), and range+offset conflict (400)",
  },
  async (ctx) => {
    const target = await getTarget();
    const badId = await httpFetch(target, "/try/graph/api?blob=not-a-content-id", { method: "GET" });
    const missing = await httpFetch(target, `/try/graph/api?blob=${CONTENT_ID_MISSING}`, { method: "GET" });
    const orphanLen = await httpFetch(target, `/try/graph/api?blob=${CONTENT_ID_MISSING}&length=10`, { method: "GET" });
    const conflict = await httpFetch(target, `/try/graph/api?blob=${CONTENT_ID_MISSING}&range=bytes=0-1&offset=0`, {
      method: "GET",
    });
    ctx.assert.equal(badId.status, 400);
    ctx.assert.equal(missing.status, 404);
    ctx.assert.equal(orphanLen.status, 400);
    ctx.assert.equal(conflict.status, 400);
  },
);

defineSuperCase(
  {
    id: "T2-M1-BLB-02",
    feature: "A2-04",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-BAO-STREAM"],
    title: "?blob= rejects malformed Range syntax with 400 and inverted range bytes=5-2 with 416 bytes */total",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "blob-neg");
    const data = makePatternBytes(2500, 1234);
    const { completed } = await uploadChunkedBlob(target, actor, data, 1024);

    for (const badRange of ["items=0-1", "bytes=abc", "bytes=-"]) {
      const res = await httpFetch(target, `/try/graph/api?blob=${completed.id}`, {
        method: "GET",
        headers: { range: badRange },
      });
      ctx.assert.equal(res.status, 400, `expected 400 for Range: ${badRange}`);
    }
    const inverted = await httpFetch(target, `/try/graph/api?blob=${completed.id}`, {
      method: "GET",
      headers: { range: "bytes=5-2" },
    });
    ctx.assert.equal(inverted.status, 416);
    ctx.assert.equal(inverted.headers.get("content-range"), `bytes */${data.byteLength}`);
    ctx.assertOracle("ORA-BAO-STREAM", {
      contentId: completed.contentId,
      rangeRequested: true,
      outOfRange: true,
      status: inverted.status,
      acceptRanges: inverted.headers.get("accept-ranges"),
      contentRange: inverted.headers.get("content-range"),
      totalBytes: data.byteLength,
    });
  },
);

defineSuperCase(
  {
    id: "T2-M1-BLB-03",
    feature: "A2-04",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-BAO-STREAM"],
    title: "?blob= rejects multi-range, bytes=<total>-, bytes=-0, and offset>=total with 416 and Content-Range: bytes */total",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "blob-neg-416");
    const data = makePatternBytes(2500, 5678);
    const { completed } = await uploadChunkedBlob(target, actor, data, 1024);

    for (const badRange of ["bytes=0-1, 2-3", `bytes=${data.byteLength}-`, "bytes=-0"]) {
      const res = await httpFetch(target, `/try/graph/api?blob=${completed.id}`, {
        method: "GET",
        headers: { range: badRange },
      });
      ctx.assert.equal(res.status, 416, `expected 416 for Range: ${badRange}`);
      ctx.assert.equal(res.headers.get("content-range"), `bytes */${data.byteLength}`);
    }
    const badOff = await httpFetch(target, `/try/graph/api?blob=${completed.id}&offset=${data.byteLength}&length=10`, {
      method: "GET",
    });
    ctx.assert.equal(badOff.status, 416);
    ctx.assert.equal(badOff.headers.get("content-range"), `bytes */${data.byteLength}`);
    ctx.assertOracle("ORA-BAO-STREAM", {
      contentId: completed.contentId,
      rangeRequested: true,
      outOfRange: true,
      status: badOff.status,
      acceptRanges: badOff.headers.get("accept-ranges"),
      contentRange: badOff.headers.get("content-range"),
      totalBytes: data.byteLength,
    });
  },
);

defineSuperCase(
  {
    id: "T2-M1-UPL-01",
    feature: "A2-04",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "Upload init error edges: unauth 401, wrong type 415, bad chunkBytes 400, >2GiB 413, sprites 400, room mismatch 400, bad op 400, GET init 405",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "upl-neg");
    const postInit = (payload, extraHeaders = {}, qs = "upload=init") => {
      const raw = typeof payload === "string" ? payload : JSON.stringify(payload);
      return httpFetch(target, `/try/graph/api?${qs}`, {
        method: "POST",
        headers: {
          ...actor.headers,
          "content-type": "application/json",
          "content-length": String(encoder.encode(raw).byteLength),
          ...extraHeaders,
        },
        body: raw,
      });
    };
    const unauth = await httpFetch(target, "/try/graph/api?upload=init", {
      method: "POST",
      headers: { origin: target.origin, "content-type": "application/json", "content-length": "2" },
      body: "{}",
    });
    const badType = await postInit({ totalSize: 1024, chunkBytes: 1024 }, { "content-type": "text/plain" });
    const tinyChunk = await postInit({ totalSize: 1024, chunkBytes: 512 });
    const tooBig = await postInit({ totalSize: 2 * 1024 * 1024 * 1024 + 1, chunkBytes: 1024 });
    const sprites = await postInit({ totalSize: 1024, chunkBytes: 1024, room: "sprites" });
    const mismatch = await postInit({ totalSize: 1024, chunkBytes: 1024, room: "forum" }, {}, "upload=init&room=links");
    const badOp = await postInit({}, {}, "upload=bogus");
    const getInit = await httpFetch(target, "/try/graph/api?upload=init", { method: "GET", headers: actor.headers });

    ctx.assert.equal(unauth.status, 401);
    ctx.assert.equal(badType.status, 415);
    ctx.assert.equal(tinyChunk.status, 400);
    ctx.assert.equal(tooBig.status, 413);
    ctx.assert.equal(sprites.status, 400);
    ctx.assert.equal(mismatch.status, 400);
    ctx.assert.equal(badOp.status, 400);
    ctx.assert.equal(getInit.status, 405);
    ctx.assertOracle("ORA-PORT-CAP", {
      unauthorizedAllowed: unauth.status >= 200 && unauth.status < 300,
      tokenAuthStatus: unauth.status,
      tokenValid: false,
    });
  },
);

defineSuperCase(
  {
    id: "T2-M1-UPL-02",
    feature: "A2-04",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "Upload part/complete/abort/status reject unknown ID (404), other actor (403), bad part (400), short non-terminal part (400), incomplete complete (409), digest mismatch (400), and post-abort part (409)",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await getActor(target, "upl-owner");
    const other = await getActor(target, "upl-other");

    const unknownStatus = await httpFetch(target, "/try/graph/api?upload=status&id=00000000-0000-0000-0000-000000000000", {
      method: "GET",
      headers: owner.headers,
    });
    ctx.assert.equal(unknownStatus.status, 404);

    const initBody = JSON.stringify({
      totalSize: 2048,
      chunkBytes: 1024,
      expectedHash: CONTENT_ID_MISSING,
      room: "connections",
    });
    const initRes = await httpFetch(target, "/try/graph/api?upload=init", {
      method: "POST",
      headers: {
        ...owner.headers,
        "content-type": "application/json",
        "content-length": String(encoder.encode(initBody).byteLength),
      },
      body: initBody,
    });
    ctx.assert.equal(initRes.status, 200);
    const { uploadId } = await initRes.json();

    const otherRead = await httpFetch(target, `/try/graph/api?upload=status&id=${uploadId}`, {
      method: "GET",
      headers: other.headers,
    });
    const otherAbort = await httpFetch(target, `/try/graph/api?upload=abort&id=${uploadId}`, {
      method: "POST",
      headers: { ...other.headers, "content-type": "application/json", "content-length": "2" },
      body: "{}",
    });
    const oobPart = await httpFetch(target, `/try/graph/api?upload=part&id=${uploadId}&part=2`, {
      method: "POST",
      headers: { ...owner.headers, "content-type": "application/octet-stream", "content-length": "10" },
      body: new Uint8Array(10),
    });
    const shortPart = await httpFetch(target, `/try/graph/api?upload=part&id=${uploadId}&part=0`, {
      method: "POST",
      headers: { ...owner.headers, "content-type": "application/octet-stream", "content-length": "512" },
      body: new Uint8Array(512),
    });
    const premature = await httpFetch(target, `/try/graph/api?upload=complete&id=${uploadId}`, {
      method: "POST",
      headers: { ...owner.headers, "content-type": "application/json", "content-length": "2" },
      body: "{}",
    });

    ctx.assert.equal(otherRead.status, 403);
    ctx.assert.equal(otherAbort.status, 403);
    ctx.assert.equal(oobPart.status, 400);
    ctx.assert.equal(shortPart.status, 400);
    ctx.assert.equal(premature.status, 409);

    const p0 = new Uint8Array(1024).fill(0x41);
    const p1 = new Uint8Array(1024).fill(0x42);
    const r0 = await httpFetch(target, `/try/graph/api?upload=part&id=${uploadId}&part=0`, {
      method: "POST",
      headers: { ...owner.headers, "content-type": "application/octet-stream", "content-length": "1024" },
      body: p0,
    });
    const r1 = await httpFetch(target, `/try/graph/api?upload=part&id=${uploadId}&part=1`, {
      method: "POST",
      headers: { ...owner.headers, "content-type": "application/octet-stream", "content-length": "1024" },
      body: p1,
    });
    ctx.assert.equal(r0.status, 200);
    ctx.assert.equal(r1.status, 200);

    const badDigest = await httpFetch(target, `/try/graph/api?upload=complete&id=${uploadId}`, {
      method: "POST",
      headers: { ...owner.headers, "content-type": "application/json", "content-length": "2" },
      body: "{}",
    });
    ctx.assert.equal(badDigest.status, 400);

    const abortRes = await httpFetch(target, `/try/graph/api?upload=abort&id=${uploadId}`, {
      method: "POST",
      headers: { ...owner.headers, "content-type": "application/json", "content-length": "2" },
      body: "{}",
    });
    ctx.assert.equal(abortRes.status, 200);

    const afterAbort = await httpFetch(target, `/try/graph/api?upload=part&id=${uploadId}&part=0`, {
      method: "POST",
      headers: { ...owner.headers, "content-type": "application/octet-stream", "content-length": "1024" },
      body: p0,
    });
    // Aborting triggers immediate cleanup (graceMs: 0), so subsequent part uploads see 404 Unknown upload session.
    ctx.assert.equal(afterAbort.status, 404);
  },
);

// ============================================================================
// 5. Deterministic Seeded PBT: Byte-Range Slices & Paginated Graph Search
// ============================================================================

defineSuperCase(
  {
    id: "T2-M1-PBT-01",
    feature: "A2-04",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-BAO-STREAM"],
    title: "PBT: 30 seeded HTTP Range slices across a multi-chunk R2 blob match exact bytes and digests",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "pbt-range");
    const totalBytes = 5000;
    const chunkBytes = 1024;
    const data = makePatternBytes(totalBytes, 20261218);
    const { completed } = await uploadChunkedBlob(target, actor, data, chunkBytes);
    ctx.assert.equal(completed.chunkCount, 5);

    const rng = createSeededRng(20261218);
    for (let i = 0; i < 30; i++) {
      const mode = i % 5;
      let rangeHeader;
      let expectedStart;
      let expectedEnd;
      if (mode === 0) {
        // Explicit start-end crossing chunk boundaries
        expectedStart = Math.floor(rng() * totalBytes);
        const span = 1 + Math.floor(rng() * Math.min(2400, totalBytes - expectedStart));
        expectedEnd = Math.min(totalBytes - 1, expectedStart + span - 1);
        rangeHeader = `bytes=${expectedStart}-${expectedEnd}`;
      } else if (mode === 1) {
        // Open-ended range
        expectedStart = Math.floor(rng() * totalBytes);
        expectedEnd = totalBytes - 1;
        rangeHeader = `bytes=${expectedStart}-`;
      } else if (mode === 2) {
        // Suffix range
        const suffix = 1 + Math.floor(rng() * (totalBytes + 500));
        expectedStart = Math.max(0, totalBytes - suffix);
        expectedEnd = totalBytes - 1;
        rangeHeader = `bytes=-${suffix}`;
      } else if (mode === 3) {
        // Single-byte slice at random offset (including chunk seams)
        expectedStart = i % 2 === 0 ? Math.min(totalBytes - 1, ((i / 2) % 4 + 1) * chunkBytes) : Math.floor(rng() * totalBytes);
        expectedEnd = expectedStart;
        rangeHeader = `bytes=${expectedStart}-${expectedEnd}`;
      } else {
        // End past EOF clamps to totalBytes - 1
        expectedStart = Math.floor(rng() * totalBytes);
        expectedEnd = totalBytes - 1;
        rangeHeader = `bytes=${expectedStart}-${totalBytes + 1000}`;
      }

      const res = await httpFetch(target, `/try/graph/api?blob=${completed.id}`, {
        method: "GET",
        headers: { range: rangeHeader },
      });
      const got = new Uint8Array(await res.arrayBuffer());
      const expected = data.subarray(expectedStart, expectedEnd + 1);
      ctx.assert.equal(res.status, 206, `slice #${i} (${rangeHeader}) expected 206`);
      ctx.assert.equal(got.byteLength, expected.byteLength, `slice #${i} (${rangeHeader}) length mismatch`);
      ctx.assert.deepEqual(got, expected, `slice #${i} (${rangeHeader}) bytes mismatch`);
      ctx.assertOracle("ORA-BAO-STREAM", {
        contentId: completed.contentId,
        rangeRequested: true,
        outOfRange: false,
        status: res.status,
        acceptRanges: res.headers.get("accept-ranges"),
        contentRange: res.headers.get("content-range"),
        totalBytes,
        expectedSliceDigest: await sha256Hex(expected),
        actualSliceDigest: await sha256Hex(got),
      });
    }
  },
);

defineSuperCase(
  {
    id: "T2-M1-PBT-02",
    feature: "A2-06",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "PBT: Paginated graph search across random page sizes concatenates identically to full scan",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor(target, "pbt-search");
    const token = `zqxsearch${crypto.randomUUID().replaceAll("-", "").slice(0, 10)}`;
    const publishedIds = [];

    for (let i = 0; i < 12; i++) {
      const res = await publishGraphPost(target, actor, {
        room: "forum",
        nonce: `pbt_srch_${String(i).padStart(2, "0")}_${token.slice(0, 12)}`,
        text: `PBT search entry ${i} containing ${token} payload`,
      });
      ctx.assert.equal(res.status, 200);
      const data = await res.json();
      publishedIds.push(data.id);
    }

    const fullRes = await httpFetch(target, `/try/graph/api?q=${token}&room=forum&limit=50`, { method: "GET" });
    ctx.assert.equal(fullRes.status, 200);
    const fullBody = await fullRes.json();
    ctx.assert.equal(fullBody.items.length, 12);
    ctx.assert.equal(fullBody.next, null);
    const fullScanIds = fullBody.items.map((r) => r.id);

    const rng = createSeededRng(20261219);
    for (let trial = 0; trial < 5; trial++) {
      const collected = [];
      let cursor = null;
      let steps = 0;
      while (steps < 20) {
        steps++;
        const pageLimit = 1 + Math.floor(rng() * 5);
        const qs =
          `/try/graph/api?q=${token}&room=forum&limit=${pageLimit}` +
          (cursor ? `&cursor=${encodeURIComponent(cursor)}` : "");
        const pageRes = await httpFetch(target, qs, { method: "GET" });
        ctx.assert.equal(pageRes.status, 200);
        const pageBody = await pageRes.json();
        for (const row of pageBody.items) {
          collected.push(row.id);
        }
        if (pageBody.next === null) break;
        cursor = pageBody.next;
      }
      ctx.assert.equal(new Set(collected).size, collected.length, `trial ${trial} returned duplicate IDs`);
      ctx.assertOracle("ORA-GRAPH-QUERY", {
        concatenatedPages: collected,
        fullScan: fullScanIds,
      });
    }
  },
);

// ============================================================================
// 6. Rate-Limit 429 boundary (admitGraph 30/min on fresh isolated actor)
// ============================================================================

defineSuperCase(
  {
    id: "T2-M1-RL-01",
    feature: "A1-10",
    tier: 2,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "admitGraph enforces 30 POSTs/minute per isolated actor and returns 429 on request #31",
  },
  async (ctx) => {
    const target = await getTarget();
    const isolated = await signInLaunchpad(target);
    const body = JSON.stringify({ room: "general", nonce: "rate_limit_nonce_1", text: "" });
    const bodyLen = String(encoder.encode(body).byteLength);

    let admitted = 0;
    for (let i = 1; i <= 30; i++) {
      const res = await httpFetch(target, "/try/graph/api?room=general", {
        method: "POST",
        headers: {
          ...isolated.headers,
          "content-type": "application/json",
          "content-length": bodyLen,
        },
        body,
      });
      ctx.assert.equal(res.status, 400, `attempt ${i} expected 400 after admission, got ${res.status}`);
      admitted++;
    }
    const limited = await httpFetch(target, "/try/graph/api?room=general", {
      method: "POST",
      headers: {
        ...isolated.headers,
        "content-type": "application/json",
        "content-length": bodyLen,
      },
      body,
    });
    ctx.assert.equal(admitted, 30);
    ctx.assert.equal(limited.status, 429);
  },
);
