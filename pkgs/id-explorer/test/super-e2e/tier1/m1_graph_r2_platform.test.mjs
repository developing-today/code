import { createHash, randomBytes, randomUUID } from "node:crypto";
import { blake3 } from "@noble/hashes/blake3.js";
import {
  acquireTarget,
  httpFetch,
  openWebSocket,
  signInLaunchpad,
} from "../harness/clients.mjs";
import { defineSuperCase, onSuiteCleanup } from "../harness/oracles.mjs";

const utf8 = new TextEncoder();
const HEX64_RE = /^[0-9a-f]{64}$/;
const CONTENT_ID_RE = /^content\/raw-blake3-256\.([0-9a-f]{64})$/;
const PACK_V1_MAGIC = utf8.encode("id.graph-pack/v1\n");
const PACK_V2_MAGIC = utf8.encode("id.graph-pack/v2\n");

let sharedTarget = null;
let targetPromise = null;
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

onSuiteCleanup(async () => {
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

function toHex(bytes) {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

function blake3Id(bytes) {
  return "content/raw-blake3-256." + toHex(blake3(bytes));
}

function sha256Hex(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

function uniqueNonce(prefix = "e2e") {
  return `${prefix}-${Date.now().toString(36)}-${randomBytes(8).toString("hex")}`.slice(0, 72);
}

function uniqueTag(prefix = "tag") {
  return `${prefix}${randomBytes(6).toString("hex")}`;
}

function parseCsp(header) {
  const map = new Map();
  if (typeof header !== "string") return map;
  for (const part of header.split(";")) {
    const tokens = part.trim().split(/\s+/).filter(Boolean);
    if (tokens.length > 0) map.set(tokens[0].toLowerCase(), tokens.slice(1));
  }
  return map;
}

function canonicalDescObj(obj) {
  if (obj.kind === "file") {
    return {
      format: obj.format,
      hash: obj.hash,
      kind: "file",
      label: obj.label,
      size: obj.size,
      sources: [...obj.sources],
    };
  }
  if (obj.kind === "property") {
    return {
      key: obj.key,
      kind: "property",
      subject: obj.subject,
      value: obj.value,
    };
  }
  if (obj.undirected) {
    return {
      from: obj.from,
      kind: "link",
      note: obj.note,
      relation: obj.relation,
      to: obj.to,
      undirected: true,
    };
  }
  return {
    from: obj.from,
    kind: "link",
    note: obj.note,
    relation: obj.relation,
    to: obj.to,
  };
}

function descId(obj) {
  return blake3Id(utf8.encode(JSON.stringify(canonicalDescObj(obj))));
}

function encodeGraphPack(objectsList, blobsMap, full = true) {
  const sortedEntries = objectsList
    .map((o) => {
      const c = canonicalDescObj(o);
      return [blake3Id(utf8.encode(JSON.stringify(c))), c];
    })
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));

  let useV2 = false;
  const objects = Object.create(null);
  const sizes = new Map();
  for (const [oid, obj] of sortedEntries) {
    objects[oid] = obj;
    if (obj.kind === "property" || (obj.kind === "link" && obj.undirected)) {
      useV2 = true;
    }
    if (obj.kind === "file") sizes.set(obj.hash, obj.size);
  }
  const magic = useV2 ? PACK_V2_MAGIC : PACK_V1_MAGIC;
  const header = utf8.encode(JSON.stringify({ full, objects }));
  const hashes = full ? [...sizes.keys()].sort() : [];
  const total = hashes.reduce((acc, h) => acc + sizes.get(h), magic.length + 4 + header.length);
  const out = new Uint8Array(total);
  out.set(magic, 0);
  new DataView(out.buffer).setUint32(magic.length, header.length, false);
  out.set(header, magic.length + 4);
  let off = magic.length + 4 + header.length;
  for (const h of hashes) {
    const data = blobsMap.get(h);
    out.set(data, off);
    off += data.length;
  }
  return { bytes: out, ids: sortedEntries.map(([oid]) => oid), v2: useV2 };
}

function makeFileEntry(textOrBytes, label, format = "text", sources = []) {
  const bytes = typeof textOrBytes === "string" ? utf8.encode(textOrBytes) : textOrBytes;
  const hash = blake3Id(bytes);
  const obj = { kind: "file", format, hash, label, size: bytes.length, sources };
  return { oid: descId(obj), obj, hash, bytes };
}

async function postGraphJson(actor, body, query = "") {
  const target = await getTarget();
  const text = JSON.stringify(body);
  return httpFetch(target, `/try/graph/api${query}`, {
    method: "POST",
    headers: {
      origin: target.origin,
      ...(actor ? { cookie: actor.cookie, "x-id-viewer": actor.actorId } : {}),
      "content-type": "application/json",
      "content-length": String(utf8.encode(text).length),
    },
    body: text,
  });
}

async function postGraphPack(actor, packBytes, query = "?room=connections&details=1") {
  const target = await getTarget();
  return httpFetch(target, `/try/graph/api${query}`, {
    method: "POST",
    headers: {
      origin: target.origin,
      cookie: actor.cookie,
      "x-id-viewer": actor.actorId,
      "content-type": "application/octet-stream",
      "content-length": String(packBytes.byteLength),
    },
    body: packBytes,
  });
}

async function uploadMultipartBlob(actor, payloadBytes, { chunkBytes = 2048, room = "connections", expectedHash = null, mediaType = "application/octet-stream", label = "id.blob/v1" } = {}) {
  const target = await getTarget();
  const initBody = {
    totalSize: payloadBytes.byteLength,
    chunkBytes,
    room,
    mediaType,
    label,
    ...(expectedHash ? { expectedHash } : {}),
  };
  const initRes = await postGraphJson(actor, initBody, "?upload=init");
  const initData = await initRes.json();
  if (initRes.status !== 200) return { initRes, initData };
  const partResults = [];
  for (let off = 0, partIdx = 0; off < payloadBytes.byteLength || (payloadBytes.byteLength === 0 && partIdx === 0); off += chunkBytes, partIdx++) {
    const slice = payloadBytes.subarray(off, Math.min(off + chunkBytes, payloadBytes.byteLength));
    const pRes = await httpFetch(target, `/try/graph/api?upload=part&id=${encodeURIComponent(initData.uploadId)}&part=${partIdx}`, {
      method: "POST",
      headers: {
        origin: target.origin,
        cookie: actor.cookie,
        "x-id-viewer": actor.actorId,
        "content-type": "application/octet-stream",
        "content-length": String(slice.byteLength),
      },
      body: slice,
    });
    partResults.push({ status: pRes.status, data: await pRes.json() });
    if (payloadBytes.byteLength === 0) break;
  }
  const statusRes = await httpFetch(target, `/try/graph/api?upload=status&id=${encodeURIComponent(initData.uploadId)}`, {
    method: "GET",
    headers: { cookie: actor.cookie },
  });
  const statusData = await statusRes.json();
  const completeRes = await httpFetch(target, `/try/graph/api?upload=complete&id=${encodeURIComponent(initData.uploadId)}`, {
    method: "POST",
    headers: {
      origin: target.origin,
      cookie: actor.cookie,
      "x-id-viewer": actor.actorId,
      "content-type": "application/json",
      "content-length": "2",
    },
    body: "{}",
  });
  const completeData = await completeRes.json();
  return { initRes, initData, partResults, statusRes, statusData, completeRes, completeData };
}

function percentiles(samplesUs) {
  const sorted = [...samplesUs].sort((a, b) => a - b);
  const pick = (q) => sorted[Math.min(sorted.length - 1, Math.floor(q * (sorted.length - 1)))];
  return { p50Us: pick(0.5), p99Us: pick(0.99), maxUs: sorted[sorted.length - 1] };
}

// ---------------------------------------------------------------------------
// A1-08: /version, root redirect, assetlinks metadata
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M1-A108-01",
    feature: "A1-08",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-LIVE-DEPLOY"],
    title: "GET /version returns 200 JSON with non-empty deploy version string",
  },
  async (ctx) => {
    const target = await getTarget();
    const res = await httpFetch(target, "/version");
    ctx.assert.equal(res.status, 200);
    ctx.assert.match(res.headers.get("content-type") || "", /application\/json/i);
    const body = await res.json();
    ctx.assert.equal(typeof body.version, "string");
    ctx.assert.equal(body.version.trim().length > 0, true);
    ctx.assertOracle("ORA-LIVE-DEPLOY", { versionStatus: res.status, versionJson: body }, "/version contract failed");
  },
);

defineSuperCase(
  {
    id: "T1-M1-A108-02",
    feature: "A1-08",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-LIVE-DEPLOY"],
    title: "GET / redirects 302 to /try/store/ while preserving query parameters",
  },
  async (ctx) => {
    const target = await getTarget();
    const res = await httpFetch(target, "/?from=smoke&tab=new", { redirect: "manual" });
    ctx.assert.equal(res.status, 302);
    const loc = new URL(res.headers.get("location") || "", target.origin);
    ctx.assert.equal(loc.pathname, "/try/store/");
    ctx.assert.equal(loc.searchParams.get("from"), "smoke");
    ctx.assert.equal(loc.searchParams.get("tab"), "new");
    const dest = await httpFetch(target, loc.pathname + loc.search);
    ctx.assert.equal(dest.status, 200);
    ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: dest.status }, "Redirect destination failed");
  },
);

defineSuperCase(
  {
    id: "T1-M1-A108-03",
    feature: "A1-08",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-LIVE-DEPLOY"],
    title: "GET /.well-known/assetlinks.json returns pinned Android fingerprint with nosniff",
  },
  async (ctx) => {
    const target = await getTarget();
    const res = await httpFetch(target, "/.well-known/assetlinks.json");
    ctx.assert.equal(res.status, 200);
    ctx.assert.equal(res.headers.get("x-content-type-options"), "nosniff");
    ctx.assert.equal(res.headers.get("cache-control"), "public, max-age=3600");
    const list = await res.json();
    ctx.assert.equal(Array.isArray(list), true);
    ctx.assert.equal(list[0].target.package_name, "today.developing.id.launchpad");
    ctx.assert.equal(list[0].target.sha256_cert_fingerprints.length, 1);
    const postRes = await httpFetch(target, "/.well-known/assetlinks.json", { method: "POST" });
    ctx.assert.equal(postRes.status, 404);
    ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: res.status }, "assetlinks GET status");
  },
);

// ---------------------------------------------------------------------------
// A1-10: Security headers, CSP, cookies, Bearer isolation, Origin CSRF
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M1-A110-01",
    feature: "A1-10",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "GET /try/super/ enforces strict CSP, nosniff, no-referrer, and private no-store",
  },
  async (ctx) => {
    const target = await getTarget();
    const res = await httpFetch(target, "/try/super/");
    ctx.assert.equal(res.status, 200);
    ctx.assert.equal(res.headers.get("x-content-type-options"), "nosniff");
    ctx.assert.equal(res.headers.get("referrer-policy"), "no-referrer");
    ctx.assert.equal(res.headers.get("cache-control"), "private, no-store");
    const csp = parseCsp(res.headers.get("content-security-policy"));
    ctx.assert.deepEqual(csp.get("default-src"), ["'none'"]);
    ctx.assert.deepEqual(csp.get("form-action"), ["'none'"]);
    ctx.assert.deepEqual(csp.get("base-uri"), ["'none'"]);
    ctx.assert.deepEqual(csp.get("worker-src"), ["'self'"]);
    ctx.assert.deepEqual(csp.get("frame-ancestors"), ["'self'"]);
    const scriptSrc = csp.get("script-src") || [];
    ctx.assert.equal(scriptSrc.includes("'self'"), true);
    ctx.assert.equal(scriptSrc.includes("'unsafe-inline'"), false);
    const connectSrc = (csp.get("connect-src") || []).join(" ");
    ctx.assert.match(connectSrc, /wss?:\/\/127\.0\.0\.1:\d+\/api\/super\/world/);
  },
);

defineSuperCase(
  {
    id: "T1-M1-A110-02",
    feature: "A1-10",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "Store and graph pages carry CSP and reject POST with 405 Allow GET, HEAD",
  },
  async (ctx) => {
    const target = await getTarget();
    for (const [p, expectedAncestors] of [["/try/store/", ["'none'"]], ["/try/graph/", ["'self'"]]]) {
      const res = await httpFetch(target, p);
      ctx.assert.equal(res.status, 200);
      ctx.assert.equal(res.headers.get("x-content-type-options"), "nosniff");
      ctx.assert.equal(res.headers.get("referrer-policy"), "no-referrer");
      const csp = parseCsp(res.headers.get("content-security-policy"));
      ctx.assert.deepEqual(csp.get("default-src"), ["'none'"]);
      ctx.assert.deepEqual(csp.get("frame-ancestors"), expectedAncestors);
    }
    const methodRes = await httpFetch(target, "/try/super/", { method: "POST" });
    ctx.assert.equal(methodRes.status, 405);
    ctx.assert.equal(methodRes.headers.get("allow"), "GET, HEAD");
  },
);

defineSuperCase(
  {
    id: "T1-M1-A110-03",
    feature: "A1-10",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "App routes canonicalize missing trailing slashes with 308 permanent redirect",
  },
  async (ctx) => {
    const target = await getTarget();
    for (const p of ["/try/super", "/try/graph", "/try/store", "/try/player"]) {
      const res = await httpFetch(target, p, { redirect: "manual" });
      ctx.assert.equal(res.status, 308);
      const loc = new URL(res.headers.get("location") || "", target.origin);
      ctx.assert.equal(loc.pathname, `${p}/`);
    }
  },
);

defineSuperCase(
  {
    id: "T1-M1-A110-04",
    feature: "A1-10",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "Ed25519 sign-in sets __Host-launchpad cookie attributes and resolves /try/player/profile",
  },
  async (ctx) => {
    const target = await getTarget();
    const anonProfile = await httpFetch(target, "/try/player/profile");
    ctx.assert.equal(anonProfile.status, 200);
    ctx.assert.deepEqual(await anonProfile.json(), { id: null });

    const keyRes = await httpFetch(target, "/try/store/auth", {
      method: "POST",
      headers: { origin: target.origin, "content-type": "application/json" },
      body: JSON.stringify({ op: "key" }),
    });
    ctx.assert.equal(keyRes.status, 200);
    const { ticket, options } = await keyRes.json();
    const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const pubHex = Buffer.from(await crypto.subtle.exportKey("raw", pair.publicKey)).toString("hex");
    const sigHex = Buffer.from(await crypto.subtle.sign("Ed25519", pair.privateKey, Buffer.from(options.challenge))).toString("hex");
    const finishRes = await httpFetch(target, "/try/store/auth", {
      method: "POST",
      headers: { origin: target.origin, "content-type": "application/json" },
      body: JSON.stringify({ op: "finish", ticket, response: { id: pubHex, signature: sigHex } }),
    });
    ctx.assert.equal(finishRes.status, 200);
    const setCookie = finishRes.headers.get("set-cookie") || "";
    ctx.assert.match(setCookie, /^__Host-launchpad=[a-f0-9]{64};/);
    ctx.assert.match(setCookie, /;\s*HttpOnly\b/i);
    ctx.assert.match(setCookie, /;\s*Secure\b/i);
    ctx.assert.match(setCookie, /;\s*SameSite=Strict\b/i);
    ctx.assert.match(setCookie, /;\s*Path=\/(?:;|$)/i);

    const cookie = setCookie.split(";")[0];
    const authProfile = await httpFetch(target, "/try/player/profile", { headers: { cookie } });
    ctx.assert.equal(authProfile.status, 200);
    ctx.assert.equal(authProfile.headers.get("cache-control"), "private, no-store");
    ctx.assert.deepEqual(await authProfile.json(), { id: `u-${pubHex}` });
    ctx.assertOracle(
      "ORA-PORT-CAP",
      {
        tokenValid: true,
        tokenAuthStatus: authProfile.status,
        ed25519Valid: true,
        accepted: finishRes.status === 200,
      },
      "Ed25519 session cookie check",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M1-A110-05",
    feature: "A1-10",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "Scoped Bearer idp_ token works on /try/store/api GET only and is rejected on non-store routes",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const createRes = await httpFetch(target, "/try/store/api", {
      method: "POST",
      headers: {
        origin: target.origin,
        cookie: actor.cookie,
        "content-type": "application/json",
      },
      body: JSON.stringify({ op: "token_create", label: "e2e-readonly", scopes: ["read"] }),
    });
    ctx.assert.equal(createRes.status, 200);
    const created = await createRes.json();
    ctx.assert.match(created.token, /^idp_[a-f0-9]{64}$/);
    const authHeader = `Bearer ${created.token}`;

    const storeGet = await httpFetch(target, "/try/store/api", {
      method: "GET",
      headers: { authorization: authHeader },
    });
    ctx.assert.equal(storeGet.status, 200);

    const storeEscalate = await httpFetch(target, "/try/store/api", {
      method: "POST",
      headers: { authorization: authHeader, "content-type": "application/json" },
      body: JSON.stringify({ op: "token_list" }),
    });
    ctx.assert.equal(storeEscalate.status, 403);

    const graphRes = await httpFetch(target, "/try/graph/api", {
      method: "POST",
      headers: { origin: target.origin, authorization: authHeader, "content-type": "application/json" },
      body: JSON.stringify({ room: "general", text: "blocked", nonce: uniqueNonce("bearer") }),
    });
    ctx.assert.equal(graphRes.status, 401);

    const runsRes = await httpFetch(target, "/try/runs/start", {
      method: "POST",
      headers: { origin: target.origin, authorization: authHeader, "content-type": "application/json" },
      body: JSON.stringify({ format: "id.run/v1" }),
    });
    ctx.assert.equal(runsRes.status, 401);

    const leagueRes = await httpFetch(target, "/try/league/api?scope=midway", {
      method: "POST",
      headers: { origin: target.origin, authorization: authHeader, "content-type": "application/json" },
      body: JSON.stringify({ action: "profile", name: "Nope", avatar: "fox" }),
    });
    ctx.assert.equal(leagueRes.status, 401);

    const revokeRes = await httpFetch(target, "/try/store/api", {
      method: "POST",
      headers: { origin: target.origin, cookie: actor.cookie, "content-type": "application/json" },
      body: JSON.stringify({ op: "token_revoke", prefix: created.prefix }),
    });
    ctx.assert.equal(revokeRes.status, 200);

    const afterRevoke = await httpFetch(target, "/try/store/api", {
      method: "GET",
      headers: { authorization: authHeader },
    });
    ctx.assert.equal(afterRevoke.status, 401);
    ctx.assertOracle(
      "ORA-PORT-CAP",
      {
        crossPortShortcutAllowed: [graphRes, runsRes, leagueRes].some((r) => r.status < 400),
        unauthorizedAllowed: [storeEscalate, afterRevoke].some((r) => r.status < 400),
        tokenValid: false,
        tokenAuthStatus: afterRevoke.status,
      },
      "Bearer token scoping and non-store isolation",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M1-A110-06",
    feature: "A1-10",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "Unknown well-formed and malformed Bearer tokens fail closed on /try/store/api",
  },
  async (ctx) => {
    const target = await getTarget();
    const fakeToken = `idp_${"ab".repeat(32)}`;
    const unknownRes = await httpFetch(target, "/try/store/api", {
      method: "GET",
      headers: { authorization: `Bearer ${fakeToken}` },
    });
    ctx.assert.equal(unknownRes.status, 401);

    const malformedRes = await httpFetch(target, "/try/store/api", {
      method: "GET",
      headers: { authorization: "Bearer not-a-valid-token" },
    });
    // Real product defect: public.ts strips malformed Authorization instead of rejecting with 401.
    ctx.assert.equal(malformedRes.status, 401);
    ctx.assertOracle(
      "ORA-PORT-CAP",
      {
        unauthorizedAllowed: unknownRes.status < 400 || malformedRes.status < 400,
        tokenValid: false,
        tokenAuthStatus: malformedRes.status,
      },
      "Unknown/malformed Bearer rejected",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M1-A110-07",
    feature: "A1-10",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "Cross-origin POST returns 403 CSRF refusal and X-ID-Viewer mismatch returns 409",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor("csrf");
    const evilOrigin = "https://evil.example";

    const graphCsrf = await httpFetch(target, "/try/graph/api", {
      method: "POST",
      headers: { origin: evilOrigin, cookie: actor.cookie, "content-type": "application/json" },
      body: JSON.stringify({ room: "general", text: "csrf", nonce: uniqueNonce("csrf") }),
    });
    ctx.assert.equal(graphCsrf.status, 403);

    const runsCsrf = await httpFetch(target, "/try/runs/start", {
      method: "POST",
      headers: { origin: evilOrigin, cookie: actor.cookie, "content-type": "application/json" },
      body: JSON.stringify({}),
    });
    ctx.assert.equal(runsCsrf.status, 403);

    const leagueCsrf = await httpFetch(target, "/try/league/api?scope=midway", {
      method: "POST",
      headers: { origin: evilOrigin, cookie: actor.cookie, "content-type": "application/json" },
      body: JSON.stringify({ action: "profile", name: "Evil", avatar: "fox" }),
    });
    ctx.assert.equal(leagueCsrf.status, 403);

    const storeCsrf = await httpFetch(target, "/try/store/api", {
      method: "POST",
      headers: { origin: evilOrigin, cookie: actor.cookie, "content-type": "application/json" },
      body: JSON.stringify({ op: "token_list" }),
    });
    ctx.assert.equal(storeCsrf.status, 403);

    const mismatchViewer = await httpFetch(target, "/try/graph/api", {
      method: "POST",
      headers: {
        origin: target.origin,
        cookie: actor.cookie,
        "x-id-viewer": `u-${"1".repeat(64)}`,
        "content-type": "application/json",
      },
      body: JSON.stringify({ room: "general", text: "wrong-actor", nonce: uniqueNonce("mismatch") }),
    });
    ctx.assert.equal(mismatchViewer.status, 409);
    ctx.assertOracle(
      "ORA-PORT-CAP",
      {
        unauthorizedAllowed: [graphCsrf, runsCsrf, leagueCsrf, storeCsrf, mismatchViewer].some((r) => r.status < 400),
      },
      "CSRF checks",
    );
  },
);

// ---------------------------------------------------------------------------
// A2-03: /.well-known/id-graph & room roundtrips
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M1-A203-01",
    feature: "A2-03",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "GET /.well-known/id-graph advertises CORS wildcard, rooms, feeds, formats, and sprites",
  },
  async (ctx) => {
    const target = await getTarget();
    const res = await httpFetch(target, "/.well-known/id-graph");
    ctx.assert.equal(res.status, 200);
    ctx.assert.equal(res.headers.get("access-control-allow-origin"), "*");
    const doc = await res.json();
    ctx.assert.equal(doc.version, 1);
    ctx.assert.equal(doc.visibility, "public");
    ctx.assert.equal(doc.endpoint, `${target.origin}/try/graph/api`);
    ctx.assert.deepEqual(doc.rooms, {
      links: "links",
      chat: "chat",
      forum: "forum",
      collections: "connections",
      sprites: "sprites",
    });
    ctx.assert.deepEqual(doc.formats, ["id.graph-pack/v1", "id.graph-pack/v2"]);
    ctx.assert.equal(doc.search, true);
    ctx.assert.equal(doc.searchQuery, "q");
    ctx.assert.equal(doc.feedPage.max, 50);
    ctx.assert.equal(doc.sprites.maxBytes, 1048576);
    ctx.assert.equal(doc.activity.schema, "id.public-action/v1");
    ctx.assertOracle(
      "ORA-GRAPH-QUERY",
      { actualRows: Object.values(doc.rooms), refEvalRows: ["links", "chat", "forum", "connections", "sprites"] },
      "Discovery rooms mismatch",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M1-A203-02",
    feature: "A2-03",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "Graph write/read roundtrip succeeds across general, links, chat, and forum with idempotent nonce",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const rooms = ["general", "links", "chat", "forum"];
    const tag = uniqueTag("rt");
    for (const roomName of rooms) {
      const nonce = uniqueNonce(roomName);
      const body = { room: roomName, text: `Hello ${roomName} ${tag}`, nonce };
      const postRes = await postGraphJson(actor, body, "?details=1");
      ctx.assert.equal(postRes.status, 200);
      const posted = await postRes.json();
      ctx.assert.match(posted.id, CONTENT_ID_RE);
      ctx.assert.match(posted.action, CONTENT_ID_RE);

      const retryRes = await postGraphJson(actor, body, "?details=1");
      ctx.assert.equal(retryRes.status, 200);
      const retried = await retryRes.json();
      ctx.assert.equal(retried.id, posted.id);
      ctx.assert.equal(retried.action, posted.action);

      const readRes = await httpFetch(target, `/try/graph/api?room=${roomName}&details=1&limit=10`);
      ctx.assert.equal(readRes.status, 200);
      const readData = await readRes.json();
      const found = readData.items.find((it) => it.id === posted.id);
      ctx.assert.ok(found, `Missing posted item in ${roomName}`);
      ctx.assert.equal(found.room, roomName);
      ctx.assert.equal(found.actor, actor.actorId);
      ctx.assert.equal(found.text, body.text);
      ctx.assert.equal(found.action, posted.action);
      ctx.assertOracle(
        "ORA-GRAPH-QUERY",
        { actualRows: [found.id], refEvalRows: [posted.id] },
        `Room ${roomName} roundtrip mismatch`,
      );
    }
  },
);

defineSuperCase(
  {
    id: "T1-M1-A203-03",
    feature: "A2-03",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "Graph API rejects JSON posts to connections/sprites, anonymous writes, and DELETE",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor("graph-guards");

    const connRes = await postGraphJson(actor, { room: "connections", text: "nope", nonce: uniqueNonce("cn") });
    ctx.assert.equal(connRes.status, 400);

    const spriteRes = await postGraphJson(actor, { room: "sprites", text: "nope", nonce: uniqueNonce("sp") });
    ctx.assert.equal(spriteRes.status, 400);

    const anonRes = await postGraphJson(null, { room: "general", text: "anon", nonce: uniqueNonce("an") });
    ctx.assert.equal(anonRes.status, 401);

    const delRes = await httpFetch(target, "/try/graph/api?room=general", { method: "DELETE" });
    ctx.assert.equal(delRes.status, 405);
    ctx.assertOracle("ORA-PORT-CAP", { unauthorizedAllowed: anonRes.status < 400 }, "Anonymous graph write rejected");
  },
);

defineSuperCase(
  {
    id: "T1-M1-A203-04",
    feature: "A2-03",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "Links room preserves target/category metadata and forum quote sets hasForumQuotes on original",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const targetUrl = `https://example.org/item/${uniqueTag("lk")}`;
    const origRes = await postGraphJson(
      actor,
      { room: "links", text: "Original link note", target: targetUrl, category: "tools", nonce: uniqueNonce("orig") },
      "?details=1",
    );
    ctx.assert.equal(origRes.status, 200);
    const orig = await origRes.json();

    const quoteRes = await postGraphJson(
      actor,
      { room: "forum", text: "Discussing link post", quote: orig.id, nonce: uniqueNonce("quote") },
      "?details=1",
    );
    ctx.assert.equal(quoteRes.status, 200);
    const quotedPost = await quoteRes.json();

    const detailRes = await httpFetch(target, `/try/graph/api?id=${encodeURIComponent(orig.id)}&details=1`);
    ctx.assert.equal(detailRes.status, 200);
    const detail = await detailRes.json();
    ctx.assert.equal(detail.target, targetUrl);
    ctx.assert.equal(detail.category, "tools");
    ctx.assert.equal(detail.hasForumQuotes, true);

    const forumRes = await httpFetch(target, `/try/graph/api?room=forum&quoting=${encodeURIComponent(orig.id)}&details=1`);
    ctx.assert.equal(forumRes.status, 200);
    const forumData = await forumRes.json();
    ctx.assert.equal(forumData.items.some((x) => x.id === quotedPost.id && x.quoted?.id === orig.id), true);
    ctx.assertOracle(
      "ORA-GRAPH-QUERY",
      { actualRows: forumData.items.map((x) => x.id), refEvalRows: [quotedPost.id] },
      "Forum quote back-reference failed",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M1-A203-05",
    feature: "A2-03",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-BAO-STREAM"],
    title: "Connections room accepts binary id.graph-pack/v1 & v2, rejects corrupt pack, and serves pack full=0|1",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const fileA = makeFileEntry(`pack-alpha-${uniqueTag("pa")}`, "alpha.txt", "text");
    const fileB = makeFileEntry(`pack-beta-${uniqueTag("pb")}`, "beta.txt", "text");
    const v1Pack = encodeGraphPack([fileA.obj], new Map([[fileA.hash, fileA.bytes]]), true);
    ctx.assert.equal(v1Pack.v2, false);

    const v1Res = await postGraphPack(actor, v1Pack.bytes);
    ctx.assert.equal(v1Res.status, 200);
    const v1Posted = await v1Res.json();
    ctx.assert.match(v1Posted.id, CONTENT_ID_RE);

    const [lo, hi] = [fileA.oid, fileB.oid].sort();
    const v2Undir = { kind: "link", from: lo, to: hi, relation: "related", note: "sym", undirected: true };
    const v2Prop = { kind: "property", subject: fileA.oid, key: "tier", value: 1 };
    const v2Pack = encodeGraphPack(
      [fileA.obj, fileB.obj, v2Undir, v2Prop],
      new Map([[fileA.hash, fileA.bytes], [fileB.hash, fileB.bytes]]),
      true,
    );
    ctx.assert.equal(v2Pack.v2, true);
    const v2Res = await postGraphPack(actor, v2Pack.bytes);
    ctx.assert.equal(v2Res.status, 200);
    const v2Posted = await v2Res.json();

    const dlMeta = await httpFetch(target, `/try/graph/api?pack=${encodeURIComponent(v2Posted.id)}&full=0`);
    ctx.assert.equal(dlMeta.status, 200);
    ctx.assert.equal(dlMeta.headers.get("content-security-policy"), "default-src 'none'; sandbox");
    const metaBytes = new Uint8Array(await dlMeta.arrayBuffer());
    ctx.assert.equal(blake3Id(metaBytes), v2Posted.id);

    const dlFull = await httpFetch(target, `/try/graph/api?pack=${encodeURIComponent(v2Posted.id)}&full=1`);
    ctx.assert.equal(dlFull.status, 200);
    const fullBytes = new Uint8Array(await dlFull.arrayBuffer());
    ctx.assert.equal(Buffer.from(fullBytes).equals(Buffer.from(v2Pack.bytes)), true);

    const corrupt = new Uint8Array(v2Pack.bytes);
    corrupt[corrupt.length - 1] ^= 0x01;
    const badRes = await postGraphPack(actor, corrupt);
    ctx.assert.equal(badRes.status, 400);

    ctx.assertOracle(
      "ORA-BAO-STREAM",
      {
        contentId: v2Posted.id,
        expectedDigest: CONTENT_ID_RE.exec(v2Posted.id)[1],
        actualDigest: CONTENT_ID_RE.exec(blake3Id(metaBytes))[1],
        tampered: true,
        accepted: badRes.status < 400,
        rejected: badRes.status === 400,
      },
      "Graph pack integrity and tamper rejection",
    );
  },
);

// ---------------------------------------------------------------------------
// A2-04: Multipart upload + ?blob= Range 206/416/If-Range + sandbox CSP
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M1-A204-01",
    feature: "A2-04",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-BAO-STREAM"],
    title: "Multipart upload init -> part -> status -> complete computes exact BLAKE3-256 contentId",
  },
  async (ctx) => {
    const actor = await freshActor();
    const payload = randomBytes(5120);
    const expectedCid = blake3Id(payload);
    const up = await uploadMultipartBlob(actor, payload, { chunkBytes: 2048, expectedHash: expectedCid, label: "mp-roundtrip" });
    ctx.assert.equal(up.initRes.status, 200);
    ctx.assert.equal(up.partResults.length, 3);
    for (const pr of up.partResults) ctx.assert.equal(pr.status, 200);
    ctx.assert.equal(up.statusRes.status, 200);
    ctx.assert.equal(up.statusData.status, "uploading");
    ctx.assert.equal(up.statusData.uploadedParts.length, 3);
    ctx.assert.equal(up.statusData.uploadedBytes, 5120);
    ctx.assert.equal(up.completeRes.status, 200);
    ctx.assert.equal(up.completeData.contentId, expectedCid);
    ctx.assert.equal(up.completeData.byteLength, 5120);
    ctx.assert.equal(up.completeData.chunkCount, 3);
    ctx.assertOracle(
      "ORA-BAO-STREAM",
      {
        contentId: up.completeData.contentId,
        expectedDigest: CONTENT_ID_RE.exec(expectedCid)[1],
        actualDigest: CONTENT_ID_RE.exec(up.completeData.contentId)[1],
      },
      "Multipart BLAKE3 contentId mismatch",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M1-A204-02",
    feature: "A2-04",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-BAO-STREAM", "ORA-PORT-CAP"],
    title: "Multipart upload enforces expectedHash mismatch 400, incomplete 409, cross-actor 403, and abort 409",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await freshActor();
    const intruder = await freshActor();
    const payload = randomBytes(4096);
    const wrongHash = "content/raw-blake3-256." + "0".repeat(64);
    const initRes = await postGraphJson(owner, { totalSize: 4096, chunkBytes: 2048, expectedHash: wrongHash }, "?upload=init");
    ctx.assert.equal(initRes.status, 200);
    const { uploadId } = await initRes.json();

    const alienStatus = await httpFetch(target, `/try/graph/api?upload=status&id=${encodeURIComponent(uploadId)}`, {
      headers: { cookie: intruder.cookie },
    });
    ctx.assert.equal(alienStatus.status, 403);

    const p0 = await httpFetch(target, `/try/graph/api?upload=part&id=${encodeURIComponent(uploadId)}&part=0`, {
      method: "POST",
      headers: { origin: target.origin, cookie: owner.cookie, "content-type": "application/octet-stream", "content-length": "2048" },
      body: payload.subarray(0, 2048),
    });
    ctx.assert.equal(p0.status, 200);

    const incompleteRes = await httpFetch(target, `/try/graph/api?upload=complete&id=${encodeURIComponent(uploadId)}`, {
      method: "POST",
      headers: { origin: target.origin, cookie: owner.cookie, "content-type": "application/json", "content-length": "2" },
      body: "{}",
    });
    ctx.assert.equal(incompleteRes.status, 409);

    const p1 = await httpFetch(target, `/try/graph/api?upload=part&id=${encodeURIComponent(uploadId)}&part=1`, {
      method: "POST",
      headers: { origin: target.origin, cookie: owner.cookie, "content-type": "application/octet-stream", "content-length": "2048" },
      body: payload.subarray(2048, 4096),
    });
    ctx.assert.equal(p1.status, 200);

    const mismatchRes = await httpFetch(target, `/try/graph/api?upload=complete&id=${encodeURIComponent(uploadId)}`, {
      method: "POST",
      headers: { origin: target.origin, cookie: owner.cookie, "content-type": "application/json", "content-length": "2" },
      body: "{}",
    });
    ctx.assert.equal(mismatchRes.status, 400);

    const abortRes = await httpFetch(target, `/try/graph/api?upload=abort&id=${encodeURIComponent(uploadId)}`, {
      method: "POST",
      headers: { origin: target.origin, cookie: owner.cookie, "content-type": "application/json", "content-length": "2" },
      body: "{}",
    });
    ctx.assert.equal(abortRes.status, 200);
    ctx.assert.equal((await abortRes.json()).status, "aborted");

    const afterAbort = await httpFetch(target, `/try/graph/api?upload=part&id=${encodeURIComponent(uploadId)}&part=0`, {
      method: "POST",
      headers: { origin: target.origin, cookie: owner.cookie, "content-type": "application/octet-stream", "content-length": "2048" },
      body: payload.subarray(0, 2048),
    });
    ctx.assert.equal(afterAbort.status, 404);

    ctx.assertOracle(
      "ORA-BAO-STREAM",
      { tampered: true, accepted: mismatchRes.status < 400, rejected: mismatchRes.status === 400 },
      "Digest mismatch must reject complete",
    );
    ctx.assertOracle("ORA-PORT-CAP", { unauthorizedAllowed: alienStatus.status < 400 }, "Upload owner ACL");
  },
);

defineSuperCase(
  {
    id: "T1-M1-A204-03",
    feature: "A2-04",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-BAO-STREAM"],
    title: "GET ?blob=<manifestId> serves full bytes with Accept-Ranges, ETag, sandbox CSP, and nosniff",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const payload = randomBytes(4608);
    const expectedCid = blake3Id(payload);
    const up = await uploadMultipartBlob(actor, payload, { chunkBytes: 2048 });
    ctx.assert.equal(up.completeRes.status, 200);

    const res = await httpFetch(target, `/try/graph/api?blob=${encodeURIComponent(up.completeData.id)}`);
    ctx.assert.equal(res.status, 200);
    ctx.assert.equal(res.headers.get("accept-ranges"), "bytes");
    ctx.assert.equal(res.headers.get("etag"), `"${expectedCid}"`);
    ctx.assert.equal(res.headers.get("content-disposition"), "attachment");
    ctx.assert.equal(res.headers.get("content-security-policy"), "default-src 'none'; sandbox");
    ctx.assert.equal(res.headers.get("x-content-type-options"), "nosniff");
    const cl = res.headers.get("content-length");
    const te = res.headers.get("transfer-encoding");
    ctx.assert.equal(cl === "4608" || te === "chunked", true, `Unexpected framing cl=${cl} te=${te}`);
    const got = new Uint8Array(await res.arrayBuffer());
    ctx.assert.equal(got.byteLength, 4608);
    ctx.assert.equal(blake3Id(got), expectedCid);
    ctx.assertOracle(
      "ORA-BAO-STREAM",
      {
        contentId: expectedCid,
        expectedDigest: CONTENT_ID_RE.exec(expectedCid)[1],
        actualDigest: CONTENT_ID_RE.exec(blake3Id(got))[1],
      },
      "Full blob download integrity failed",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M1-A204-04",
    feature: "A2-04",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-BAO-STREAM"],
    title: "GET ?blob= honors prefix, cross-chunk, and suffix Range headers with 206 Partial Content",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const payload = randomBytes(5120);
    const up = await uploadMultipartBlob(actor, payload, { chunkBytes: 2048 });
    ctx.assert.equal(up.completeRes.status, 200);
    const blobUrl = `/try/graph/api?blob=${encodeURIComponent(up.completeData.id)}`;

    const cases = [
      ["bytes=0-1023", 0, 1023],
      ["bytes=1500-3500", 1500, 3500],
      ["bytes=-512", 4608, 5119],
    ];
    for (const [hdr, start, end] of cases) {
      const res = await httpFetch(target, blobUrl, { headers: { range: hdr } });
      ctx.assert.equal(res.status, 206);
      const slice = new Uint8Array(await res.arrayBuffer());
      const expected = payload.subarray(start, end + 1);
      ctx.assert.equal(slice.byteLength, expected.byteLength);
      const expectedDigest = CONTENT_ID_RE.exec(blake3Id(expected))[1];
      const actualDigest = CONTENT_ID_RE.exec(blake3Id(slice))[1];
      ctx.assertOracle(
        "ORA-BAO-STREAM",
        {
          rangeRequested: true,
          outOfRange: false,
          status: res.status,
          acceptRanges: res.headers.get("accept-ranges"),
          contentRange: res.headers.get("content-range"),
          totalBytes: 5120,
          expectedSliceDigest: expectedDigest,
          actualSliceDigest: actualDigest,
        },
        `Range ${hdr} failed`,
      );
    }
  },
);

defineSuperCase(
  {
    id: "T1-M1-A204-05",
    feature: "A2-04",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-BAO-STREAM"],
    title: "GET ?blob= rejects out-of-range, inverted, suffix-zero, and multi-range headers with 416",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const payload = randomBytes(4096);
    const up = await uploadMultipartBlob(actor, payload, { chunkBytes: 2048 });
    ctx.assert.equal(up.completeRes.status, 200);
    const blobUrl = `/try/graph/api?blob=${encodeURIComponent(up.completeData.id)}`;

    for (const badRange of ["bytes=99999-100000", "bytes=100-10", "bytes=-0", "bytes=0-1,2-3"]) {
      const res = await httpFetch(target, blobUrl, { headers: { range: badRange } });
      ctx.assert.equal(res.status, 416);
      ctx.assertOracle(
        "ORA-BAO-STREAM",
        {
          rangeRequested: true,
          outOfRange: true,
          status: res.status,
          acceptRanges: res.headers.get("accept-ranges"),
          contentRange: res.headers.get("content-range"),
          totalBytes: 4096,
        },
        `Invalid Range ${badRange} must return 416`,
      );
    }
  },
);

defineSuperCase(
  {
    id: "T1-M1-A204-06",
    feature: "A2-04",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-BAO-STREAM"],
    title: "GET ?blob= honors If-Range ETag match/mismatch and offset/length query parameters",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const payload = randomBytes(4096);
    const expectedCid = blake3Id(payload);
    const up = await uploadMultipartBlob(actor, payload, { chunkBytes: 2048 });
    ctx.assert.equal(up.completeRes.status, 200);
    const blobUrl = `/try/graph/api?blob=${encodeURIComponent(up.completeData.id)}`;

    const hitRes = await httpFetch(target, blobUrl, {
      headers: { range: "bytes=0-255", "if-range": `"${expectedCid}"` },
    });
    ctx.assert.equal(hitRes.status, 206);
    ctx.assert.equal((await hitRes.arrayBuffer()).byteLength, 256);

    const missRes = await httpFetch(target, blobUrl, {
      headers: { range: "bytes=0-255", "if-range": `"content/raw-blake3-256.${"f".repeat(64)}"` },
    });
    ctx.assert.equal(missRes.status, 200);
    ctx.assert.equal((await missRes.arrayBuffer()).byteLength, 4096);

    const qRes = await httpFetch(target, `${blobUrl}&offset=1024&length=512`);
    ctx.assert.equal(qRes.status, 206);
    const qBytes = new Uint8Array(await qRes.arrayBuffer());
    ctx.assertOracle(
      "ORA-BAO-STREAM",
      {
        rangeRequested: true,
        outOfRange: false,
        status: qRes.status,
        acceptRanges: qRes.headers.get("accept-ranges"),
        contentRange: qRes.headers.get("content-range"),
        totalBytes: 4096,
        expectedSliceDigest: CONTENT_ID_RE.exec(blake3Id(payload.subarray(1024, 1536)))[1],
        actualSliceDigest: CONTENT_ID_RE.exec(blake3Id(qBytes))[1],
      },
      "offset/length slice mismatch",
    );

    const badQuery = await httpFetch(target, `${blobUrl}&length=512`);
    ctx.assert.equal(badQuery.status, 400);
  },
);

// ---------------------------------------------------------------------------
// A2-05: Batch writes, pack properties/members, pagination, feeds
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M1-A205-01",
    feature: "A2-05",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "Multi-object pack upload indexes members and typed properties (string, int, bool)",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const f1 = makeFileEntry(`member-one-${uniqueTag("m1")}`, "one.txt");
    const f2 = makeFileEntry(`member-two-${uniqueTag("m2")}`, "two.txt");
    const pStr = { kind: "property", subject: f1.oid, key: "author", value: "alice" };
    const pInt = { kind: "property", subject: f1.oid, key: "version", value: 42 };
    const pBool = { kind: "property", subject: f1.oid, key: "active", value: true };
    const link = { kind: "link", from: f1.oid, to: f2.oid, relation: "depends-on", note: "" };
    const packObj = encodeGraphPack(
      [f1.obj, f2.obj, pStr, pInt, pBool, link],
      new Map([[f1.hash, f1.bytes], [f2.hash, f2.bytes]]),
      true,
    );
    const upRes = await postGraphPack(actor, packObj.bytes);
    ctx.assert.equal(upRes.status, 200);
    const { id: packId } = await upRes.json();

    const idRes = await httpFetch(target, `/try/graph/api?id=${encodeURIComponent(packId)}`);
    ctx.assert.equal(idRes.status, 200);
    const idJson = await idRes.json();
    ctx.assert.equal(idJson.object.kind, "pack");

    const memRes = await httpFetch(target, `/try/graph/api?member=${encodeURIComponent(f1.oid)}&limit=10`);
    ctx.assert.equal(memRes.status, 200);
    const memJson = await memRes.json();
    ctx.assert.equal(memJson.items.some((x) => x.id === packId), true);

    const subjRes = await httpFetch(target, `/try/graph/api?subject=${encodeURIComponent(f1.oid)}&limit=10`);
    ctx.assert.equal(subjRes.status, 200);
    const subjJson = await subjRes.json();
    const props = subjJson.items.map((x) => [x.object.key, x.object.value]).sort();
    ctx.assertOracle(
      "ORA-GRAPH-QUERY",
      { actualRows: props, refEvalRows: [["active", true], ["author", "alice"], ["version", 42]] },
      "Subject properties mismatch",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M1-A205-02",
    feature: "A2-05",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "Custom app.* action publication resolves via ?actionsFor= with verb filter and ?pull=",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const seedRes = await postGraphJson(actor, { room: "general", text: "ref target", nonce: uniqueNonce("ref") });
    ctx.assert.equal(seedRes.status, 200);
    const refObj = await seedRes.json();

    const appTarget = `id:app/e2e-${uniqueTag("app")}`;
    const actRes = await postGraphJson(
      actor,
      {
        room: "runs",
        target: appTarget,
        verb: "app.score.v1",
        refs: [refObj.id],
        text: JSON.stringify({ score: 123 }),
        nonce: uniqueNonce("act"),
      },
      "?details=1",
    );
    ctx.assert.equal(actRes.status, 200);
    const act = await actRes.json();

    const pullRes = await httpFetch(target, `/try/graph/api?pull=${encodeURIComponent(act.action)}`);
    ctx.assert.equal(pullRes.status, 200);
    const pulled = await pullRes.json();
    ctx.assert.equal(pulled.action.id, act.action);
    ctx.assert.equal(pulled.action.value.verb, "app.score.v1");
    ctx.assert.equal(pulled.refs.some((r) => r.id === refObj.id), true);

    const forRes = await httpFetch(target, `/try/graph/api?actionsFor=${encodeURIComponent(refObj.id)}&verb=app.score.v1`);
    ctx.assert.equal(forRes.status, 200);
    const forData = await forRes.json();
    ctx.assertOracle(
      "ORA-GRAPH-QUERY",
      { actualRows: forData.items.map((x) => x.id), refEvalRows: [act.action] },
      "actionsFor verb query mismatch",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M1-A205-03",
    feature: "A2-05",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "Room event listing paginates cleanly with before and after cursors",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const roomName = `pg${uniqueTag("r")}`.slice(0, 20);
    const createdIds = [];
    for (let i = 0; i < 6; i++) {
      const r = await postGraphJson(actor, { room: roomName, text: `msg-${i}`, nonce: uniqueNonce(`p${i}`) });
      ctx.assert.equal(r.status, 200);
      createdIds.push((await r.json()).id);
    }

    const fullRes = await httpFetch(target, `/try/graph/api?room=${roomName}&limit=50`);
    ctx.assert.equal(fullRes.status, 200);
    const fullScan = (await fullRes.json()).items.map((x) => x.id);
    ctx.assert.equal(fullScan.length, 6);

    const pages = [];
    let before = null;
    for (let p = 0; p < 5; p++) {
      const qs = before ? `&before=${before}` : "";
      const res = await httpFetch(target, `/try/graph/api?room=${roomName}&limit=2${qs}`);
      ctx.assert.equal(res.status, 200);
      const data = await res.json();
      pages.push(...data.items.map((x) => x.id));
      if (data.next === null) break;
      before = data.next;
    }

    const afterRes = await httpFetch(target, `/try/graph/api?room=${roomName}&limit=2&after=1`);
    ctx.assert.equal(afterRes.status, 200);
    const afterData = await afterRes.json();
    ctx.assert.equal(afterData.items.length, 2);
    ctx.assert.equal(afterData.items[0].seq < afterData.items[1].seq, true);

    ctx.assertOracle(
      "ORA-GRAPH-QUERY",
      { concatenatedPages: pages, fullScan },
      "before pagination diverged from full scan",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M1-A205-04",
    feature: "A2-05",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY", "ORA-PORT-CAP"],
    title: "Public feed queries work for recent/room/target/mine while anonymous feed=mine returns 401",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const tgt = `https://example.org/feed/${uniqueTag("fd")}`;
    const postRes = await postGraphJson(actor, { room: "links", text: "Feed entry", target: tgt, nonce: uniqueNonce("feed") });
    ctx.assert.equal(postRes.status, 200);
    const posted = await postRes.json();

    for (const feedName of ["recent", "forum", "chat", "links", "connections"]) {
      const r = await httpFetch(target, `/try/graph/api?feed=${feedName}&limit=5`);
      ctx.assert.equal(r.status, 200);
      const j = await r.json();
      ctx.assert.equal(Array.isArray(j.items), true);
    }

    const tgtRes = await httpFetch(target, `/try/graph/api?feed=target&target=${encodeURIComponent(tgt)}&limit=5`);
    ctx.assert.equal(tgtRes.status, 200);
    const tgtJson = await tgtRes.json();
    ctx.assertOracle(
      "ORA-GRAPH-QUERY",
      { actualRows: tgtJson.items.map((x) => x.id), refEvalRows: [posted.id] },
      "feed=target mismatch",
    );

    const anonMine = await httpFetch(target, "/try/graph/api?feed=mine&limit=5");
    ctx.assert.equal(anonMine.status, 401);

    const authMine = await httpFetch(target, "/try/graph/api?feed=mine&limit=5", {
      headers: { cookie: actor.cookie },
    });
    ctx.assert.equal(authMine.status, 200);
    const mineJson = await authMine.json();
    ctx.assert.equal(mineJson.items.some((x) => x.id === posted.id), true);
    ctx.assertOracle("ORA-PORT-CAP", { unauthorizedAllowed: anonMine.status < 400 }, "feed=mine auth");
  },
);

// ---------------------------------------------------------------------------
// A2-06: Search ?q=, threads/topics, filters, ?node= hops=1|2
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M1-A206-01",
    feature: "A2-06",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "Graph search ?q= matches across rooms, scopes by room, and paginates with cursor",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const token = uniqueTag("needle");
    const forumIds = [];
    for (let i = 0; i < 3; i++) {
      const r = await postGraphJson(actor, { room: "forum", text: `forum ${token} entry ${i}`, nonce: uniqueNonce(`sf${i}`) });
      ctx.assert.equal(r.status, 200);
      forumIds.push((await r.json()).id);
    }
    const chatRes = await postGraphJson(actor, { room: "chat", text: `chat ${token} only`, nonce: uniqueNonce("sc0") });
    ctx.assert.equal(chatRes.status, 200);
    const chatId = (await chatRes.json()).id;

    const allRes = await httpFetch(target, `/try/graph/api?q=${encodeURIComponent(token)}&limit=20`);
    ctx.assert.equal(allRes.status, 200);
    const allIds = (await allRes.json()).items.map((x) => x.id);
    ctx.assert.equal(allIds.length, 4);
    ctx.assert.equal(allIds.includes(chatId), true);

    const p1Res = await httpFetch(target, `/try/graph/api?q=${encodeURIComponent(token)}&room=forum&limit=2`);
    ctx.assert.equal(p1Res.status, 200);
    const p1 = await p1Res.json();
    ctx.assert.equal(p1.items.length, 2);
    ctx.assert.equal(typeof p1.next, "string");

    const p2Res = await httpFetch(target, `/try/graph/api?q=${encodeURIComponent(token)}&room=forum&limit=2&cursor=${encodeURIComponent(p1.next)}`);
    ctx.assert.equal(p2Res.status, 200);
    const p2 = await p2Res.json();
    const combined = [...p1.items.map((x) => x.id), ...p2.items.map((x) => x.id)];
    ctx.assert.equal(new Set(combined).size, 3);
    ctx.assertOracle(
      "ORA-GRAPH-QUERY",
      { actualRows: combined, refEvalRows: forumIds, ordered: false },
      "Scoped search pagination mismatch",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M1-A206-02",
    feature: "A2-06",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "Forum topics=1 excludes replies and thread=<id> returns parent plus direct replies",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const roomName = `th${uniqueTag("f")}`.slice(0, 20);
    const rootRes = await postGraphJson(actor, { room: roomName, text: "Root topic", nonce: uniqueNonce("root") });
    ctx.assert.equal(rootRes.status, 200);
    const root = await rootRes.json();

    const replyIds = [];
    for (let i = 0; i < 3; i++) {
      const r = await postGraphJson(actor, { room: roomName, text: `Reply ${i}`, replyTo: root.id, nonce: uniqueNonce(`rp${i}`) });
      ctx.assert.equal(r.status, 200);
      replyIds.push((await r.json()).id);
    }

    const topicsRes = await httpFetch(target, `/try/graph/api?room=${roomName}&topics=1&details=1`);
    ctx.assert.equal(topicsRes.status, 200);
    const topicsJson = await topicsRes.json();
    ctx.assert.equal(topicsJson.items.length, 1);
    ctx.assert.equal(topicsJson.items[0].id, root.id);
    ctx.assert.equal(topicsJson.items[0].hasReplies, true);

    const threadRes = await httpFetch(target, `/try/graph/api?room=${roomName}&thread=${encodeURIComponent(root.id)}&details=1`);
    ctx.assert.equal(threadRes.status, 200);
    const threadJson = await threadRes.json();
    ctx.assert.equal(threadJson.parent.id, root.id);
    ctx.assertOracle(
      "ORA-GRAPH-QUERY",
      { actualRows: threadJson.items.map((x) => x.id), refEvalRows: replyIds, ordered: false },
      "Thread replies mismatch",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M1-A206-03",
    feature: "A2-06",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "Room target and category filters return only matching annotated posts",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const roomName = `fl${uniqueTag("l")}`.slice(0, 20);
    const targetA = `https://example.org/a/${uniqueTag("ta")}`;
    const targetB = `https://example.org/b/${uniqueTag("tb")}`;
    const rA = await postGraphJson(actor, { room: roomName, text: "Item A", target: targetA, category: "guide", nonce: uniqueNonce("fa") });
    const rB = await postGraphJson(actor, { room: roomName, text: "Item B", target: targetB, category: "news", nonce: uniqueNonce("fb") });
    ctx.assert.equal(rA.status, 200);
    ctx.assert.equal(rB.status, 200);
    const idA = (await rA.json()).id;

    const byTarget = await httpFetch(target, `/try/graph/api?room=${roomName}&target=${encodeURIComponent(targetA)}&details=1`);
    ctx.assert.equal(byTarget.status, 200);
    const tJson = await byTarget.json();

    const byCat = await httpFetch(target, `/try/graph/api?room=${roomName}&category=guide&details=1`);
    ctx.assert.equal(byCat.status, 200);
    const cJson = await byCat.json();

    ctx.assertOracle("ORA-GRAPH-QUERY", { actualRows: tJson.items.map((x) => x.id), refEvalRows: [idA] }, "target filter");
    ctx.assertOracle("ORA-GRAPH-QUERY", { actualRows: cJson.items.map((x) => x.id), refEvalRows: [idA] }, "category filter");
  },
);

defineSuperCase(
  {
    id: "T1-M1-A206-04",
    feature: "A2-06",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "1-hop ?node= adjacency distinguishes out, in, and both directions",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const a = makeFileEntry(`nA-${uniqueTag("a")}`, "a");
    const b = makeFileEntry(`nB-${uniqueTag("b")}`, "b");
    const c = makeFileEntry(`nC-${uniqueTag("c")}`, "c");
    const eAB = { kind: "link", from: a.oid, to: b.oid, relation: "next", note: "" };
    const eCA = { kind: "link", from: c.oid, to: a.oid, relation: "prev", note: "" };
    const packObj = encodeGraphPack(
      [a.obj, b.obj, c.obj, eAB, eCA],
      new Map([[a.hash, a.bytes], [b.hash, b.bytes], [c.hash, c.bytes]]),
      true,
    );
    const up = await postGraphPack(actor, packObj.bytes);
    ctx.assert.equal(up.status, 200);

    const outRes = await httpFetch(target, `/try/graph/api?node=${encodeURIComponent(a.oid)}&hops=1&direction=out`);
    ctx.assert.equal(outRes.status, 200);
    const outIds = (await outRes.json()).items.map((x) => x.id);

    const inRes = await httpFetch(target, `/try/graph/api?node=${encodeURIComponent(a.oid)}&hops=1&direction=in`);
    ctx.assert.equal(inRes.status, 200);
    const inIds = (await inRes.json()).items.map((x) => x.id);

    const bothRes = await httpFetch(target, `/try/graph/api?node=${encodeURIComponent(a.oid)}&hops=1&direction=both`);
    ctx.assert.equal(bothRes.status, 200);
    const bothIds = (await bothRes.json()).items.map((x) => x.id);

    ctx.assertOracle("ORA-GRAPH-QUERY", { actualRows: outIds, refEvalRows: [descId(eAB)] }, "1-hop out");
    ctx.assertOracle("ORA-GRAPH-QUERY", { actualRows: inIds, refEvalRows: [descId(eCA)] }, "1-hop in");
    ctx.assertOracle("ORA-GRAPH-QUERY", { actualRows: bothIds, refEvalRows: [descId(eAB), descId(eCA)], ordered: false }, "1-hop both");
  },
);

defineSuperCase(
  {
    id: "T1-M1-A206-05",
    feature: "A2-06",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "2-hop ?node= traversal skips self-cycles, paginates with firstSeq:secondSeq cursor, rejects bad cursor",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const a = makeFileEntry(`hA-${uniqueTag("a")}`, "a");
    const b = makeFileEntry(`hB-${uniqueTag("b")}`, "b");
    const c = makeFileEntry(`hC-${uniqueTag("c")}`, "c");
    const d = makeFileEntry(`hD-${uniqueTag("d")}`, "d");
    const e = makeFileEntry(`hE-${uniqueTag("e")}`, "e");
    const eAB = { kind: "link", from: a.oid, to: b.oid, relation: "step", note: "" };
    const eBC = { kind: "link", from: b.oid, to: c.oid, relation: "step", note: "" };
    const eBD = { kind: "link", from: b.oid, to: d.oid, relation: "step", note: "" };
    const eBE = { kind: "link", from: b.oid, to: e.oid, relation: "step", note: "" };
    const eBA = { kind: "link", from: b.oid, to: a.oid, relation: "back", note: "" };
    const packObj = encodeGraphPack(
      [a.obj, b.obj, c.obj, d.obj, e.obj, eAB, eBC, eBD, eBE, eBA],
      new Map([[a.hash, a.bytes], [b.hash, b.bytes], [c.hash, c.bytes], [d.hash, d.bytes], [e.hash, e.bytes]]),
      true,
    );
    const up = await postGraphPack(actor, packObj.bytes);
    ctx.assert.equal(up.status, 200);

    const p1Res = await httpFetch(target, `/try/graph/api?node=${encodeURIComponent(a.oid)}&hops=2&direction=out&limit=2`);
    ctx.assert.equal(p1Res.status, 200);
    const p1 = await p1Res.json();
    ctx.assert.equal(p1.hops, 2);
    ctx.assert.equal(p1.items.length, 2);
    ctx.assert.match(p1.next, /^[1-9]\d*:[1-9]\d*$/);

    const p2Res = await httpFetch(target, `/try/graph/api?node=${encodeURIComponent(a.oid)}&hops=2&direction=out&limit=2&cursor=${encodeURIComponent(p1.next)}`);
    ctx.assert.equal(p2Res.status, 200);
    const p2 = await p2Res.json();
    const targets = [...p1.items, ...p2.items].map((x) => x.target);
    ctx.assert.equal(targets.includes(a.oid), false);
    ctx.assertOracle("ORA-GRAPH-QUERY", { actualRows: targets, refEvalRows: [c.oid, d.oid, e.oid], ordered: false }, "2-hop targets");

    const badCursor = await httpFetch(target, `/try/graph/api?node=${encodeURIComponent(a.oid)}&hops=2&cursor=bad`);
    ctx.assert.equal(badCursor.status, 400);
  },
);

// ---------------------------------------------------------------------------
// A2-07: Anonymous DO bypass, R2 manifest, signed URL fail-closed
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M1-A207-01",
    feature: "A1-10",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "Anonymous graph GET grants CORS wildcard while signed-in GET omits wildcard CORS",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await getActor("cors-check");
    const anon = await httpFetch(target, "/try/graph/api?room=general&limit=1");
    ctx.assert.equal(anon.status, 200);
    ctx.assert.equal(anon.headers.get("access-control-allow-origin"), "*");
    ctx.assert.equal(anon.headers.get("cache-control"), "no-store");

    const authed = await httpFetch(target, "/try/graph/api?room=general&limit=1", {
      headers: { cookie: actor.cookie },
    });
    ctx.assert.equal(authed.status, 200);
    ctx.assert.equal(authed.headers.get("access-control-allow-origin"), null);
  },
);

defineSuperCase(
  {
    id: "T1-M1-A207-02",
    feature: "A2-04",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-LIVE-DEPLOY"],
    title: "GET/HEAD /try/r2/manifest disables r2.dev and caches publicly; POST returns 405",
  },
  async (ctx) => {
    const target = await getTarget();
    const res = await httpFetch(target, "/try/r2/manifest");
    ctx.assert.equal(res.status, 200);
    ctx.assert.equal(res.headers.get("x-content-type-options"), "nosniff");
    ctx.assert.match(res.headers.get("cache-control") || "", /\bpublic\b.*\bmax-age=300\b/i);
    const body = await res.json();
    ctx.assert.equal(body.version, "id.r2-cdn/v1");
    ctx.assert.equal(body.r2DevAllowed, false);
    ctx.assert.equal(body.maxSignedUrlTtlSeconds, 3600);
    ctx.assert.equal(body.signedUrlsConfigured, false);
    ctx.assert.equal(body.routes.manifest, "/try/r2/manifest");

    const headRes = await httpFetch(target, "/try/r2/manifest", { method: "HEAD" });
    ctx.assert.equal(headRes.status, 200);
    ctx.assert.equal((await headRes.arrayBuffer()).byteLength, 0);

    const postRes = await httpFetch(target, "/try/r2/manifest", { method: "POST" });
    ctx.assert.equal(postRes.status, 405);
    ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: res.status }, "R2 manifest status");
  },
);

defineSuperCase(
  {
    id: "T1-M1-A207-03",
    feature: "A1-10",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "/try/r2/signed/ fails closed with 503 when secret is unconfigured and rejects POST",
  },
  async (ctx) => {
    const target = await getTarget();
    const key = `public/v1/${"a".repeat(64)}`;
    const sig = "b".repeat(64);
    const res = await httpFetch(target, `/try/r2/signed/blob/${key}?exp=1999999999&sig=${sig}`);
    ctx.assert.equal(res.status, 503);
    const body = await res.json();
    ctx.assert.equal(body.error, "signed_urls_unconfigured");
    ctx.assert.equal(res.headers.get("cache-control"), "private, no-store");
    ctx.assert.equal(res.headers.get("content-security-policy"), "default-src 'none'; sandbox");

    const postRes = await httpFetch(target, `/try/r2/signed/blob/${key}?exp=1999999999&sig=${sig}`, { method: "POST" });
    ctx.assert.equal(postRes.status, 405);
    ctx.assertOracle(
      "ORA-PORT-CAP",
      { unauthorizedAllowed: res.status < 400 || postRes.status < 400, errorCode: body.error },
      "Signed R2 fail-closed",
    );
  },
);

// ---------------------------------------------------------------------------
// A2-08: Search cursor contract & cross-room search semantics
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M1-A208-01",
    feature: "A2-06",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "Search cursor contract rejects cursor on 1-hop node and malformed search cursors",
  },
  async (ctx) => {
    const target = await getTarget();
    const dummyId = "content/raw-blake3-256." + "c".repeat(64);
    const badHop = await httpFetch(target, `/try/graph/api?node=${encodeURIComponent(dummyId)}&hops=1&cursor=1:1`);
    ctx.assert.equal(badHop.status, 400);

    const badSearchCursor = await httpFetch(target, "/try/graph/api?q=hello&cursor=not-a-cursor");
    ctx.assert.equal(badSearchCursor.status, 400);

    const negZeroCursor = await httpFetch(target, "/try/graph/api?q=hello&cursor=-0:1");
    ctx.assert.equal(negZeroCursor.status, 400);

    const emptyQ = await httpFetch(target, "/try/graph/api?q=");
    ctx.assert.equal(emptyQ.status, 400);
  },
);

defineSuperCase(
  {
    id: "T1-M1-A208-02",
    feature: "A2-06",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "Unscoped ?q= finds keyword across chat and forum while ?room=chat isolates chat copy",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const kw = uniqueTag("xshard");
    const cRes = await postGraphJson(actor, { room: "chat", text: `chat ${kw}`, nonce: uniqueNonce("xc") });
    const fRes = await postGraphJson(actor, { room: "forum", text: `forum ${kw}`, nonce: uniqueNonce("xf") });
    ctx.assert.equal(cRes.status, 200);
    ctx.assert.equal(fRes.status, 200);
    const cId = (await cRes.json()).id;
    const fId = (await fRes.json()).id;

    const allRes = await httpFetch(target, `/try/graph/api?q=${encodeURIComponent(kw)}&limit=10`);
    ctx.assert.equal(allRes.status, 200);
    const allIds = (await allRes.json()).items.map((x) => x.id);

    const chatOnly = await httpFetch(target, `/try/graph/api?q=${encodeURIComponent(kw)}&room=chat&limit=10`);
    ctx.assert.equal(chatOnly.status, 200);
    const chatIds = (await chatOnly.json()).items.map((x) => x.id);

    ctx.assertOracle("ORA-GRAPH-QUERY", { actualRows: allIds, refEvalRows: [cId, fId], ordered: false }, "Unscoped search");
    ctx.assertOracle("ORA-GRAPH-QUERY", { actualRows: chatIds, refEvalRows: [cId] }, "Room-scoped search");
  },
);

// ---------------------------------------------------------------------------
// A2-09: Local Miniflare latency measurements (ORA-SCALE-LAT)
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M1-A209-01",
    feature: "A2-09",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-SCALE-LAT"],
    title: "Measure local Miniflare GET /version latency separating localComputeUs from wanRttMs=0",
  },
  async (ctx) => {
    const target = await getTarget();
    const warm = await httpFetch(target, "/version");
    ctx.assert.equal(warm.status, 200);
    await warm.arrayBuffer();

    const samples = [];
    for (let i = 0; i < 20; i++) {
      const r = await httpFetch(target, "/version");
      ctx.assert.equal(r.status, 200);
      await r.arrayBuffer();
      samples.push(r.elapsedMs * 1000);
    }
    const { p50Us, p99Us } = percentiles(samples);
    ctx.assertOracle(
      "ORA-SCALE-LAT",
      {
        wanRttMs: 0,
        localComputeUs: p50Us,
        p50Us,
        p99Us,
        maxAllowedLocalUs: 50_000,
        maxAllowedP99Us: 80_000,
      },
      `GET /version local latency p50=${p50Us.toFixed(0)}us p99=${p99Us.toFixed(0)}us`,
    );
  },
);

defineSuperCase(
  {
    id: "T1-M1-A209-02",
    feature: "A2-09",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-SCALE-LAT"],
    title: "Measure local Miniflare GET /try/graph/api?room=general&limit=10 latency",
  },
  async (ctx) => {
    const target = await getTarget();
    const warm = await httpFetch(target, "/try/graph/api?room=general&limit=10");
    ctx.assert.equal(warm.status, 200);
    await warm.arrayBuffer();

    const samples = [];
    for (let i = 0; i < 15; i++) {
      const r = await httpFetch(target, "/try/graph/api?room=general&limit=10");
      ctx.assert.equal(r.status, 200);
      await r.arrayBuffer();
      samples.push(r.elapsedMs * 1000);
    }
    const { p50Us, p99Us } = percentiles(samples);
    ctx.assertOracle(
      "ORA-SCALE-LAT",
      {
        wanRttMs: 0,
        localComputeUs: p50Us,
        p50Us,
        p99Us,
        maxAllowedLocalUs: 50_000,
        maxAllowedP99Us: 80_000,
      },
      `Graph room read local latency p50=${p50Us.toFixed(0)}us p99=${p99Us.toFixed(0)}us`,
    );
  },
);

defineSuperCase(
  {
    id: "T1-M1-A209-03",
    feature: "A2-09",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-SCALE-LAT"],
    title: "Measure local Miniflare FTS graph search ?q= latency against seeded data",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const term = uniqueTag("latsearch");
    const seed = await postGraphJson(actor, { room: "general", text: `benchmark ${term}`, nonce: uniqueNonce("lat") });
    ctx.assert.equal(seed.status, 200);

    const warm = await httpFetch(target, `/try/graph/api?q=${encodeURIComponent(term)}&limit=10`);
    ctx.assert.equal(warm.status, 200);
    await warm.arrayBuffer();

    const samples = [];
    for (let i = 0; i < 15; i++) {
      const r = await httpFetch(target, `/try/graph/api?q=${encodeURIComponent(term)}&limit=10`);
      ctx.assert.equal(r.status, 200);
      const data = await r.json();
      ctx.assert.equal(data.items.length, 1);
      samples.push(r.elapsedMs * 1000);
    }
    const { p50Us, p99Us } = percentiles(samples);
    ctx.assertOracle(
      "ORA-SCALE-LAT",
      {
        wanRttMs: 0,
        localComputeUs: p50Us,
        p50Us,
        p99Us,
        maxAllowedLocalUs: 50_000,
        maxAllowedP99Us: 80_000,
      },
      `Graph search local latency p50=${p50Us.toFixed(0)}us p99=${p99Us.toFixed(0)}us`,
    );
  },
);

// ---------------------------------------------------------------------------
// A2-13: Catalog discovery & sprites / kenney.png
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M1-A213-01",
    feature: "A2-13",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP", "ORA-MULTI-HOST"],
    title: "GET /try/store/api?discovery=1 returns seeded Launchpad catalog while guest mutations return 403",
  },
  async (ctx) => {
    const target = await getTarget();
    const guestMut = await httpFetch(target, "/try/store/api", {
      method: "POST",
      headers: { origin: target.origin, "content-type": "application/json" },
      body: JSON.stringify({ op: "token_list" }),
    });
    ctx.assert.equal(guestMut.status, 403);

    const actor = await getActor("store-disc");
    const res = await httpFetch(target, "/try/store/api?discovery=1", {
      headers: { cookie: actor.cookie },
    });
    ctx.assert.equal(res.status, 200);
    const body = await res.json();
    const count = Array.isArray(body.apps) ? body.apps.length : Array.isArray(body.listings) ? body.listings.length : 0;
    ctx.assert.equal(count >= 10, true, `Expected seeded catalog entries, got ${count}`);
    ctx.assertOracle("ORA-PORT-CAP", { unauthorizedAllowed: guestMut.status < 400 }, "Store mutation auth");
    ctx.assertOracle("ORA-MULTI-HOST", { appCount: count, minApps: 10 }, "Seeded catalog count");
  },
);

defineSuperCase(
  {
    id: "T1-M1-A213-02",
    feature: "A2-03",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "POST /try/graph/api?room=sprites&reference=1 resolves bundled Kenney tiny-town tile idempotently",
  },
  async (ctx) => {
    const target = await getTarget();
    const spriteName = "kenney/tiny-town/tiles/tile_0000.png";
    const r1 = await httpFetch(target, "/try/graph/api?room=sprites&reference=1", {
      method: "POST",
      headers: {
        origin: target.origin,
        "content-type": "application/json",
        "content-length": String(utf8.encode(JSON.stringify({ reference: spriteName })).length),
      },
      body: JSON.stringify({ reference: spriteName }),
    });
    ctx.assert.equal(r1.status, 200);
    const s1 = await r1.json();
    ctx.assert.match(s1.id, CONTENT_ID_RE);

    const r2 = await httpFetch(target, "/try/graph/api?room=sprites&reference=1", {
      method: "POST",
      headers: {
        origin: target.origin,
        "content-type": "application/json",
        "content-length": String(utf8.encode(JSON.stringify({ reference: spriteName })).length),
      },
      body: JSON.stringify({ reference: spriteName }),
    });
    ctx.assert.equal(r2.status, 200);
    ctx.assert.equal((await r2.json()).id, s1.id);

    const qRes = await httpFetch(
      target,
      `/try/graph/api?room=sprites&origin=catalog&name=${encodeURIComponent(spriteName)}&width=16&height=16&frames=1`,
    );
    ctx.assert.equal(qRes.status, 200);
    const qData = await qRes.json();
    ctx.assertOracle(
      "ORA-GRAPH-QUERY",
      { actualRows: qData.items.map((x) => x.id), refEvalRows: [s1.id] },
      "Sprite catalog query mismatch",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M1-A213-03",
    feature: "A2-04",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-PORT-CAP"],
    title: "GET /try/sprites/kenney.png rejects POST (405), missing/duplicate name (400), unknown name (404)",
  },
  async (ctx) => {
    const target = await getTarget();
    const postRes = await httpFetch(target, "/try/sprites/kenney.png?name=kenney/2d/test.png", { method: "POST" });
    ctx.assert.equal(postRes.status, 405);
    ctx.assert.equal(postRes.headers.get("allow"), "GET");

    const missingRes = await httpFetch(target, "/try/sprites/kenney.png");
    ctx.assert.equal(missingRes.status, 400);

    const dupRes = await httpFetch(target, "/try/sprites/kenney.png?name=a&name=b");
    ctx.assert.equal(dupRes.status, 400);

    const nonKenney = await httpFetch(target, "/try/sprites/kenney.png?name=not-kenney/evil.png");
    ctx.assert.equal(nonKenney.status, 404);
  },
);

// ---------------------------------------------------------------------------
// A2-15: WebSocket framing on /api/super/world, /try/graph/live, /try/live/ws
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M1-A215-01",
    feature: "A2-15",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-WS-BINARY"],
    title: "/api/super/world validates upgrade/origin/invite and completes hi -> welcome handshake",
  },
  async (ctx) => {
    const target = await getTarget();
    const plain = await httpFetch(target, "/api/super/world");
    ctx.assert.equal(plain.status, 426);

    const badOrigin = await httpFetch(target, "/api/super/world", {
      headers: { Upgrade: "websocket", Origin: "https://evil.example" },
    });
    ctx.assert.equal(badOrigin.status, 403);

    const inviteRes = await httpFetch(target, "/api/super/world?invite=abc", {
      headers: { Upgrade: "websocket", Origin: target.origin },
    });
    ctx.assert.equal(inviteRes.status, 400);

    const sock = await openWebSocket(target, "/api/super/world");
    try {
      ctx.assert.equal(sock.upgradeStatus, 101);
      sock.sendJson({ type: "hi", key: randomUUID(), name: "E2EVisitor" });
      const welcome = await sock.nextJson("welcome", 6000);
      ctx.assert.equal(welcome.type, "welcome");
      ctx.assert.equal(typeof welcome.player?.id, "string");
      ctx.assert.equal(Array.isArray(welcome.people), true);
      ctx.assert.equal(typeof welcome.at, "number");
      ctx.assert.equal(Number.isInteger(welcome.n) && welcome.n >= 0, true);
      const ack = await sock.nextJson("ack", 6000);
      ctx.assert.equal(Number.isInteger(ack.n) && ack.n >= welcome.n, true);
      const seqs = ack.n > welcome.n ? [welcome.n, ack.n] : [welcome.n];
      ctx.assertOracle("ORA-WS-BINARY", { seqs }, "World handshake sequence");
    } finally {
      sock.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-M1-A215-02",
    feature: "A2-15",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-WS-BINARY"],
    title: "/api/super/world closes malformed JSON (1007), oversized >24KiB (1009), and pre-hi frame (1008) while sibling stays alive",
  },
  async (ctx) => {
    const target = await getTarget();
    const sibling = await openWebSocket(target, "/api/super/world");
    const badJsonSock = await openWebSocket(target, "/api/super/world");
    const bigSock = await openWebSocket(target, "/api/super/world");
    const preHiSock = await openWebSocket(target, "/api/super/world");
    try {
      sibling.sendJson({ type: "hi", key: randomUUID(), name: "Sibling" });
      const sibWelcome = await sibling.nextJson("welcome", 6000);
      ctx.assert.equal(sibWelcome.type, "welcome");

      badJsonSock.sendRaw("{not-json");
      const badClose = await badJsonSock.waitForClose(5000);
      ctx.assert.equal(badClose.code, 1007);

      bigSock.sendRaw("x".repeat(25000));
      const bigClose = await bigSock.waitForClose(5000);
      ctx.assert.equal(bigClose.code, 1009);

      preHiSock.sendJson({ type: "subscribe", topics: ["chat"] });
      const preClose = await preHiSock.waitForClose(5000);
      ctx.assert.equal(preClose.code, 1008);

      sibling.sendJson({ type: "subscribe", topics: ["pose"] });
      const sibSub = await sibling.nextJson("subscribed", 5000);
      ctx.assert.equal(sibSub.type, "subscribed");

      ctx.assertOracle(
        "ORA-WS-BINARY",
        { malformedFrame: true, closedCode: badClose.code, rejected: badClose.code === 1007 },
        "Malformed WS JSON closed with 1007",
      );
      ctx.assertOracle(
        "ORA-WS-BINARY",
        { oversized: true, closedCode: bigClose.code, rejected: bigClose.code === 1009 },
        "Oversized WS frame closed with 1009",
      );
      ctx.assertOracle(
        "ORA-WS-BINARY",
        { malformedFrame: true, closedCode: preClose.code, rejected: preClose.code === 1008 },
        "Pre-hi frame closed with 1008",
      );
    } finally {
      sibling.close();
      badJsonSock.close();
      bigSock.close();
      preHiSock.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-M1-A215-03",
    feature: "A2-15",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-WS-BINARY"],
    title: "/try/graph/live validates room/origin/upgrade, emits ready, and broadcasts changed on room commit",
  },
  async (ctx) => {
    const target = await getTarget();
    const roomName = `lv${uniqueTag("g")}`.slice(0, 20);
    const plain = await httpFetch(target, `/try/graph/live?room=${roomName}`);
    ctx.assert.equal(plain.status, 426);

    const badOrigin = await httpFetch(target, `/try/graph/live?room=${roomName}`, {
      headers: { Upgrade: "websocket", Origin: "https://evil.example" },
    });
    ctx.assert.equal(badOrigin.status, 403);

    const badRoom = await httpFetch(target, "/try/graph/live?room=sprites", {
      headers: { Upgrade: "websocket", Origin: target.origin },
    });
    ctx.assert.equal(badRoom.status, 400);

    const sock = await openWebSocket(target, `/try/graph/live?room=${roomName}`);
    try {
      const readyMsg = await sock.nextJson("ready", 6000);
      ctx.assert.deepEqual(readyMsg, { type: "ready" });

      const actor = await freshActor();
      const postRes = await postGraphJson(actor, { room: roomName, text: "wake live readers", nonce: uniqueNonce("live") });
      ctx.assert.equal(postRes.status, 200);

      const changedMsg = await sock.nextJson("changed", 6000);
      ctx.assert.deepEqual(changedMsg, { type: "changed" });
    } finally {
      sock.close();
    }
  },
);

defineSuperCase(
  {
    id: "T1-M1-A215-04",
    feature: "A2-15",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-WS-BINARY"],
    title: "/try/live/ws validates upgrade, origin, room hex, and fails closed 503 without precompiled WASM",
  },
  async (ctx) => {
    const target = await getTarget();
    const validRoom = "a".repeat(32);
    const plain = await httpFetch(target, `/try/live/ws?room=${validRoom}`);
    ctx.assert.equal(plain.status, 426);

    const badOrigin = await httpFetch(target, `/try/live/ws?room=${validRoom}`, {
      headers: { Upgrade: "websocket", Origin: "https://evil.example" },
    });
    ctx.assert.equal(badOrigin.status, 403);

    const badRoom = await httpFetch(target, "/try/live/ws?room=short", {
      headers: { Upgrade: "websocket", Origin: target.origin },
    });
    ctx.assert.equal(badRoom.status, 400);

    const noWasm = await httpFetch(target, `/try/live/ws?room=${validRoom}`, {
      headers: { Upgrade: "websocket", Origin: target.origin },
    });
    ctx.assert.equal(noWasm.status, 503);
  },
);

// ---------------------------------------------------------------------------
// QB-01, QB-02, QB-03 quality bars measurable in Miniflare
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T1-M1-QB01-01",
    feature: "A2-04",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-BAO-STREAM"],
    title: "A2-04: Chunked binary upload preserves 0x00/0xff edge bytes and exact BLAKE3/SHA-256 across 4 parts",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const payload = new Uint8Array(8192);
    for (let i = 0; i < payload.length; i++) payload[i] = i % 256;
    payload[0] = 0x00;
    payload[2047] = 0xff;
    payload[2048] = 0x00;
    payload[8191] = 0xff;
    const cid = blake3Id(payload);
    const fullSha = sha256Hex(payload);

    const up = await uploadMultipartBlob(actor, payload, { chunkBytes: 2048, expectedHash: cid });
    ctx.assert.equal(up.completeRes.status, 200);
    ctx.assert.equal(up.completeData.chunkCount, 4);

    const res = await httpFetch(target, `/try/graph/api?blob=${encodeURIComponent(up.completeData.id)}`);
    ctx.assert.equal(res.status, 200);
    const got = new Uint8Array(await res.arrayBuffer());
    ctx.assert.equal(sha256Hex(got), fullSha);
    ctx.assertOracle(
      "ORA-BAO-STREAM",
      {
        contentId: cid,
        expectedDigest: CONTENT_ID_RE.exec(cid)[1],
        actualDigest: CONTENT_ID_RE.exec(blake3Id(got))[1],
      },
      "QB-01 binary edge-byte fidelity",
    );
  },
);

defineSuperCase(
  {
    id: "T1-M1-QB02-01",
    feature: "A2-06",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "A2-06: Keyset pagination across 12 posts concatenates identically to full scan with zero duplicates",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const roomName = `qb2${uniqueTag("r")}`.slice(0, 20);
    for (let i = 0; i < 12; i++) {
      const r = await postGraphJson(actor, { room: roomName, text: `qb2 item ${i}`, nonce: uniqueNonce(`q2${i}`) });
      ctx.assert.equal(r.status, 200);
    }

    const fullRes = await httpFetch(target, `/try/graph/api?room=${roomName}&limit=50`);
    ctx.assert.equal(fullRes.status, 200);
    const fullScan = (await fullRes.json()).items.map((x) => x.id);
    ctx.assert.equal(fullScan.length, 12);

    const concatenatedPages = [];
    let before = null;
    for (let step = 0; step < 10; step++) {
      const r = await httpFetch(target, `/try/graph/api?room=${roomName}&limit=3${before ? `&before=${before}` : ""}`);
      ctx.assert.equal(r.status, 200);
      const j = await r.json();
      concatenatedPages.push(...j.items.map((x) => x.id));
      if (j.next === null) break;
      before = j.next;
    }
    ctx.assert.equal(new Set(concatenatedPages).size, 12);
    ctx.assertOracle("ORA-GRAPH-QUERY", { concatenatedPages, fullScan }, "QB-02 keyset concatenation");
  },
);

defineSuperCase(
  {
    id: "T1-M1-QB03-01",
    feature: "A2-06",
    tier: 1,
    milestone: "m1",
    oracle: ["ORA-GRAPH-QUERY"],
    title: "A2-06: Search cursor traversal matches single-page search set with zero overlap",
  },
  async (ctx) => {
    const target = await getTarget();
    const actor = await freshActor();
    const term = uniqueTag("qb3term");
    for (let i = 0; i < 5; i++) {
      const r = await postGraphJson(actor, { room: "forum", text: `qb3 ${term} doc ${i}`, nonce: uniqueNonce(`q3${i}`) });
      ctx.assert.equal(r.status, 200);
    }

    const single = await httpFetch(target, `/try/graph/api?q=${encodeURIComponent(term)}&limit=50`);
    ctx.assert.equal(single.status, 200);
    const fullSet = (await single.json()).items.map((x) => x.id);
    ctx.assert.equal(fullSet.length, 5);

    const paged = [];
    let cursor = null;
    for (let step = 0; step < 6; step++) {
      const qs = cursor ? `&cursor=${encodeURIComponent(cursor)}` : "";
      const r = await httpFetch(target, `/try/graph/api?q=${encodeURIComponent(term)}&limit=2${qs}`);
      ctx.assert.equal(r.status, 200);
      const j = await r.json();
      paged.push(...j.items.map((x) => x.id));
      if (j.next === null) break;
      cursor = j.next;
    }
    ctx.assert.equal(new Set(paged).size, 5);
    ctx.assertOracle("ORA-GRAPH-QUERY", { actualRows: paged, refEvalRows: fullSet, ordered: false }, "QB-03 search cursor consistency");
  },
);
