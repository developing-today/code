// Focused white-box regression tests for Tier 5 hardening (SEC-01..SEC-10, RT-01..RT-12).
// Each test names its oracle and exercises the production module directly.
import test from "node:test";
import assert from "node:assert/strict";
import vm from "node:vm";
import { readFileSync, readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import esbuild from "esbuild";

import { POOL_EXCLUDED_IDS, isPoolExcluded, normalizePoolToken } from "../src/pool-id.mjs";
import { isPoolExcluded as leagueIsPoolExcluded, normalizeScopeToken, mergeShardStandings } from "../src/league.mjs";
import { EXCLUDED_LEADERBOARD_IDS, authenticateStoreToken, discoverApp, isLeaderboardExcluded } from "../src/store.mjs";
import { serveSaves } from "../src/save-objects.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { createD1IdempotencyStore, createDefaultQueueHandlers, consumeQueueBatch, isPoolAppId } from "../src/queues.mjs";
import { roomRequest } from "../community/panel.mjs";
import { renderVault } from "../player/vault.mjs";
import { atmosphere, trajectory } from "../super/atmosphere.mjs";
import { floor, spawn } from "../super/floor.mjs";
import { movement } from "../super/play.mjs";
import { connect } from "../super/sync.mjs";
import { tableStart, chessStart, move, legal } from "../super/backroom.mjs";
import { tableTransition } from "../super/table-authority.mjs";
import { isPoolGame } from "../super/boards.mjs";
import { isPoolAppId as superIsPoolAppId, isPoolReference } from "../super/avatars/sprites-25d.mjs";
import { isValidBadge } from "../super/marks.mjs";
import { SuperWorld, allowedEdit, controls, safe, validateTrace } from "../super/world.mjs";
import { evaluateAccessAsync, hashPassword, hashPasswordPbkdf2, verifyPasswordAsync } from "../super/places-server.mjs";
import { WAREHOUSE_HALF_W } from "../super/tube.mjs";

const PKG_DIR = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const OWNER_64 = "u-" + "a".repeat(64);
const OWNER_64_B = "u-" + "b".repeat(64);
const OWNER_32 = "u-" + "1".repeat(32);
const VISITOR_32 = "u-" + "2".repeat(32);

function wrapD1(db) {
  return {
    prepare(sql) {
      let params = [];
      const stmt = {
        bind(...args) {
          params = args;
          return stmt;
        },
        async run() {
          const info = db.prepare(sql).run(...params);
          return { success: true, meta: { changes: Number(info.changes ?? 0) } };
        },
        async first() {
          return db.prepare(sql).get(...params) ?? null;
        },
        async all() {
          return { success: true, results: db.prepare(sql).all(...params) };
        },
      };
      return stmt;
    },
  };
}

function makeSqliteStorage() {
  const db = new DatabaseSync(":memory:");
  const sql = { exec: (q, ...args) => db.prepare(q).all(...args) };
  return { db, sql, transactionSync: (fn) => fn() };
}

function makeSocket(user = null, place = null, overrides = {}) {
  let att = { user, at: Date.now(), tokens: 35, ...(place ? { place } : {}) };
  return {
    readyState: 1,
    code: null,
    reason: null,
    packets: [],
    send(raw) {
      this.packets.push(JSON.parse(raw));
    },
    close(code, reason) {
      this.readyState = 3;
      this.code = code;
      this.reason = reason;
    },
    serializeAttachment(next) {
      att = structuredClone(next);
    },
    deserializeAttachment() {
      return structuredClone(att);
    },
    ...overrides,
  };
}

function makeQueueMsg(envelope) {
  return {
    id: envelope.dedupKey,
    body: envelope,
    attempts: 1,
    acked: false,
    retried: false,
    ack() { this.acked = true; },
    retry() { this.retried = true; },
  };
}

// --- SEC-01 & SEC-10 ---
test("SEC-01/SEC-10 oracle: store/sw.js skips /try/super/*, refuses private/no-store and personalized HTML, precaches community CSS, and account signOut clears shell cache", async () => {
  const swSrc = readFileSync(resolve(PKG_DIR, "store/sw.js"), "utf8");
  // Exercise the active cache on every release. Reject rollbacks to older
  // generations without pinning new releases to today's cache names.
  const shell = swSrc.match(/^const SHELL_CACHE = "(id-launchpad-shell-v([1-9]\d*))";$/m);
  const assets = swSrc.match(/^const ASSET_CACHE = "(id-launchpad-assets-v([1-9]\d*))";$/m);
  assert.ok(shell && Number(shell[2]) >= 5, "expected a current Launchpad shell");
  assert.ok(assets && Number(assets[2]) >= 3, "expected a current Launchpad asset cache");
  for (const css of ["/try/community/audio.css", "/try/community/panel.css", "/try/community/follow.css"]) {
    assert.ok(swSrc.includes(`"${css}"`), `missing precache entry ${css}`);
  }

  const listeners = new Map();
  const puts = [];
  const precacheMap = new Map([
    ["https://launchpad.test/try/store/", new Response("unpersonalized-shell", { status: 200 })],
  ]);
  const stores = new Map([[shell[1], precacheMap]]);
  const cachesMock = {
    async open(name) {
      if (!stores.has(name)) stores.set(name, new Map());
      const m = stores.get(name);
      return {
        async match(req) { return m.get(typeof req === "string" ? req : req.url); },
        async put(req, res) {
          const url = typeof req === "string" ? req : req.url;
          puts.push({ cache: name, url });
          m.set(url, res);
        },
        async add(req) {
          const url = typeof req === "string" ? req : req.url;
          m.set(url, new Response("precached", { status: 200 }));
        },
      };
    },
    async match(req, opts) {
      const url = typeof req === "string" ? req : req.url;
      return stores.get(opts?.cacheName)?.get(url);
    },
    async keys() { return [...stores.keys()]; },
    async delete(k) { return stores.delete(k); },
  };

  let nextResponse = null;
  let fetchResponder = async () => nextResponse;
  const self = {
    location: { origin: "https://launchpad.test" },
    addEventListener: (k, fn) => listeners.set(k, fn),
    skipWaiting: () => Promise.resolve(),
    clients: { claim: () => Promise.resolve() },
  };
  vm.runInNewContext(swSrc, {
    self,
    caches: cachesMock,
    fetch: (req) => fetchResponder(req),
    URL,
    Request,
    Response,
    Promise,
    Set,
    Number,
    Headers,
  });

  // 1) /try/super* and /try/player* (including %2f) bypassed completely; /try/superfoo & /try/playerfoo unaffected
  for (const path of [
    "/try/super", "/try/super/", "/try/super/main.mjs",
    "/try/super%2f", "/try/super%2ffoo",
    "/try/player", "/try/player/", "/try/player%2f", "/try/player%2fprofile",
    "/try/store/%ZZ",
  ]) {
    let intercepted = false;
    listeners.get("fetch")({
      request: { method: "GET", url: "https://launchpad.test" + path, mode: "navigate", headers: new Headers() },
      respondWith: () => { intercepted = true; },
      waitUntil: () => {},
    });
    assert.equal(intercepted, false, `store/sw.js must ignore ${path}`);
  }
  for (const path of ["/try/superfoo", "/try/playerfoo"]) {
    let intercepted = false;
    nextResponse = new Response("ok", { status: 200, headers: { "content-type": "text/html", "cache-control": "private, no-store" } });
    listeners.get("fetch")({
      request: { method: "GET", url: "https://launchpad.test" + path, mode: "navigate", headers: new Headers() },
      respondWith: (p) => { intercepted = true; p.catch(() => {}); },
      waitUntil: () => {},
    });
    assert.equal(intercepted, true, `store/sw.js should still handle ${path}`);
  }

  // 2) Refuse cache.put for private, no-store, Vary: Cookie/Authorization/*, or personalized HTML/XHTML (including entity-encoded &#117;-)
  const basicRes = (body, hdrs) => {
    const res = new Response(body, { status: 200, headers: hdrs });
    Object.defineProperty(res, "type", { value: "basic" });
    return res;
  };
  const rejected = [
    ["https://launchpad.test/try/store/a", basicRes("<html>ok</html>", { "content-type": "text/html", "cache-control": "private, no-store" })],
    ["https://launchpad.test/try/store/b", basicRes("<html>ok</html>", { "content-type": "text/html", "cache-control": "no-store" })],
    ["https://launchpad.test/try/store/c", basicRes("<html>ok</html>", { "content-type": "text/html", "cache-control": "private" })],
    ["https://launchpad.test/try/store/d", basicRes('<html data-private-saves="u-deadbeef"></html>', { "content-type": "text/html", "cache-control": "public, max-age=60" })],
    ["https://launchpad.test/try/store/e", basicRes('<html data-private-saves="&#117;-deadbeef"></html>', { "content-type": "text/html", "cache-control": "public, max-age=60" })],
    ["https://launchpad.test/try/store/f", basicRes('<html data-private-saves="&#x75;-deadbeef"></html>', { "content-type": "application/xhtml+xml", "cache-control": "public, max-age=60" })],
    ["https://launchpad.test/try/store/g", basicRes("<html>ok</html>", { "content-type": "text/html", "cache-control": "public, max-age=60", vary: "Cookie" })],
    ["https://launchpad.test/try/store/h", basicRes("<html>ok</html>", { "content-type": "text/html", "cache-control": "public, max-age=60", vary: "Accept-Encoding, *" })],
  ];
  for (const [url, res] of rejected) {
    nextResponse = res;
    const waits = [];
    let out;
    listeners.get("fetch")({
      request: { method: "GET", url, mode: "navigate", headers: new Headers() },
      respondWith: (p) => { out = p; },
      waitUntil: (p) => waits.push(p),
    });
    await out;
    await Promise.all(waits);
  }
  assert.equal(puts.length, 0, `expected zero cached private/personalized responses, got ${JSON.stringify(puts)}`);

  // 2b) install() uses credentials: "omit" + redirect: "error", rejects personalized/entity-encoded/Vary: Cookie,
  //     and accepts unpersonalized Cache-Control: private, no-store shell (matching starter.ts:92).
  const installReqs = [];
  const installPuts = [];
  precacheMap.clear();
  fetchResponder = async (req) => {
    installReqs.push({ url: req.url, credentials: req.credentials, redirect: req.redirect });
    if (req.url.endsWith("/try/store/")) return basicRes('<html data-private-saves="u-1234"></html>', { "content-type": "text/html" });
    if (req.url.endsWith("/try/graph/")) return basicRes('<html data-private-saves="&#117;-1234"></html>', { "content-type": "application/xhtml+xml" });
    if (req.url.endsWith("/try/")) return basicRes("<html>ok</html>", { "content-type": "text/html", "cache-control": "private, no-store" });
    if (req.url.endsWith("/try/community/audio.css")) return basicRes("body{}", { "content-type": "text/css", vary: "Cookie" });
    const badType = new Response("ok", { status: 200, headers: { "content-type": "text/css" } });
    Object.defineProperty(badType, "type", { value: "cors" });
    return badType;
  };
  let installWait;
  listeners.get("install")({ waitUntil: (p) => { installWait = p; } });
  await installWait;
  for (const r of installReqs) {
    assert.equal(r.credentials, "omit", `install must omit credentials for ${r.url}`);
    assert.equal(r.redirect, "error", `install must reject redirects for ${r.url}`);
  }
  for (const p of puts) installPuts.push(p.url);
  assert.deepEqual(installPuts, ["https://launchpad.test/try/"], "only unpersonalized basic response should be precached on install");
  puts.length = 0;
  fetchResponder = async () => nextResponse;

  // 3) Static asset with private/no-store is never cached either
  nextResponse = basicRes("body{}", { "content-type": "text/css", "cache-control": "private, no-store" });
  let assetOut;
  listeners.get("fetch")({
    request: { method: "GET", url: "https://launchpad.test/try/community/secret.css", mode: "cors", headers: new Headers() },
    respondWith: (p) => { assetOut = p; },
    waitUntil: () => {},
  });
  await assetOut;
  assert.equal(puts.length, 0);

  // 4) Unpersonalized public HTML IS cached
  nextResponse = basicRes("<html>public</html>", { "content-type": "text/html", "cache-control": "public, max-age=60" });
  const okWaits = [];
  let okOut;
  listeners.get("fetch")({
    request: { method: "GET", url: "https://launchpad.test/try/store/public", mode: "navigate", headers: new Headers() },
    respondWith: (p) => { okOut = p; },
    waitUntil: (p) => okWaits.push(p),
  });
  await okOut;
  await Promise.all(okWaits);
  assert.equal(puts.length, 1);

  // 5) signOut deletes id-launchpad-shell-v* on both 200 and 500 while preserving Super and unrelated caches;
  //    signedIn also calls clearShellCache().
  const acctSrc = readFileSync(resolve(PKG_DIR, "store/account.mjs"), "utf8");
  const sigStart = acctSrc.indexOf("async function signedIn(");
  assert.ok(sigStart >= 0, "signedIn() must exist in store/account.mjs");
  const bodyOpen = acctSrc.indexOf("{", sigStart);
  assert.ok(bodyOpen > sigStart);
  let depth = 0;
  let bodyEnd = -1;
  for (let i = bodyOpen; i < acctSrc.length; i++) {
    if (acctSrc[i] === "{") depth++;
    else if (acctSrc[i] === "}") {
      depth--;
      if (depth === 0) { bodyEnd = i + 1; break; }
    }
  }
  assert.ok(bodyEnd > bodyOpen, "failed to brace-match signedIn()");
  const signedInBody = acctSrc.slice(sigStart, bodyEnd);
  assert.equal(signedInBody.includes("async function auth("), false, "signedIn body must stop before auth()");
  const clearIdx = signedInBody.indexOf("await clearShellCache()");
  const replaceIdx = signedInBody.indexOf("location.replace");
  const reloadIdx = signedInBody.indexOf("location.reload");
  assert.ok(clearIdx > 0, "await clearShellCache() must appear inside signedIn()");
  assert.ok(replaceIdx > clearIdx, "await clearShellCache() must precede location.replace in signedIn()");
  assert.ok(reloadIdx > clearIdx, "await clearShellCache() must precede location.reload in signedIn()");
  const prevFetch = globalThis.fetch;
  const prevCaches = globalThis.caches;
  const prevLoc = globalThis.location;
  const prevLS = globalThis.localStorage;
  const preserved = [assets[1], "id-player-midway-v1", "id-super-shell-22", "other-cache"].sort();
  const initialCaches = ["id-launchpad-shell-v2", "id-launchpad-shell-v3", "id-launchpad-shell-v4", shell[1], ...preserved];
  const acctCaches = new Set(initialCaches);
  const acctCaches500 = new Set(initialCaches);
  let reloaded = 0;
  try {
    globalThis.fetch = async () => new Response(JSON.stringify({ ok: true }), { status: 200 });
    globalThis.caches = {
      keys: async () => [...acctCaches],
      delete: async (k) => acctCaches.delete(k),
    };
    globalThis.location = { reload: () => { reloaded++; }, pathname: "/try/store/" };
    globalThis.localStorage = { setItem() {}, getItem() { return null; } };
    const { signOut } = await import("../store/account.mjs");
    await signOut();

    globalThis.fetch = async () => new Response(JSON.stringify({ error: "boom" }), { status: 500 });
    globalThis.caches = {
      keys: async () => [...acctCaches500],
      delete: async (k) => acctCaches500.delete(k),
    };
    await assert.rejects(() => signOut(), /boom/);
  } finally {
    globalThis.fetch = prevFetch;
    globalThis.caches = prevCaches;
    globalThis.location = prevLoc;
    globalThis.localStorage = prevLS;
  }
  assert.equal(reloaded, 1);
  assert.deepEqual([...acctCaches].sort(), preserved);
  assert.deepEqual([...acctCaches500].sort(), preserved);
});

// --- SEC-02 ---
test("SEC-02 oracle: leaderboard_materialization stores verified/audited runs_public rows, fails closed when missing by default, and rejects NULL->0 coercion", async () => {
  const db = new DatabaseSync(":memory:");
  try {
    db.exec(`CREATE TABLE runs_public (run_id TEXT PRIMARY KEY, owner TEXT NOT NULL, app_id TEXT NOT NULL, trust TEXT NOT NULL, score REAL)`);
    db.prepare("INSERT INTO runs_public VALUES(?,?,?,?,?)").run("run_verified_01", OWNER_64, "rally", "verified", 100);
    db.prepare("INSERT INTO runs_public VALUES(?,?,?,?,?)").run("run_audited_01", OWNER_64_B, "rally", "audited", 250);
    db.prepare("INSERT INTO runs_public VALUES(?,?,?,?,?)").run("run_null_01", OWNER_64, "rally", "verified", null);
    const d1 = wrapD1(db);
    const handlers = createDefaultQueueHandlers({ GRAPH: d1 });
    const store = createD1IdempotencyStore(d1);
    const now = Date.now();
    await consumeQueueBatch(
      {
        messages: [
          makeQueueMsg({ version: "id.queue/v1", kind: "leaderboard_materialization", dedupKey: "k1", enqueuedAt: now, payload: { runId: "run_verified_01", appId: "rally", board: "classic", owner: OWNER_64, score: 100, trust: "verified" } }),
          makeQueueMsg({ version: "id.queue/v1", kind: "leaderboard_materialization", dedupKey: "k2", enqueuedAt: now, payload: { runId: "run_audited_01", appId: "rally", board: "classic", owner: OWNER_64_B, score: 250, trust: "audited" } }),
          makeQueueMsg({ version: "id.queue/v1", kind: "leaderboard_materialization", dedupKey: "k3", enqueuedAt: now, payload: { runId: "run_uncorr_01", appId: "rally", board: "classic", owner: OWNER_64, score: 50, trust: "audited" } }),
          makeQueueMsg({ version: "id.queue/v1", kind: "leaderboard_materialization", dedupKey: "k4", enqueuedAt: now, payload: { runId: "run_optout_01", appId: "rally", board: "classic", owner: OWNER_64, score: 50, trust: "audited", requireAuthoritativeRun: false } }),
          makeQueueMsg({ version: "id.queue/v1", kind: "leaderboard_materialization", dedupKey: "k5", enqueuedAt: now, payload: { runId: "run_null_01", appId: "rally", board: "classic", owner: OWNER_64, score: 0, trust: "verified" } }),
        ],
      },
      { GRAPH: d1 },
      handlers,
      { store },
    );
    const rows = new Map(db.prepare("SELECT run_id, trust FROM leaderboard_snapshots").all().map((r) => [r.run_id, r.trust]));
    assert.equal(rows.get("run_verified_01"), "verified");
    assert.equal(rows.get("run_audited_01"), "audited");
    assert.equal(rows.has("run_uncorr_01"), false, "missing runs_public row must fail closed by default");
    assert.equal(rows.get("run_optout_01"), "verified", "explicit requireAuthoritativeRun: false never elevates to audited");
    assert.equal(rows.has("run_null_01"), false, "NULL runs_public.score must not coerce to 0");
    assert.throws(() =>
      db.prepare("INSERT INTO leaderboard_snapshots VALUES('bad_sr','rally','classic',?,1,NULL,'self_reported',1,1)").run(OWNER_64),
    );
  } finally {
    db.close();
  }
});

// --- SEC-03 & SEC-04 ---
test("SEC-03/SEC-04 oracle: canonical 8-alias Pool exclusion agrees across pool-id, league, store, queues, runs, and SQL CHECK", async () => {
  assert.equal(POOL_EXCLUDED_IDS.length, 8);
  assert.deepEqual([...EXCLUDED_LEADERBOARD_IDS].sort(), [...POOL_EXCLUDED_IDS].sort());

  const obfuscated = [
    ...POOL_EXCLUDED_IDS,
    "POOL",
    "super:backroom:pool",
    "super.backroom/pool",
    "super_backroom\\pool",
    "super\u200bbackroom\u00adpool",
    "ｐｏｏｌ",
    "super\u200cbackroom\u200dpool\u200btable",
    "%252525252525252570%25252525252525256f%25252525252525256f%25252525252525256c",
    "bad%ZZ",
  ];
  for (const val of obfuscated) {
    assert.equal(isPoolExcluded(val), true, `pool-id missed ${JSON.stringify(val)}`);
    assert.equal(leagueIsPoolExcluded(val), true, `league missed ${JSON.stringify(val)}`);
    assert.equal(isLeaderboardExcluded(val), true, `store missed ${JSON.stringify(val)}`);
    assert.equal(isPoolAppId(val), true, `queues missed ${JSON.stringify(val)}`);
    assert.equal(mergeShardStandings([[{ appId: val, playerId: "p1", score: 100, trust: "verified" }]]).length, 0);
  }
  assert.equal(normalizePoolToken("super:backroom:pool"), "super-backroom-pool");
  assert.equal(normalizeScopeToken("super:backroom:pool"), "super-backroom-pool");
  for (const allowed of ["pool-chemistry", "bricks", "rally", "pool-tournament-not-backroom"]) {
    assert.equal(isPoolExcluded(allowed), false, `false positive on ${allowed}`);
    assert.equal(leagueIsPoolExcluded(allowed), false);
    assert.equal(isLeaderboardExcluded(allowed), false);
    assert.equal(isPoolAppId(allowed), false);
  }
  // Lone surrogates fail closed; display names containing literal "%" are NOT falsely excluded.
  assert.equal(isPoolExcluded("pool\ud800"), true);
  assert.equal(isPoolExcluded("safe\ud800"), true);
  assert.equal(isPoolExcluded("100% Bricks", { failClosedPercent: false }), false);
  const hundred = discoverApp({ id: "hundred-bricks", name: "100% Bricks", kind: "app", programKind: "roc-web-wasm", platforms: { supported: ["roc-web-wasm"] } });
  assert.equal(hundred.leaderboardSupport.excluded, false);
  // Confirm runs.mjs delegates directly to shared pool-id.mjs.
  const runsSrc = readFileSync(resolve(PKG_DIR, "src/runs.mjs"), "utf8");
  assert.match(runsSrc, /import \{ isPoolExcluded as isPoolApp \} from "\.\/pool-id\.mjs"/);

  // Confirm SQL CHECK refuses ALL 8 canonical pool aliases.
  const db = new DatabaseSync(":memory:");
  try {
    const d1 = wrapD1(db);
    const handlers = createDefaultQueueHandlers({ GRAPH: d1 });
    await handlers.leaderboard_materialization(
      { runId: "run_seed_ok_1", appId: "rally", board: "classic", owner: OWNER_64, score: 10, trust: "verified" },
      { nowMs: 1 },
    );
    for (const alias of POOL_EXCLUDED_IDS) {
      assert.throws(
        () => db.prepare("INSERT INTO leaderboard_snapshots VALUES(?,?,'classic',?,10,NULL,'verified',1,1)").run("bad_" + alias, alias, OWNER_64),
        `SQL CHECK must reject alias ${alias}`,
      );
    }
  } finally {
    db.close();
  }
});

// --- SEC-05 ---
test("SEC-05 oracle: starterResponse 308-redirects /try/super/index.html and /try/player/index.html preserving query string", async () => {
  try {
    const built = await esbuild.build({
      entryPoints: [resolve(PKG_DIR, "src/starter.ts")],
      bundle: true,
      format: "esm",
      platform: "browser",
      write: false,
    });
    const modUrl = "data:text/javascript;base64," + Buffer.from(built.outputFiles[0].text).toString("base64");
    const { starterResponse } = await import(modUrl);
    const assets = { fetch: async () => new Response("should-not-fetch", { status: 200 }) };

    for (const [from, to] of [
      ["https://launch.test/try/super/index.html?place=u-123&foo=bar", "https://launch.test/try/super/?place=u-123&foo=bar"],
      ["https://launch.test/try/player/index.html?app=bricks&seed=7", "https://launch.test/try/player/?app=bricks&seed=7"],
    ]) {
      const res = await starterResponse(new Request(from), assets);
      assert.equal(res.status, 308);
      assert.equal(res.headers.get("location"), to);
    }
  } finally {
    await esbuild.stop();
  }
});

// --- SEC-06 ---
test("SEC-06 oracle: player/run-trail.mjs uses zero style.cssText and player/player.css defines all 3 classes", () => {
  const trailSrc = readFileSync(resolve(PKG_DIR, "player/run-trail.mjs"), "utf8");
  const cssSrc = readFileSync(resolve(PKG_DIR, "player/player.css"), "utf8");
  assert.equal(/style\.cssText/.test(trailSrc), false, "run-trail.mjs must have zero style.cssText assignments");
  for (const cls of [".run-trail-dialog", ".run-trail-timeline", ".run-trail-art"]) {
    assert.ok(cssSrc.includes(cls), `player.css missing ${cls}`);
  }
});

// --- SEC-07 ---
test("SEC-07 oracle: community/panel.mjs roomRequest attaches HTTP error.status for 400/401/403", async () => {
  const prevFetch = globalThis.fetch;
  try {
    for (const status of [400, 401, 403]) {
      globalThis.fetch = async () => new Response(JSON.stringify({ error: "denied" }), { status, headers: { "content-type": "application/json" } });
      const ac = new AbortController();
      await assert.rejects(
        () => roomRequest(() => true, ac.signal, "chat", null, { viewer: OWNER_32, text: "hi", nonce: "n1" }),
        (err) => err.status === status && err.accountChanged === (status === 401),
      );
    }
  } finally {
    globalThis.fetch = prevFetch;
  }
  const panelSrc = readFileSync(resolve(PKG_DIR, "community/panel.mjs"), "utf8");
  assert.match(panelSrc, /if \(!sendError\?\.status && !pending\.imageData && !pending\.image\)/);
  assert.match(panelSrc, /flushErr\.status !== 408 && flushErr\.status !== 429/);

  // Behavioral check against the production outbox flush block: 401/408/429/5xx stay queued; 400 drops; missing nonces never collide.
  const flushStart = panelSrc.indexOf('if (viewer && (typeof navigator !== "object" || navigator.onLine !== false)) {');
  const flushEnd = panelSrc.indexOf('if (!incremental) status.textContent =', flushStart);
  assert.ok(flushStart > 0 && flushEnd > flushStart);
  const flushBlock = `(async () => { ${panelSrc.slice(flushStart, flushEnd)} })()`;
  const runFlush = async (entries, statusFor) => {
    const map = new Map([["id.launchpad.outbox.v1", JSON.stringify(entries)]]);
    await vm.runInNewContext(flushBlock, {
      viewer: OWNER_32,
      room: "chat",
      posted: false,
      navigator: { onLine: true },
      localStorage: { getItem: (k) => map.get(k) ?? null, setItem: (k, v) => map.set(k, String(v)) },
      request: async (_r, _s, payload) => {
        const err = typeof statusFor === "function" ? statusFor(payload) : statusFor[payload.nonce];
        if (!err) return;
        throw typeof err === "number" ? Object.assign(new Error("err"), { status: err }) : Object.assign(new Error("err"), err);
      },
      Set, Array, JSON,
    });
    return JSON.parse(map.get("id.launchpad.outbox.v1") || "[]");
  };
  const mk = (nonce, text = "hi") => ({ kind: "public", room: "chat", viewer: OWNER_32, payload: nonce === undefined ? { text } : { nonce, text } });
  assert.deepEqual((await runFlush([mk("n400"), mk("n429")], { n400: 400, n429: 429 })).map((x) => x.payload.nonce), ["n429"]);
  assert.deepEqual((await runFlush([mk("n408"), mk("n400")], { n408: 408, n400: 400 })).map((x) => x.payload.nonce), ["n408", "n400"]);
  assert.deepEqual((await runFlush([mk("n401"), mk("n400")], { n401: { status: 401, accountChanged: true }, n400: 400 })).map((x) => x.payload.nonce), ["n401", "n400"]);
  assert.deepEqual((await runFlush([mk("n401b"), mk("n400")], { n401b: 401, n400: 400 })).map((x) => x.payload.nonce), ["n401b", "n400"]);
  // Two entries missing payload.nonce (undefined): 400 drops only the first, 500 keeps the second.
  const noNonceRem = await runFlush([mk(undefined, "bad-400"), mk(undefined, "retry-500")], (payload) => (payload.text === "bad-400" ? 400 : 500));
  assert.deepEqual(noNonceRem.map((x) => x.payload.text), ["retry-500"]);
});

// --- SEC-08 ---
test("SEC-08 oracle: PBKDF2 random salt uniqueness, legacy SHA-256 compat, and DO-persisted brute-force lockout across reconnects", async (t) => {
  const h1 = await hashPasswordPbkdf2("maple-leaf");
  const h2 = await hashPasswordPbkdf2("maple-leaf");
  assert.match(h1, /^pbkdf2-sha256\$100000\$[a-f0-9]{32}\$[a-f0-9]{64}$/);
  assert.notEqual(h1, h2, "each PBKDF2 hash must use a fresh random salt");
  assert.equal(await verifyPasswordAsync("maple-leaf", h1), true);
  assert.equal(await verifyPasswordAsync("wrong-pass", h1), false);
  const legacy = hashPassword("maple-leaf");
  assert.match(legacy, /^[a-f0-9]{64}$/);
  assert.equal(await verifyPasswordAsync("maple-leaf", legacy), true);
  assert.equal(await verifyPasswordAsync("wrong-pass", legacy), false);

  const policy = { owner: OWNER_32, name: "P", public: true, rev: 0, allow: [], block: [], epoch: 0, hash: null, pwEpoch: 1, passwordHash: h1, minCoins: 100 };
  assert.equal((await evaluateAccessAsync(policy, VISITOR_32, { password: "wrong" }, { coinBalance: () => 0 })).reason, "password_invalid");
  assert.equal((await evaluateAccessAsync(policy, VISITOR_32, { password: "maple-leaf" }, { coinBalance: () => 0 })).reason, "coins_required");

  // Cross-reconnect brute-force throttle in SuperWorld (persisted in place_pw_attempts)
  const { db, sql, transactionSync } = makeSqliteStorage();
  t.after(() => db.close());
  const peers = [];
  const world = new SuperWorld({ storage: { sql, transactionSync }, getWebSockets: () => peers });
  const ownerWs = makeSocket(OWNER_32, OWNER_32);
  peers.push(ownerWs);
  await world.webSocketMessage(ownerWs, JSON.stringify({ type: "hi", key: "a".repeat(36), place: OWNER_32, expected: OWNER_32, reasons: 1 }));
  await world.webSocketMessage(ownerWs, JSON.stringify({ type: "place", request: 1, op: "configure", rev: 0, name: "Vault", public: true, allow: [], block: [] }));
  await world.webSocketMessage(ownerWs, JSON.stringify({ type: "place", request: 2, op: "setPassword", rev: 1, password: "correct-horse" }));

  const stored = JSON.parse(sql.exec("SELECT policy FROM place_settings WHERE id=1")[0].policy);
  assert.match(stored.passwordHash, /^pbkdf2-sha256\$100000\$/);

  for (let i = 0; i < 3; i++) {
    const ws = makeSocket(VISITOR_32, OWNER_32);
    await world.webSocketMessage(ws, JSON.stringify({ type: "hi", key: "b".repeat(36), place: OWNER_32, expected: VISITOR_32, password: "bad-" + i, reasons: 1 }));
    assert.equal(ws.code, 4004);
    assert.equal(ws.packets[0].reason, "password_invalid");
  }
  const [attemptRow] = sql.exec("SELECT fails, locked_until FROM place_pw_attempts WHERE place=? AND actor=?", OWNER_32, VISITOR_32);
  assert.equal(attemptRow.fails, 3);
  assert.ok(attemptRow.locked_until > Date.now());

  // Even the RIGHT password on a fresh reconnect socket is refused while locked out.
  const lockedWs = makeSocket(VISITOR_32, OWNER_32);
  await world.webSocketMessage(lockedWs, JSON.stringify({ type: "hi", key: "c".repeat(36), place: OWNER_32, expected: VISITOR_32, password: "correct-horse", reasons: 1 }));
  assert.equal(lockedWs.code, 4004);
  assert.equal(lockedWs.packets[0].reason, "password_invalid");

  // Once backoff expires, valid password succeeds and clears attempts.
  sql.exec("UPDATE place_pw_attempts SET locked_until=? WHERE place=? AND actor=?", Date.now() - 10, OWNER_32, VISITOR_32);
  const okWs = makeSocket(VISITOR_32, OWNER_32);
  await world.webSocketMessage(okWs, JSON.stringify({ type: "hi", key: "d".repeat(36), place: OWNER_32, expected: VISITOR_32, password: "correct-horse", reasons: 1 }));
  assert.equal(okWs.readyState, 1);
  assert.equal(sql.exec("SELECT COUNT(*) AS n FROM place_pw_attempts WHERE place=? AND actor=?", OWNER_32, VISITOR_32)[0].n, 0);

  // Stale rev in setPassword returns error BEFORE invoking PBKDF2 deriveBits.
  const origDerive = crypto.subtle.deriveBits.bind(crypto.subtle);
  let deriveCalls = 0;
  let activeDerives = 0;
  let maxConcurrentDerives = 0;
  let onDeriveStart = null;
  crypto.subtle.deriveBits = async (...args) => {
    deriveCalls++;
    activeDerives++;
    if (activeDerives > maxConcurrentDerives) maxConcurrentDerives = activeDerives;
    try {
      if (onDeriveStart) await onDeriveStart();
      return await origDerive(...args);
    } finally {
      activeDerives--;
    }
  };
  try {
    deriveCalls = 0;
    await world.webSocketMessage(ownerWs, JSON.stringify({ type: "place", request: 3, op: "setPassword", rev: 0, password: "ignored-password" }));
    assert.equal(deriveCalls, 0, "stale setPassword rev must not invoke PBKDF2");
    assert.match(ownerWs.packets.at(-1).error, /Settings changed/);

    // 8 concurrent hi frames for the same (place, actor) allow at most 1 in-flight PBKDF2 derive.
    deriveCalls = 0;
    activeDerives = 0;
    maxConcurrentDerives = 0;
    let release;
    const gate = new Promise((r) => { release = r; });
    onDeriveStart = async () => { onDeriveStart = null; await gate; };
    const burst = Array.from({ length: 8 }, () => makeSocket(VISITOR_32, OWNER_32));
    const promises = burst.map((ws, i) =>
      world.webSocketMessage(ws, JSON.stringify({ type: "hi", key: String(i).repeat(36), place: OWNER_32, expected: VISITOR_32, password: "wrong", reasons: 1 })),
    );
    await new Promise((r) => setTimeout(r, 20));
    release();
    await Promise.all(promises);
    assert.equal(maxConcurrentDerives, 1, "at most 1 concurrent PBKDF2 derive per (place, actor)");
    assert.equal(deriveCalls, 1, "7 extra concurrent hi frames must be denied before await");
    for (const ws of burst) {
      assert.equal(ws.code, 4004);
      assert.equal(ws.packets[0].reason, "password_invalid");
    }
    assert.equal(world._pwInFlight.size, 0, "in-flight guard must always clean up in finally");
    assert.equal(sql.exec("SELECT fails FROM place_pw_attempts WHERE place=? AND actor=?", OWNER_32, VISITOR_32)[0].fails, 1);

    // Non-password policy mutation during PBKDF2 await is enforced synchronously without extra PBKDF2.
    sql.exec("DELETE FROM place_pw_attempts WHERE place=? AND actor=?", OWNER_32, VISITOR_32);
    deriveCalls = 0;
    onDeriveStart = async () => {
      onDeriveStart = null;
      const cur = JSON.parse(sql.exec("SELECT policy FROM place_settings WHERE id=1")[0].policy);
      sql.exec("UPDATE place_settings SET policy=? WHERE id=1", JSON.stringify({ ...cur, block: [VISITOR_32] }));
    };
    const toctouWs = makeSocket(VISITOR_32, OWNER_32);
    await world.webSocketMessage(toctouWs, JSON.stringify({ type: "hi", key: "e".repeat(36), place: OWNER_32, expected: VISITOR_32, password: "correct-horse", reasons: 1 }));
    assert.equal(deriveCalls, 1, "non-password policy TOCTOU re-check must not re-run PBKDF2");
    assert.equal(toctouWs.code, 4004);
    assert.equal(toctouWs.packets[0].reason, "blocked");
  } finally {
    crypto.subtle.deriveBits = origDerive;
  }

  // 257 single-fail sybil actors must NEVER evict an active locked attacker.
  const now = Date.now();
  sql.exec("DELETE FROM place_pw_attempts");
  world._recordPasswordFailure(OWNER_32, VISITOR_32, now);
  world._recordPasswordFailure(OWNER_32, VISITOR_32, now);
  world._recordPasswordFailure(OWNER_32, VISITOR_32, now);
  assert.equal(world._isPasswordLocked(OWNER_32, VISITOR_32, now), true);
  for (let i = 0; i < 257; i++) {
    world._recordPasswordFailure(OWNER_32, "u-" + i.toString(16).padStart(32, "0"), now + 1);
  }
  assert.equal(world._isPasswordLocked(OWNER_32, VISITOR_32, now + 1), true, "sybil single-fails must never evict active locked attacker");

  // B1a: 256 locked sybils + actor #257 failing 3x must NOT self-evict; 4th right-password attempt returns 4004.
  const b1Now = Date.now();
  sql.exec("DELETE FROM place_pw_attempts");
  for (let i = 0; i < 256; i++) {
    sql.exec(
      "INSERT INTO place_pw_attempts(place,actor,fails,locked_until,updated_at) VALUES(?,?,?,?,?)",
      OWNER_32, "u-" + (0x1000 + i).toString(16).padStart(32, "0"), 3, b1Now + 60000, b1Now,
    );
  }
  const actor257 = "u-" + "f".repeat(32);
  for (let i = 0; i < 3; i++) {
    const ws = makeSocket(actor257, OWNER_32);
    await world.webSocketMessage(ws, JSON.stringify({ type: "hi", key: "7".repeat(36), place: OWNER_32, expected: actor257, password: "bad-" + i, reasons: 1 }));
    assert.equal(ws.code, 4004);
    assert.equal(ws.packets[0].reason, "password_invalid");
  }
  assert.equal(world._isPasswordLocked(OWNER_32, actor257, Date.now()), true, "actor #257 must lock after 3 failures despite 256 locked sybils");
  const actor257Right = makeSocket(actor257, OWNER_32);
  await world.webSocketMessage(actor257Right, JSON.stringify({ type: "hi", key: "8".repeat(36), place: OWNER_32, expected: actor257, password: "correct-horse", reasons: 1 }));
  assert.equal(actor257Right.code, 4004);
  assert.equal(actor257Right.packets[0].reason, "password_invalid");

  // B1b: 255 expired fails=3 rows + 2 fresh fails=1 rows -> expired rows evicted first, both fresh rows kept.
  sql.exec("DELETE FROM place_pw_attempts");
  for (let i = 0; i < 255; i++) {
    sql.exec(
      "INSERT INTO place_pw_attempts(place,actor,fails,locked_until,updated_at) VALUES(?,?,?,?,?)",
      OWNER_32, "u-" + (0x2000 + i).toString(16).padStart(32, "0"), 3, b1Now - 3600000, b1Now - 3600001,
    );
  }
  const freshA = "u-" + "d".repeat(32);
  const freshB = "u-" + "e".repeat(32);
  world._recordPasswordFailure(OWNER_32, freshA, b1Now);
  world._recordPasswordFailure(OWNER_32, freshB, b1Now);
  const freshRows = sql.exec("SELECT actor, fails FROM place_pw_attempts ORDER BY actor ASC");
  assert.deepEqual(freshRows.map((r) => [r.actor, r.fails]), [[freshA, 1], [freshB, 1]]);

  // B1c: 1,025 locked rows (older 12-fail vs newer 3-fail) -> capped at 1024 and 12-fail remains locked.
  sql.exec("DELETE FROM place_pw_attempts");
  const old12 = "u-" + "c".repeat(32);
  sql.exec(
    "INSERT INTO place_pw_attempts(place,actor,fails,locked_until,updated_at) VALUES(?,?,?,?,?)",
    OWNER_32, old12, 12, b1Now + 300000, b1Now - 10000,
  );
  for (let i = 0; i < 1023; i++) {
    sql.exec(
      "INSERT INTO place_pw_attempts(place,actor,fails,locked_until,updated_at) VALUES(?,?,?,?,?)",
      OWNER_32, "u-" + (0x3000 + i).toString(16).padStart(32, "0"), 3, b1Now + 1000, b1Now - 1000,
    );
  }
  const newestLocked = "u-" + "9".repeat(32);
  world._recordPasswordFailure(OWNER_32, newestLocked, b1Now);
  world._recordPasswordFailure(OWNER_32, newestLocked, b1Now);
  world._recordPasswordFailure(OWNER_32, newestLocked, b1Now);
  assert.equal(sql.exec("SELECT COUNT(*) AS n FROM place_pw_attempts")[0].n, 1024);
  assert.equal(world._isPasswordLocked(OWNER_32, old12, b1Now), true, "older 12-fail lockout must survive >1024 cap eviction");
  assert.equal(world._isPasswordLocked(OWNER_32, newestLocked, b1Now), true, "newly failing actor must not be self-evicted");
});

// --- SEC-09 ---
test("SEC-09 oracle: src/public.ts serves /try/player/cabinet-sw.js with text/javascript and Cache-Control: no-cache", () => {
  const pubSrc = readFileSync(resolve(PKG_DIR, "src/public.ts"), "utf8");
  assert.match(
    pubSrc,
    /else if \(url\.pathname === "\/try\/player\/cabinet-sw\.js"\) \{\s*headers\.set\("Content-Type", "text\/javascript"\);\s*headers\.set\("Cache-Control", "no-cache"\);/,
  );
});

// --- RT-01 ---
test("RT-01 oracle: super/main.mjs badge draw loop invokes marks.drawMark for empty emote with valid badge and skips blank tag fallback", () => {
  const mainSrc = readFileSync(resolve(PKG_DIR, "super/main.mjs"), "utf8");
  const anchor = mainSrc.indexOf("const trophy=p.emote==='trophy'");
  const start = mainSrc.lastIndexOf("for(const p of visibleActors){", anchor);
  const end = mainSrc.indexOf("canvas.dataset.x=", anchor);
  assert.ok(anchor > 0 && start > 0 && end > start);
  const loopSrc = mainSrc.slice(start, end);

  const runLoop = (marks, actors) => {
    const drawn = [];
    const tags = [];
    const placedBoxes = [];
    const ctx = { save() {}, restore() {} };
    vm.runInNewContext(loopSrc, {
      visibleActors: actors,
      stickers: ["👋"],
      marks,
      tag: (...args) => tags.push(args),
      placeLabel: (_x, _y, w, h) => {
        const box = { x: 0, top: 0, w, h };
        placedBoxes.push(box);
        return box;
      },
      labelView: {},
      placed: [],
      ctx,
      player: { id: "self" },
      resolveSyncState: () => "live",
      api: { online: () => true },
      applyGrayscale() {},
      time: 0,
      reduced: false,
      drawn,
    });
    return { drawn, tags, placedBoxes };
  };

  const actor = { id: "a1", x: 0, y: 0, jump: 0, emote: "", badge: { id: "arcade_champion", proofId: "proof-1" } };
  const drawn = [];
  const resWithMarks = runLoop({ isValidBadge, drawMark: (_c, p, box) => drawn.push({ id: p.id, w: box.w, h: box.h }) }, [actor]);
  assert.deepEqual(drawn, [{ id: "a1", w: 112, h: 45 }]);
  assert.equal(resWithMarks.tags.length, 0);

  // Invalid badges (whitespace proof, pool proof, unknown id) must NOT allocate a 112x45 box in placed.
  for (const badBadge of [
    { id: "arcade_champion", proofId: "   " },
    { id: "arcade_champion", proofId: "pool-proof-1" },
    { id: "nonexistent_badge", proofId: "proof-1" },
  ]) {
    const resBad = runLoop({ isValidBadge, drawMark() {} }, [{ id: "bad", x: 0, y: 0, jump: 0, emote: "", badge: badBadge }]);
    assert.equal(resBad.placedBoxes.length, 0, `invalid badge must not allocate label box: ${JSON.stringify(badBadge)}`);
  }

  const resWithoutMarks = runLoop(null, [actor]);
  assert.equal(resWithoutMarks.tags.length, 0, "must not draw blank tag when marks is unavailable and emote is empty");

  const resNoMarksWave = runLoop(null, [{ ...actor, emote: "wave" }]);
  assert.equal(resNoMarksWave.tags.length, 0, "must not leak non-sticker emote tag when marks is unavailable and badge is present");
});

// --- RT-02 ---
test("RT-02 oracle: forged chess history cannot drop prior entries or spoof actor/at", async (t) => {
  const s0 = tableStart();
  const e4 = move(s0.chess, legal(s0.chess).find((m) => m.from === 52 && m.to === 36));
  const h1 = { actor: "alice", at: 1000, kind: "move", mode: "chess", move: [52, 36] };
  const s1 = { mode: "chess", chess: e4, checkers: s0.checkers, history: [h1] };
  const e5 = move(e4, legal(e4).find((m) => m.from === 12 && m.to === 28));
  const h2 = { actor: "bob", at: 2000, kind: "move", mode: "chess", move: [12, 28] };
  // Direct tableTransition rejects dropped or spoofed prior entry.
  assert.equal(tableTransition("chess", s1, { mode: "chess", chess: e5, checkers: s0.checkers, history: [h2] }), null);
  assert.equal(tableTransition("chess", s1, { mode: "chess", chess: e5, checkers: s0.checkers, history: [{ ...h1, actor: "evil" }, h2] }), null);
  assert.equal(tableTransition("chess", s1, { mode: "chess", chess: e5, checkers: s0.checkers, history: [{ ...h1, at: 0 }, h2] }), null);

  // Server SuperWorld ignores forged client history and appends authoritative { actor: p.id, at: now }.
  const { db, sql, transactionSync } = makeSqliteStorage();
  t.after(() => db.close());
  const peers = [];
  const world = new SuperWorld({ storage: { sql, transactionSync }, getWebSockets: () => peers });
  const ws = makeSocket();
  peers.push(ws);
  await world.webSocketMessage(ws, JSON.stringify({ type: "hi", key: "1".repeat(36) }));
  const actorId = ws.packets[0].player.id;
  // Place player adjacent to the chess table fixture.
  const chessObj = floor({ read: () => false, catalog: [] }).objects.find((o) => o.kind === "chess");
  const att = ws.deserializeAttachment();
  att.player.x = chessObj.x;
  att.player.y = chessObj.y + 40;
  ws.serializeAttachment(att);

  await world.webSocketMessage(ws, JSON.stringify({
    type: "edit", key: "chess", rev: 0,
    value: { mode: "chess", chess: e4, checkers: s0.checkers, history: [{ actor: "spoofed-admin", at: 1, kind: "move", mode: "chess", move: [52, 36] }] },
  }));
  const stored1 = JSON.parse(sql.exec("SELECT value FROM fixtures WHERE key='chess'")[0].value);
  assert.equal(stored1.history.length, 1);
  assert.equal(stored1.history[0].actor, actorId);
  assert.ok(stored1.history[0].at > 1000);

  await world.webSocketMessage(ws, JSON.stringify({
    type: "edit", key: "chess", rev: 1,
    value: { mode: "chess", chess: e5, checkers: s0.checkers, history: [] },
  }));
  const stored2 = JSON.parse(sql.exec("SELECT value FROM fixtures WHERE key='chess'")[0].value);
  assert.equal(stored2.history.length, 2, "forged empty history must never erase prior server entry");
  assert.equal(stored2.history[0].actor, actorId);
  assert.equal(stored2.history[1].actor, actorId);

  // Legacy chess move and reset on a dual table must STILL append attributed history entries.
  const nf3 = move(e5, legal(e5).find((m) => m.from === 62 && m.to === 45));
  await world.webSocketMessage(ws, JSON.stringify({ type: "edit", key: "chess", rev: 2, value: nf3 }));
  const stored3 = JSON.parse(sql.exec("SELECT value FROM fixtures WHERE key='chess'")[0].value);
  assert.equal(stored3.history.length, 3, "legacy chess move on dual table must append history");
  assert.equal(stored3.history[2].actor, actorId);
  assert.equal(stored3.history[2].kind, "move");
  assert.equal(stored3.history[2].mode, "chess");

  await world.webSocketMessage(ws, JSON.stringify({ type: "edit", key: "chess", rev: 3, value: chessStart() }));
  const stored4 = JSON.parse(sql.exec("SELECT value FROM fixtures WHERE key='chess'")[0].value);
  assert.equal(stored4.history.length, 4, "legacy chess reset on dual table must append history");
  assert.equal(stored4.history[3].actor, actorId);
  assert.equal(stored4.history[3].kind, "reset");
  assert.equal(stored4.history[3].mode, "chess");

  await world.webSocketMessage(ws, JSON.stringify({ type: "edit", key: "chess", rev: 4, value: { ...chessStart(), flipped: true } }));
  const stored5 = JSON.parse(sql.exec("SELECT value FROM fixtures WHERE key='chess'")[0].value);
  assert.equal(stored5.history.length, 5, "legacy chess flip on dual table must append history");
  assert.equal(stored5.history[4].actor, actorId);
  assert.equal(stored5.history[4].kind, "flip");
  assert.equal(stored5.history[4].mode, "chess");
  assert.equal(stored5.history[4].move, null);
});

// --- RT-03 ---
test("RT-03 oracle: controls.check rejects occluded switch toggles across Arcade/Backroom/Den walls while allowing opening a closed shutter directly in front of it", () => {
  const c = controls((_k, f) => f);
  assert.equal(c.check("breakroom", true, { x: -92, y: 1170 }, []), "Move closer to the control");
  assert.equal(c.check("arcade", true, { x: -424, y: 1780 }, []), "Move closer to the control");
  assert.equal(c.check("den", true, { x: 1850, y: 1260 }, []), "Move closer to the control");

  // Closed breakroom shutter must remain openable directly from (-110, 1310) (T4-WT-14)
  // while still rejecting occluded (-92, 1170) across the Arcade/Backroom wall.
  const cClosed = controls((k, f) => (k === "breakroom" ? true : f));
  assert.equal(cClosed.check("breakroom", false, { x: -110, y: 1310 }, []), "");
  assert.equal(cClosed.check("breakroom", false, { x: -92, y: 1170 }, []), "Move closer to the control");
});

// --- RT-04 ---
test("RT-04 oracle: super/sync.mjs forwards m.channel to api.message", () => {
  const prevWS = globalThis.WebSocket;
  const prevWin = globalThis.window;
  const prevLoc = globalThis.location;
  const prevNav = globalThis.navigator;
  let wsInstance = null;
  const received = [];
  class FakeWS {
    constructor() {
      this.readyState = 1;
      wsInstance = this;
    }
    send() {}
    close() { this.readyState = 3; }
  }
  globalThis.WebSocket = FakeWS;
  globalThis.location = { href: "https://launch.test/try/super/", origin: "https://launch.test", protocol: "https:", host: "launch.test", search: "" };
  globalThis.window = { addEventListener() {}, removeEventListener() {}, location: globalThis.location };
  Object.defineProperty(globalThis, "navigator", { configurable: true, value: { onLine: true } });
  const conn = connect({
    player: { ...spawn, name: "Listener" },
    owner: () => "guest",
    local: (k, d) => (k === "visitor.v1" ? "9".repeat(36) : d),
    save() {},
    say() {},
    message: (player, text, seq, proof, channel) => received.push({ id: player.id, text, seq, proof, channel }),
  });
  try {
    assert.ok(wsInstance);
    wsInstance.onmessage({
      data: JSON.stringify({
        type: "welcome",
        player: { id: "self", x: spawn.x, y: spawn.y, name: "Listener" },
        n: 0,
        state: {},
        people: [],
        at: Date.now(),
      }),
    });
    wsInstance.onmessage({
      data: JSON.stringify({ type: "chat", player: { id: "peer-1", name: "Alice" }, text: "psst", seq: 7, proof: null, channel: "whisper" }),
    });
    assert.deepEqual(received, [{ id: "peer-1", text: "psst", seq: 7, proof: null, channel: "whisper" }]);
  } finally {
    conn.stop();
    globalThis.WebSocket = prevWS;
    globalThis.window = prevWin;
    globalThis.location = prevLoc;
    Object.defineProperty(globalThis, "navigator", { configurable: true, value: prevNav });
  }
});

// --- RT-05, RT-06, RT-07 ---
test("RT-05/06/07 oracle: breakroom ballMask bit 10, airborne Warehouse wall crossing z>100, and 1750px wall cull radius", () => {
  // RT-05: mask 2047 accepted, 2048 rejected
  const now = Date.now();
  assert.equal(allowedEdit("ball0", { x: 0, y: 300, z: 0, vx: 100, vy: 0, vz: 0, t: now, mask: 2047 }, 0, 0, []), "");
  assert.ok(allowedEdit("ball0", { x: 0, y: 300, z: 0, vx: 100, vy: 0, vz: 0, t: now, mask: 2048 }, 0, 0, []));
  const objsOpen = floor({ read: (k, f) => (k === "breakroom" ? false : f), catalog: [] }).objects;
  const objsClosed = floor({ read: (k, f) => (k === "breakroom" ? true : f), catalog: [] }).objects;
  const start = { x: -120, y: 1310, z: 10, vx: 300, vy: 0, vz: 54, t: now, mask: 1024 };
  assert.deepEqual(trajectory(start, objsOpen).frames, trajectory(start, objsClosed).frames);

  // RT-06: airborne ball with z > 100 crosses -WAREHOUSE_HALF_W unobstructed
  const lob = { x: -1050, y: 240, z: 150, vx: -480, vy: -300, vz: 325, t: now, mask: 0 };
  const lobFrames = trajectory(lob, objsOpen).frames;
  const crossed = lobFrames.find((f) => f.x < -WAREHOUSE_HALF_W && f.y < 220 && f.z > 100);
  assert.ok(crossed, "airborne ball must cross -WAREHOUSE_HALF_W while z > 100");
  assert.ok(crossed.vx < 0, "airborne ball must not bounce east off invisible wall above z=100");

  // RT-07: max-speed lobbed kick from x=0 reaches and stops against wall at x=+/-1120 (within 1750px cull radius)
  const wallPos = { kind: "wall", x: 1120, y: 400, w: 20, h: 200, solid: true };
  const fastPos = trajectory({ x: 0, y: 400, z: 0, vx: 800, vy: 0, vz: 325, t: now, mask: 0 }, [wallPos]).frames;
  const maxX = Math.max(...fastPos.map((f) => f.x));
  assert.ok(maxX > 1000 && maxX <= 1110, `expected ball to reach and stop at wall x=1120, got maxX=${maxX}`);

  const wallNeg = { kind: "wall", x: -1120, y: 400, w: 20, h: 200, solid: true };
  const fastNeg = trajectory({ x: 0, y: 400, z: 0, vx: -800, vy: 0, vz: 325, t: now, mask: 0 }, [wallNeg]).frames;
  const minX = Math.min(...fastNeg.map((f) => f.x));
  assert.ok(minX < -1000 && minX >= -1110, `expected ball to reach and stop at wall x=-1120, got minX=${minX}`);
});

// --- RT-08 ---
test("RT-08 oracle: walking or sprinting east from (-71, 1310) when arcade is closed exits pad cleanly in play.mjs and world.mjs", () => {
  const read = (k, f) => (k === "arcade" ? true : k === "breakroom" ? false : f);
  const objects = floor({ read, catalog: [] }).objects;
  const player = { x: -71, y: 1310, emote: "", jump: 0, moving: false, drunk: 0, face: 1 };
  const motion = movement(player, { read });
  const startX = player.x;
  for (let i = 0; i < 15; i++) motion.step(1 / 60, { x: 1, y: 0, fast: true, sprint: true }, objects);
  assert.ok(player.x > startX + 30, `expected smooth eastward exit from pad, got x=${player.x}`);
  assert.notEqual(player.emote, "fall", "must not trip exiting closed shutter pad");

  // Server validateTrace agrees on eastward exit while still blocking westward entry into closed arcade.
  const c = controls(read);
  assert.ok(validateTrace({ x: -71, y: 1310, n: 0 }, [{ x: -50, y: 1310, n: 1, ms: 200 }], 200, c.blocked));
  assert.equal(validateTrace({ x: -71, y: 1310, n: 0 }, [{ x: -90, y: 1310, n: 1, ms: 200 }], 200, c.blocked), null);
});

// --- RT-09 & RT-10 ---
test("RT-09/RT-10 oracle: stepAlarms guards online range & unconfirmed write; stepAutoClose retries with backoff across 16.2s", () => {
  const prevNow = Date.now;
  let fakeNow = 1_700_000_000_000;
  Date.now = () => fakeNow;
  try {
    // RT-09a: rejected online alarm write must NOT stick active, and moving out of range + emptying must never write('arcade', true) or dim
    const state = { arcade: false, arcadeAlarm: false, den: false, denAlarm: false, breakroom: false };
    const objects = floor({ read: (k, f) => state[k] ?? f, catalog: [] }).objects;
    const arcadeBtn = objects.find((o) => o.kind === "button" && o.key === "arcade");
    const player = { x: arcadeBtn.x, y: arcadeBtn.y };
    const occupant = { x: -400, y: 1200 };
    const writes = [];
    const reloads = [];
    const env = atmosphere({
      player,
      people: () => [occupant],
      objects,
      room: floor({ read: (k, f) => state[k] ?? f, catalog: [] }).room,
      online: () => true,
      read: (k, f) => state[k] ?? f,
      local: (_k, d) => d,
      save() {},
      say() {},
      onRoomEmptyReload: (r) => reloads.push(r),
      write: (k, v) => { writes.push([k, v]); return false; },
    });
    env.act(arcadeBtn);
    assert.deepEqual(writes, [["arcadeAlarm", true]], "occupied online close requests shared arcadeAlarm");
    assert.equal(env.alarmState().arcade.active, false, "rejected online arcadeAlarm write must not stick local alarm active");
    // Move player 453px south of button & clear occupant from arcade
    player.y = arcadeBtn.y + 453;
    occupant.x = -550;
    occupant.y = 2950;
    env.step(0.1);
    assert.deepEqual(writes, [["arcadeAlarm", true]], "out-of-range online stepAlarms must not write('arcade', true)");
    assert.equal(env.roomLightLevel("arcade"), 1);

    // RT-09b: online server-authoritative arcadeAlarm never triggers client-side write('arcade', true) or unconfirmed dim/reload;
    // optimistic arcade=true without server confirmation must never dim or trigger onRoomEmptyReload until confirmed.
    let confirmedArcade = false;
    let optimisticArcade = null;
    let sharedAlarm = false;
    const optWrites = [];
    const optReloads = [];
    const optPlayer = { x: arcadeBtn.x, y: arcadeBtn.y };
    const optEnv = atmosphere({
      player: optPlayer,
      people: () => [],
      objects,
      room: floor({ read: (k, f) => (k === "arcade" ? (optimisticArcade ?? confirmedArcade) : f), catalog: [] }).room,
      online: () => true,
      read: (k, f) => (k === "arcade" ? (optimisticArcade ?? confirmedArcade) : k === "arcadeAlarm" ? sharedAlarm : f),
      confirmed: (k, f) => (k === "arcade" ? confirmedArcade : k === "arcadeAlarm" ? sharedAlarm : f),
      local: (_k, d) => d,
      save() {},
      say() {},
      onRoomEmptyReload: (r) => optReloads.push(r),
      write: (k, v) => {
        optWrites.push({ k, v, t: fakeNow });
        return true;
      },
    });
    sharedAlarm = true;
    optEnv.step(0.1);
    assert.equal(optEnv.alarmState().arcade.active, true, "shared server arcadeAlarm activates local warning");
    assert.equal(optWrites.length, 0, "online stepAlarms must defer arcade auto-close to Durable Object server");
    // Unconfirmed optimistic arcade=true must never dim or reload.
    optimisticArcade = true;
    for (let i = 0; i < 15; i++) optEnv.step(0.15);
    assert.equal(optEnv.alarmState().arcade.active, true, "optimistic write must not clear alarm before server confirmation");
    assert.equal(optEnv.roomLightLevel("arcade"), 1, "unconfirmed close must never dim room");
    assert.deepEqual(optReloads, [], "unconfirmed close must never trigger onRoomEmptyReload");
    // Server rejects optimistic close -> reverts read() to false, still no dim/reload; server clearing sharedAlarm clears local alarm.
    optimisticArcade = null;
    optEnv.step(0.1);
    assert.equal(optEnv.alarmState().arcade.active, true);
    sharedAlarm = false;
    optEnv.step(0.1);
    assert.equal(optEnv.alarmState().arcade.active, false, "clearing server arcadeAlarm clears synced local alarm");
    // Re-activate sharedAlarm and have server confirm arcade=true -> dims room & triggers onRoomEmptyReload.
    sharedAlarm = true;
    optEnv.step(0.1);
    assert.equal(optEnv.alarmState().arcade.active, true);
    confirmedArcade = true;
    sharedAlarm = false;
    for (let i = 0; i < 15; i++) optEnv.step(0.15);
    assert.equal(optEnv.alarmState().arcade.active, false);
    assert.equal(optEnv.roomLightLevel("arcade"), 0);
    assert.deepEqual(optReloads, ["Arcade"]);

    // RT-09c: offline stepAlarms retries write('arcade', true) with 2500ms backoff when rejected, and dims/reloads once written.
    let offlineArcade = false;
    const offWrites = [];
    const offReloads = [];
    const offEnv = atmosphere({
      player: { x: arcadeBtn.x, y: arcadeBtn.y },
      people: () => [],
      objects,
      room: floor({ read: (k, f) => (k === "arcade" ? offlineArcade : f), catalog: [] }).room,
      online: () => false,
      read: (k, f) => (k === "arcade" ? offlineArcade : f),
      local: (_k, d) => d,
      save() {},
      say() {},
      onRoomEmptyReload: (r) => offReloads.push(r),
      write: (k, v) => {
        offWrites.push({ k, v, t: fakeNow });
        return false;
      },
    });
    offEnv.triggerAlarm("arcade");
    offEnv.step(0.1);
    assert.equal(offWrites.filter((w) => w.k === "arcade").length, 1);
    assert.equal(offEnv.alarmState().arcade.active, true);
    assert.equal(offEnv.roomLightLevel("arcade"), 1);
    assert.deepEqual(offReloads, []);
    fakeNow += 2600;
    offEnv.step(0.1);
    assert.equal(offWrites.filter((w) => w.k === "arcade").length, 2, "offline stepAlarms must retry after 2500ms backoff following rejected write");
    offlineArcade = true;
    for (let i = 0; i < 15; i++) offEnv.step(0.15);
    assert.equal(offEnv.alarmState().arcade.active, false);
    assert.equal(offEnv.roomLightLevel("arcade"), 0);
    assert.deepEqual(offReloads, ["Arcade"]);

    // T4-WT-01 regression: waiting >1s far away must NOT slam breakroom shut immediately upon entering 150px reach.
    const door = objects.find((o) => o.kind === "shutter" && o.key === "breakroom");
    const approachWrites = [];
    const approachPlayer = { x: door.x - 400, y: door.y };
    const approachEnv = atmosphere({
      player: approachPlayer,
      people: () => [],
      objects,
      room: () => "Arcade",
      online: () => true,
      read: (k, f) => (k === "breakroom" ? false : f),
      local: (_k, d) => d,
      save() {},
      say() {},
      write: (k, v) => { approachWrites.push({ k, v, t: fakeNow }); return true; },
    });
    approachEnv.step(0.1);
    fakeNow += 5000;
    approachEnv.step(0.1);
    approachPlayer.x = door.x - 100;
    approachEnv.step(0.1);
    assert.equal(approachWrites.length, 0, "door must not slam shut immediately upon entering 150px reach");
    fakeNow += 900;
    approachEnv.step(0.1);
    assert.equal(approachWrites.length, 0, "door must wait full AUTO_CLOSE_MS after entering reach");
    fakeNow += 150;
    approachEnv.step(0.1);
    assert.equal(approachWrites.length, 1, "door closes after full AUTO_CLOSE_MS within reach");

    // RT-10: breakroom auto-close retries with bounded backoff across 16.2s instead of permanent suppression
    const autoWrites = [];
    const autoEnv = atmosphere({
      player: { x: door.x + 80, y: door.y },
      people: () => [],
      objects,
      room: () => "Backroom",
      online: () => true,
      read: (k, f) => (k === "breakroom" ? false : f),
      local: (_k, d) => d,
      save() {},
      say() {},
      write: (k, v) => { autoWrites.push({ k, v, t: fakeNow }); return false; },
    });
    for (let i = 0; i < 162; i++) {
      fakeNow += 100;
      autoEnv.step(0.1);
    }
    assert.ok(autoWrites.length >= 4, `expected bounded retries across 16.2s, got ${autoWrites.length}`);
    for (let i = 1; i < autoWrites.length; i++) {
      assert.ok(autoWrites[i].t - autoWrites[i - 1].t >= 2500, "retries must respect 2500ms backoff");
    }
    // M9: exercise real sync.mjs readConfirmed() across optimistic write, parkEdits() disconnect, and server confirmation.
    const prevWS = globalThis.WebSocket;
    const prevWin = globalThis.window;
    const prevLoc = globalThis.location;
    const prevNav = globalThis.navigator;
    let wsInstance = null;
    class FakeWS {
      constructor() {
        this.readyState = 1;
        wsInstance = this;
      }
      send() {}
      close() { this.readyState = 3; }
    }
    globalThis.WebSocket = FakeWS;
    globalThis.location = { href: "https://launch.test/try/super/", origin: "https://launch.test", protocol: "https:", host: "launch.test", search: "" };
    globalThis.window = { addEventListener() {}, removeEventListener() {}, location: globalThis.location };
    Object.defineProperty(globalThis, "navigator", { configurable: true, value: { onLine: true } });
    let conn1 = null;
    let conn2 = null;
    try {
      conn1 = connect({
        player: { ...spawn, name: "Confirmer" },
        owner: () => "guest",
        local: (k, d) => (k === "visitor.v1" ? "8".repeat(36) : d),
        save() {},
        say() {},
        message() {},
      });
      wsInstance.onmessage({
        data: JSON.stringify({
          type: "welcome",
          player: { id: "self", x: spawn.x, y: spawn.y, name: "Confirmer" },
          n: 0,
          state: { arcade: { rev: 0, value: false } },
          people: [],
          at: fakeNow,
        }),
      });
      assert.equal(conn1.confirmed("arcade", false), false);
      assert.equal(conn1.write("arcade", true), true);
      assert.equal(conn1.read("arcade", false), true);
      assert.equal(conn1.confirmed("arcade", false), false, "optimistic write must not count as confirmed");
      wsInstance.onclose({ code: 1006 });
      assert.equal(conn1.read("arcade", false), true);
      assert.equal(conn1.syncState("arcade"), "offline-authored*");
      assert.equal(conn1.confirmed("arcade", false), false, "parkEdits() offline-authored* draft must not promote to confirmed");
      conn1.stop();
      conn1 = null;

      conn2 = connect({
        player: { ...spawn, name: "Confirmer" },
        owner: () => "guest",
        local: (k, d) => (k === "visitor.v1" ? "8".repeat(36) : d),
        save() {},
        say() {},
        message() {},
      });
      wsInstance.onmessage({
        data: JSON.stringify({
          type: "welcome",
          player: { id: "self", x: spawn.x, y: spawn.y, name: "Confirmer" },
          n: 0,
          state: { arcade: { rev: 1, value: true } },
          people: [],
          at: fakeNow,
        }),
      });
      assert.equal(conn2.confirmed("arcade", false), true, "server-confirmed welcome value must return true");
      wsInstance.onmessage({
        data: JSON.stringify({ type: "edit", key: "arcade", rev: 2, value: false }),
      });
      assert.equal(conn2.confirmed("arcade", true), false, "server-confirmed edit value must update readConfirmed");
    } finally {
      conn1?.stop();
      conn2?.stop();
      globalThis.WebSocket = prevWS;
      globalThis.window = prevWin;
      globalThis.location = prevLoc;
      Object.defineProperty(globalThis, "navigator", { configurable: true, value: prevNav });
    }
  } finally {
    Date.now = prevNow;
  }
});

// --- RT-11 ---
test("RT-11 oracle: 8 corrupt peer sockets cannot lock out visitors, alarm closes them, and webSocketClose survives corrupt attachment", async (t) => {
  const { db, sql, transactionSync } = makeSqliteStorage();
  t.after(() => db.close());
  const badPeers = Array.from({ length: 8 }, () => ({
    readyState: 1,
    code: null,
    deserializeAttachment() { throw new Error("corrupt attachment"); },
    serializeAttachment() {},
    close(code) { this.code = code; this.readyState = 3; },
  }));
  const world = new SuperWorld({
    storage: { sql, transactionSync, getAlarm: async () => null, setAlarm: async () => {} },
    getWebSockets: () => badPeers,
    acceptWebSocket() {},
  });
  const prevPair = globalThis.WebSocketPair;
  const prevRes = globalThis.Response;
  globalThis.WebSocketPair = class {
    constructor() {
      this[0] = makeSocket();
      this[1] = makeSocket();
    }
  };
  globalThis.Response = class extends prevRes {
    constructor(body, init) {
      if (init?.status === 101) {
        super(null, { status: 200 });
        Object.defineProperty(this, "status", { value: 101 });
        this.webSocket = init.webSocket;
      } else {
        super(body, init);
      }
    }
  };
  try {
    const res = await world.fetch(new Request("https://launch.test/api/super/world", {
      headers: { Upgrade: "websocket", "X-Super-Place": OWNER_32, "X-Super-Actor": VISITOR_32 },
    }));
    assert.equal(res.status, 101, "8 corrupt sockets must not lock out visitor with 503 Full");
    // webSocketClose must survive corrupt attachment without throwing.
    assert.doesNotThrow(() => world.webSocketClose(badPeers[0], 1000));
    // webSocketMessage must close throwing and null/falsy attachments with 1011 without throwing.
    const throwMsgWs = {
      readyState: 1,
      code: null,
      reason: null,
      deserializeAttachment() { throw new Error("corrupt attachment"); },
      serializeAttachment() {},
      close(code, reason) { this.code = code; this.reason = reason; this.readyState = 3; },
    };
    const nullMsgWs = {
      readyState: 1,
      code: null,
      reason: null,
      deserializeAttachment() { return null; },
      serializeAttachment() {},
      close(code, reason) { this.code = code; this.reason = reason; this.readyState = 3; },
    };
    await world.webSocketMessage(throwMsgWs, JSON.stringify({ type: "ping" }));
    assert.equal(throwMsgWs.code, 1011);
    assert.equal(throwMsgWs.reason, "corrupt");
    await world.webSocketMessage(nullMsgWs, JSON.stringify({ type: "ping" }));
    assert.equal(nullMsgWs.code, 1011);
    assert.equal(nullMsgWs.reason, "corrupt");
    // alarm must close corrupt sockets cleanly with 1011.
    await world.alarm();
    assert.ok(badPeers.every((s) => s.code === 1011), "alarm must close all corrupt sockets with 1011");
  } finally {
    globalThis.WebSocketPair = prevPair;
    globalThis.Response = prevRes;
  }
});

// --- RT-12 ---
test("RT-12 oracle: player/vault.mjs cancels stale blur timer so blur -> refocus -> type keeps acBox visible after 160ms", async () => {
  const prevDoc = globalThis.document;
  const prevNav = globalThis.navigator;
  const makeEl = (tag) => {
    const attrs = new Map();
    const el = {
      tagName: String(tag).toUpperCase(),
      className: "",
      textContent: "",
      value: "",
      hidden: false,
      disabled: false,
      type: "",
      id: "",
      dataset: {},
      style: {},
      parentNode: null,
      children: [],
      isConnected: true,
      selectionStart: 0,
      selectionEnd: 0,
      classList: { add() {}, remove() {}, toggle() {} },
      setAttribute: (k, v) => attrs.set(k, String(v)),
      getAttribute: (k) => attrs.get(k) ?? null,
      append(...nodes) {
        for (const n of nodes) {
          if (n && typeof n === "object" && Array.isArray(n.children) && n.tagName === "#FRAGMENT") {
            this.children.push(...n.children);
          } else {
            this.children.push(n);
          }
        }
      },
      replaceChildren(...nodes) {
        this.children = [];
        this.append(...nodes);
      },
      focus() {},
      addEventListener() {},
      querySelector() { return null; },
      querySelectorAll() { return []; },
    };
    return el;
  };
  const surface = makeEl("div");
  globalThis.document = {
    createElement: makeEl,
    createDocumentFragment: () => makeEl("#FRAGMENT"),
    getElementById: () => null,
    activeElement: null,
  };
  Object.defineProperty(globalThis, "navigator", { configurable: true, value: { onLine: false } });
  try {
    renderVault(surface, {
      records: () => ({ active_note: "Alpha", events: 0, notes: [{ name: "Alpha", links: [] }], backlink_edges: [] }),
      snapshot: () => JSON.stringify({ v: "OBS1", notes: [{ name: "Alpha", content: "hello" }] }),
      view: () => ({}),
    }, () => {}, false, "t5-vault-test");

    const walk = (node, pred) => {
      if (!node || typeof node !== "object") return null;
      if (pred(node)) return node;
      for (const ch of node.children ?? []) {
        const found = walk(ch, pred);
        if (found) return found;
      }
      return null;
    };
    const body = walk(surface, (n) => n.tagName === "TEXTAREA");
    const acBox = walk(surface, (n) => n.className === "vault-ac");
    assert.ok(body && acBox, "expected textarea and .vault-ac element");

    body.value = "[[Al";
    body.selectionStart = 4;
    body.oninput();
    assert.equal(acBox.hidden, false);

    body.onblur();
    body.onfocus();
    body.value = "[[Alp";
    body.selectionStart = 5;
    body.oninput();
    await new Promise((r) => setTimeout(r, 160));
    assert.equal(acBox.hidden, false, "stale blur timer must not close reopened autocomplete popup");
  } finally {
    globalThis.document = prevDoc;
    Object.defineProperty(globalThis, "navigator", { configurable: true, value: prevNav });
  }
});

// --- Wave 1 (#28294, #28307, #28327) ---
test("Wave 1 #28327 oracle: 409 accountChanged flag and concurrent outbox enqueue preservation during flush", async () => {
  const prevFetch = globalThis.fetch;
  try {
    globalThis.fetch = async () => new Response(JSON.stringify({ error: "account changed" }), { status: 409, headers: { "content-type": "application/json" } });
    const ac = new AbortController();
    await assert.rejects(
      () => roomRequest(() => true, ac.signal, "chat", null, { viewer: OWNER_32, text: "hi", nonce: "n409" }),
      (err) => err.status === 409 && err.accountChanged === true,
    );
  } finally {
    globalThis.fetch = prevFetch;
  }

  const panelSrc = readFileSync(resolve(PKG_DIR, "community/panel.mjs"), "utf8");
  const flushStart = panelSrc.indexOf('if (viewer && (typeof navigator !== "object" || navigator.onLine !== false)) {');
  const flushEnd = panelSrc.indexOf('if (!incremental) status.textContent =', flushStart);
  assert.ok(flushStart > 0 && flushEnd > flushStart);
  const flushBlock = `(async () => { ${panelSrc.slice(flushStart, flushEnd)} })()`;
  const initial = [{ kind: "public", room: "chat", viewer: OWNER_32, payload: { nonce: "n-first", text: "first" } }];
  const concurrent = { kind: "public", room: "chat", viewer: OWNER_32, payload: { nonce: "n-concurrent", text: "second" } };
  const map = new Map([["id.launchpad.outbox.v1", JSON.stringify(initial)]]);
  let reloads = 0;
  const fixture = {
    index: { reload() { reloads++; } },
    viewer: OWNER_32,
    room: "chat",
    posted: false,
    navigator: { onLine: true },
    localStorage: { getItem: (k) => map.get(k) ?? null, setItem: (k, v) => map.set(k, String(v)) },
    request: async (_r, _s, payload) => {
      if (payload.nonce === "n-first") {
        // Simulate another composer/tab enqueueing while flush await is in flight.
        const cur = JSON.parse(map.get("id.launchpad.outbox.v1") || "[]");
        cur.push(concurrent);
        map.set("id.launchpad.outbox.v1", JSON.stringify(cur));
      }
    },
    Set, Array, JSON,
  };
  await vm.runInNewContext(flushBlock, fixture);
  const remaining = JSON.parse(map.get("id.launchpad.outbox.v1") || "[]");
  assert.deepEqual(remaining.map((x) => x.payload.nonce), ["n-concurrent"]);
  assert.equal(reloads, 1, "the accepted post must refresh the room index once");

  // A session switch during the retry must leave the draft with its owner.
  let retries = 0;
  await vm.runInNewContext(flushBlock, {
    ...fixture,
    posted: false,
    request: async () => {
      retries++;
      throw Object.assign(new Error("account changed"), { status: 409, accountChanged: true });
    },
  });
  assert.equal(retries, 1);
  assert.equal(reloads, 1, "no index refresh on account mismatch");
  assert.deepEqual(JSON.parse(map.get("id.launchpad.outbox.v1")), remaining);
});

test("Wave 1 #28294/#28327 oracle: save-objects 416 sends accept-ranges: bytes, M20 stale If-Range returns 200, and store Bearer requires single ASCII space", async (t) => {
  const cdb = catalogDb();
  t.after(() => cdb.close());
  const objects = new Map();
  const bucket = {
    async put(k, data) { objects.set(k, new Uint8Array(data)); },
    async get(k, opts) {
      const buf = objects.get(k);
      if (!buf) return null;
      const off = opts?.range?.offset ?? 0;
      const len = opts?.range?.length ?? (buf.byteLength - off);
      const slice = buf.subarray(off, off + len);
      return { arrayBuffer: async () => slice.buffer.slice(slice.byteOffset, slice.byteOffset + slice.byteLength), size: slice.byteLength };
    },
    async delete(k) { objects.delete(k); },
  };
  const owner = "u-" + "c".repeat(64);
  const store = {
    idFromName: (name) => ({ toString: () => `do:${name}` }),
  };
  const state = { id: store.idFromName("private-saves-v1-" + owner), storage: { sql: cdb.sql, transactionSync: cdb.transactionSync } };
  const callSave = (cmd, body = new Uint8Array(0), extraHeaders = {}) =>
    serveSaves(
      state,
      store,
      new Request("https://launch.test/internal/private-saves", {
        method: "POST",
        headers: {
          "x-private-owner": owner,
          "x-id-save": JSON.stringify({ owner, kind: "app", ...cmd }),
          "x-private-length": String(body.byteLength),
          ...extraHeaders,
        },
        body,
      }),
      bucket,
    );
  const payload = new TextEncoder().encode("0123456789abcdef");
  const digest = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", payload)), (b) => b.toString(16).padStart(2, "0")).join("");
  const okPut = await callSave({ op: "write", name: "slot1", base: null, hash: digest }, payload);
  assert.equal(okPut.status, 200);
  const rev = (await okPut.json()).item.rev;

  const r416Header = await callSave({ op: "read", name: "slot1", rev, range: "bytes=999-1000" });
  assert.equal(r416Header.status, 416);
  assert.equal(r416Header.headers.get("accept-ranges"), "bytes");
  assert.equal(r416Header.headers.get("content-range"), `bytes */${payload.byteLength}`);

  const r416Offset = await callSave({ op: "read", name: "slot1", rev, offset: 999, length: 4 });
  assert.equal(r416Offset.status, 416);
  assert.equal(r416Offset.headers.get("accept-ranges"), "bytes");
  assert.equal(r416Offset.headers.get("content-range"), `bytes */${payload.byteLength}`);

  const m20 = await callSave({ op: "read", name: "slot1", rev, offset: 0, length: 4 }, new Uint8Array(0), { "if-range": '"stale-rev"' });
  assert.equal(m20.status, 200, "M20: stale If-Range on offset/length must return 200 full body");
  assert.equal((await m20.arrayBuffer()).byteLength, payload.byteLength);

  // Strict single ASCII space Bearer regex in store.mjs
  const token = "idp_" + "a".repeat(64);
  const dummyStorage = { sql: cdb.sql, transactionSync: cdb.transactionSync };
  await assert.rejects(() => authenticateStoreToken(dummyStorage, `Bearer  ${token}`), (e) => e.status === 401);
  await assert.rejects(() => authenticateStoreToken(dummyStorage, `Bearer\t${token}`), (e) => e.status === 401);
  await assert.rejects(() => authenticateStoreToken(dummyStorage, `Bearer\u00a0${token}`), (e) => e.status === 401);
  const storeSrc = readFileSync(resolve(PKG_DIR, "src/store.mjs"), "utf8");
  assert.match(storeSrc, /\/\^Bearer \(idp_\[a-f0-9\]\{64\}\)\$\//);
});

test("Wave 1 #28294/#28327 oracle: pool-id 9x-encoded display names, +, Unicode dashes, and ideographic full stops agree across all 5 files", () => {
  let enc9 = "pool";
  for (let i = 0; i < 9; i++) enc9 = encodeURIComponent(enc9);
  const blocked = [
    enc9,
    "super+pool",
    "super%2bbackroom%2bpool",
    "super\u2014backroom\u2212pool",
    "super\u3002backroom\uff61pool",
    "backroom\u2043pool\u2013table",
    "pool\ud800",
  ];
  // 9x-encoded display name must be caught even with failClosedPercent: false.
  assert.equal(isPoolExcluded(enc9, { failClosedPercent: false }), true);
  assert.equal(isPoolExcluded("super+pool", { failClosedPercent: false }), true);
  assert.equal(isPoolExcluded("100% Bricks", { failClosedPercent: false }), false);
  assert.equal(isPoolExcluded("pool+chemistry", { failClosedPercent: false }), false);

  const sdkSrc = readFileSync(resolve(PKG_DIR, "super/sdk.mjs"), "utf8");
  const isExcludedPool = vm.runInNewContext(
    sdkSrc.slice(sdkSrc.indexOf("const POOL_IDS="), sdkSrc.indexOf("function json(")) + "\nisExcludedPool;",
  );
  for (const val of blocked) {
    assert.equal(isPoolExcluded(val), true, `src/pool-id missed ${JSON.stringify(val)}`);
    assert.equal(isPoolGame(val), true, `super/boards missed ${JSON.stringify(val)}`);
    assert.equal(superIsPoolAppId(val), true, `super/sprites-25d isPoolAppId missed ${JSON.stringify(val)}`);
    assert.equal(isPoolReference(val), true, `super/sprites-25d isPoolReference missed ${JSON.stringify(val)}`);
    assert.equal(isValidBadge({ id: "arcade_champion", proofId: val }), false, `super/marks accepted ${JSON.stringify(val)}`);
    assert.equal(isExcludedPool(val), true, `super/sdk missed ${JSON.stringify(val)}`);
  }
  // Strict ID helpers fail closed on malformed percent-encoding.
  for (const [name, fn] of [
    ["src/pool-id", isPoolExcluded],
    ["super/boards", isPoolGame],
    ["super/sprites-25d", superIsPoolAppId],
    ["super/sdk", isExcludedPool],
  ]) {
    assert.equal(fn("bad%ZZ"), true, `${name} must fail closed on bad%ZZ`);
  }
  assert.equal(isValidBadge({ id: "arcade_champion", proofId: "poolside-proof-1" }), true);
  assert.equal(isPoolGame("pool+chemistry"), false);
  assert.equal(superIsPoolAppId("pool+chemistry"), false);
  assert.equal(isExcludedPool("pool+chemistry"), false);
});

test("Wave 1 #28327 oracle: store/sw.js rejects redirected responses, double-encoded %252f dynamic prefixes, and whitespace/nested-entity personalized HTML", async () => {
  const swSrc = readFileSync(resolve(PKG_DIR, "store/sw.js"), "utf8");
  const listeners = new Map();
  const puts = [];
  const cachesMock = {
    async open() {
      return {
        async match() { return undefined; },
        async put(req, res) { puts.push({ url: typeof req === "string" ? req : req.url, res }); },
      };
    },
    async match() { return undefined; },
    async keys() { return []; },
    async delete() { return true; },
  };
  let fetchImpl = async () => new Response("<html>ok</html>", { status: 200, headers: { "content-type": "text/html" } });
  const selfObj = {
    location: new URL("https://launchpad.test/try/store/sw.js"),
    addEventListener(k, fn) { listeners.set(k, fn); },
    skipWaiting() {},
    clients: { claim() {} },
  };
  vm.runInNewContext(swSrc, {
    self: selfObj, URL, Request, Response, Headers, caches: cachesMock,
    fetch: (...args) => fetchImpl(...args),
  });

  // 1) Double-encoded %252f dynamic prefix and /try/super must be bypassed (no respondWith).
  for (const path of ["/try/store%252fapi", "/try/super%252fmain.mjs", "/try/player%252findex.html", "/try/store/bad%ZZ"]) {
    let handled = false;
    listeners.get("fetch")({
      request: { method: "GET", url: "https://launchpad.test" + path, mode: "cors", headers: new Headers() },
      respondWith() { handled = true; },
      waitUntil() {},
    });
    assert.equal(handled, false, `store/sw.js must bypass ${path}`);
  }

  // 2) Redirected navigate response must not be cached.
  fetchImpl = async () => {
    const r = new Response("<html>ok</html>", { status: 200, headers: { "content-type": "text/html" } });
    Object.defineProperty(r, "redirected", { value: true });
    Object.defineProperty(r, "type", { value: "basic" });
    return r;
  };
  let navWait, navResp;
  listeners.get("fetch")({
    request: { method: "GET", url: "https://launchpad.test/try/store/", mode: "navigate", headers: new Headers() },
    respondWith(p) { navResp = p; },
    waitUntil(p) { navWait = p; },
  });
  await navResp;
  if (navWait) await navWait;
  assert.equal(puts.length, 0, "redirected response must not be cached");

  // 3) Personalized HTML with whitespace inside quotes and double-encoded entities must not be cached.
  for (const html of [
    '<body data-private-saves = " u-1234"></body>',
    '<body data-private-saves&#61;"&#x26;#x75;-1234"></body>',
  ]) {
    fetchImpl = async () => {
      const r = new Response(html, { status: 200, headers: { "content-type": "text/html" } });
      Object.defineProperty(r, "type", { value: "basic" });
      return r;
    };
    listeners.get("fetch")({
      request: { method: "GET", url: "https://launchpad.test/try/store/", mode: "navigate", headers: new Headers() },
      respondWith(p) { navResp = p; },
      waitUntil(p) { navWait = p; },
    });
    await navResp;
    if (navWait) await navWait;
    assert.equal(puts.length, 0, `personalized HTML must not be cached: ${html}`);
  }
});

test("Wave 1 #28307 oracle: zero runtime <style> tags/injections in super/*.mjs, fixtures.css precached, and /try/super/ CSP uses strict style-src 'self'", async () => {
  const superDir = resolve(PKG_DIR, "super");
  for (const name of readdirSync(superDir)) {
    if (!name.endsWith(".mjs") || name.endsWith(".test.mjs")) continue;
    const src = readFileSync(resolve(superDir, name), "utf8");
    assert.doesNotMatch(src, /<style\b/i, `super/${name} must not contain <style>`);
    assert.doesNotMatch(src, /createElement\(\s*['"]style['"]\s*\)/, `super/${name} must not create <style>`);
  }
  const indexHtml = readFileSync(resolve(superDir, "index.html"), "utf8");
  const swSrc = readFileSync(resolve(superDir, "sw.mjs"), "utf8");
  assert.match(indexHtml, /href="\.\/fixtures\.css"/);
  assert.match(swSrc, /'fixtures\.css'/);
  // Fixtures must survive future shell upgrades. Check the active declaration,
  // so an obsolete generation in a comment cannot satisfy this regression.
  const generation = /^const cacheName\s*=\s*['"]id-super-shell-(\d+)['"]/m.exec(swSrc);
  assert.ok(generation && Number(generation[1]) >= 23, "Expected Super shell generation 23 or newer");
  const midwaySrc = readFileSync(resolve(PKG_DIR, "midway-release.mjs"), "utf8");
  assert.match(midwaySrc, /community\/audio\.css/);

  try {
    const built = await esbuild.build({
      entryPoints: [resolve(PKG_DIR, "src/starter.ts")],
      bundle: true,
      format: "esm",
      platform: "browser",
      write: false,
    });
    const modUrl = "data:text/javascript;base64," + Buffer.from(built.outputFiles[0].text).toString("base64");
    const { starterResponse } = await import(modUrl);
    const assets = { fetch: async () => new Response("<html></html>", { status: 200, headers: { "content-type": "text/html" } }) };
    const res = await starterResponse(new Request("https://launch.test/try/super/"), assets);
    const csp = res.headers.get("content-security-policy") || "";
    assert.match(csp, /style-src 'self'(?:;|$)/);
    assert.doesNotMatch(csp, /style-src[^;]*'unsafe-inline'/);
  } finally {
    await esbuild.stop();
  }
});

test("Wave 1 #28294/#28327 oracle: world.mjs oncommand sanitization, surrogate-safe slice, 96-corrupt-socket sweep, and dualChess reset flipped parity", async (t) => {
  // EVENT_ATTR_RE covers oncommand
  assert.equal(safe("hello oncommand=alert(1)", 64).includes("oncommand="), false);
  // safe() does not split UTF-16 surrogate pair at limit boundary.
  const emoji = "a\u{1F600}b"; // lengths: 'a'(1) + 😀(2) + 'b'(1)
  const truncated = safe(emoji, 2);
  assert.equal(truncated, "a");
  assert.equal(typeof truncated.isWellFormed === "function" ? truncated.isWellFormed() : true, true);

  // dualChess reset preserves flipped:true matching legacyChess parity.
  const prevDual = { ...tableStart(), chess: { ...chessStart(), flipped: true } };
  const resetNext = { ...prevDual, chess: { ...chessStart(), flipped: true } };
  const outDual = tableTransition("chess", prevDual, resetNext);
  assert.ok(outDual, "dualChess reset must accept flipped:true when previous chess board is flipped");
  assert.equal(outDual.chess.flipped, true);
  assert.equal(tableTransition("chess", prevDual, { ...prevDual, chess: { ...chessStart(), flipped: false } }), null);

  // 96 corrupt sockets at LIMIT cap are swept on fetch() so callers are not locked out with 503.
  const { db, sql, transactionSync } = makeSqliteStorage();
  t.after(() => db.close());
  const corrupt96 = Array.from({ length: 96 }, (_, i) => ({
    readyState: 1,
    code: null,
    deserializeAttachment() {
      if (i % 6 === 0) throw new Error("corrupt");
      return [null, null, {}, "bad", {at: NaN}, {at: "0"}][i % 6];
    },
    serializeAttachment() {},
    close(code) { this.code = code; this.readyState = 3; },
  }));
  let peers = corrupt96;
  const world = new SuperWorld({
    storage: { sql, transactionSync, getAlarm: async () => null, setAlarm: async () => {} },
    getWebSockets: () => peers,
    acceptWebSocket() {},
  });
  const prevPair = globalThis.WebSocketPair;
  const prevRes = globalThis.Response;
  globalThis.WebSocketPair = class { constructor() { this[0] = makeSocket(); this[1] = makeSocket(); } };
  globalThis.Response = class extends prevRes {
    constructor(body, init) {
      if (init?.status === 101) {
        super(null, { status: 200 });
        Object.defineProperty(this, "status", { value: 101 });
        this.webSocket = init.webSocket;
      } else {
        super(body, init);
      }
    }
  };
  try {
    const res = await world.fetch(new Request("https://launch.test/api/super/world", {
      headers: { Upgrade: "websocket", "X-Super-Place": OWNER_32, "X-Super-Actor": VISITOR_32 },
    }));
    assert.equal(res.status, 101, "96 corrupt sockets must be reclaimed instead of returning 503 Full");
    assert.ok(corrupt96.every((s) => s.code === 1011));
    const visit = () => world.fetch(new Request("https://launch.test/api/super/world", {
      headers: { Upgrade: "websocket", "X-Super-Place": OWNER_32, "X-Super-Actor": VISITOR_32 },
    }));
    peers = Array.from({length: 8}, () => makeSocket(VISITOR_32, OWNER_32));
    assert.equal((await visit()).status, 503);
    peers[0].serializeAttachment({});
    assert.equal((await visit()).status, 101);
    assert.equal(peers.shift().code, 1011);
    peers[0].serializeAttachment(null);
    await world.alarm();
    assert.equal(peers.shift().code, 1011);
    assert.ok(peers.every(s => s.readyState === 1));
  } finally {
    globalThis.WebSocketPair = prevPair;
    globalThis.Response = prevRes;
  }
});

test("parkEdits single-slot hardening (#28327): preserves lastConfirmed across fallbacks, notifies watchers, and parks earlier optimistic edits on failed send", () => {
  const prevWS = globalThis.WebSocket;
  const prevWin = globalThis.window;
  const prevLoc = globalThis.location;
  const prevNav = globalThis.navigator;
  let wsInstance = null;
  class FakeWS {
    constructor() {
      this.readyState = 1;
      this.bufferedAmount = 0;
      this.sent = [];
      wsInstance = this;
    }
    send(payload) { this.sent.push(JSON.parse(payload)); }
    close() { this.readyState = 3; }
  }
  globalThis.WebSocket = FakeWS;
  globalThis.location = { href: "https://launch.test/try/super/", origin: "https://launch.test", protocol: "https:", host: "launch.test", search: "" };
  globalThis.window = { addEventListener() {}, removeEventListener() {}, location: globalThis.location };
  Object.defineProperty(globalThis, "navigator", { configurable: true, value: { onLine: true } });

  let conn = null;
  try {
    const saved = new Map();
    const arcadeUpdates = [];
    conn = connect({
      player: { ...spawn, name: "Parker" },
      owner: () => "guest",
      local: (k, d) => (k === "visitor.v1" ? "9".repeat(36) : saved.get(k) ?? d),
      save: (k, v) => saved.set(k, v),
      say() {},
      message() {},
      onClose() {},
    });
    conn.watch("arcade", (v) => arcadeUpdates.push(v));
    wsInstance.onmessage({
      data: JSON.stringify({
        type: "welcome",
        player: { id: "self", x: spawn.x, y: spawn.y, name: "Parker" },
        n: 0,
        state: { arcade: { rev: 1, value: false }, den: { rev: 2, value: true } },
        people: [],
        at: Date.now(),
      }),
    });

    // Send optimistic edit on arcade, then trigger bufferedAmount overflow on den.
    assert.equal(conn.write("arcade", true), true);
    assert.equal(conn.read("arcade", false), true);
    assert.equal(conn.confirmed("arcade", true), false, "optimistic edit must preserve true lastConfirmed=false regardless of fallback");

    const updatesBeforeFail = arcadeUpdates.length;
    wsInstance.bufferedAmount = 70000;
    assert.equal(conn.write("den", false), false, "overflowed send must fail closed");
    // Earlier in-flight optimistic edit on arcade must be parked immediately (even before onclose fires).
    assert.equal(conn.read("arcade", false), true, "earlier optimistic edit must not be dropped");
    assert.equal(conn.syncState("arcade"), "offline-authored*", "earlier optimistic edit must be parked as offline-authored*");
    assert.ok(arcadeUpdates.length > updatesBeforeFail, "parkEdits must notify watchers for parked keys");
    assert.equal(conn.confirmed("arcade", true), false, "single-slot parkEdits must still return lastConfirmed=false regardless of caller fallback");
    assert.equal(conn.confirmed("arcade", false), false);
    // The failed send on den must not overwrite den's confirmed value.
    assert.equal(conn.read("den", false), true);
    assert.equal(conn.confirmed("den", false), true);
  } finally {
    conn?.stop();
    globalThis.WebSocket = prevWS;
    globalThis.window = prevWin;
    globalThis.location = prevLoc;
    Object.defineProperty(globalThis, "navigator", { configurable: true, value: prevNav });
  }
});


test("#28327 oracle: delayed private pet names reach only the original live session", async (t) => {
  const { db, sql, transactionSync } = makeSqliteStorage();
  t.after(() => db.close());
  const world = new SuperWorld({storage: {sql, transactionSync}, getWebSockets: () => []}, {SUPER_WORLD: {}});
  for (const change of [null, {denied:true}, {user:VISITOR_32}, {player:{id:VISITOR_32}}, {opened:1}, {at:null}]) {
    const ws = makeSocket(OWNER_32);
    ws.serializeAttachment({...ws.deserializeAttachment(), player:{id:OWNER_32}});
    world._callFriends = async () => {
      ws.serializeAttachment({...ws.deserializeAttachment(), ...change});
      return {pet:"private"};
    };
    await world.webSocketMessage(ws, JSON.stringify({type:"friends", op:"list_petnames", request:1}));
    assert.equal(ws.packets.length, change ? 0 : 1);
    if (!change) assert.equal(ws.packets[0].pet, "private");
    if (change?.opened) assert.equal(ws.code, 4003);
  }
});
