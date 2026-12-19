// Focused white-box regression tests for Tier 5 hardening (SEC-01..SEC-10, RT-01..RT-12).
// Each test names its oracle and exercises the production module directly.
import test from "node:test";
import assert from "node:assert/strict";
import vm from "node:vm";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import esbuild from "esbuild";

import { POOL_EXCLUDED_IDS, isPoolExcluded, normalizePoolToken } from "../src/pool-id.mjs";
import { isPoolExcluded as leagueIsPoolExcluded, normalizeScopeToken, mergeShardStandings } from "../src/league.mjs";
import { EXCLUDED_LEADERBOARD_IDS, isLeaderboardExcluded } from "../src/store.mjs";
import { createD1IdempotencyStore, createDefaultQueueHandlers, consumeQueueBatch, isPoolAppId } from "../src/queues.mjs";
import { roomRequest } from "../community/panel.mjs";
import { renderVault } from "../player/vault.mjs";
import { atmosphere, trajectory } from "../super/atmosphere.mjs";
import { floor, spawn } from "../super/floor.mjs";
import { movement } from "../super/play.mjs";
import { connect } from "../super/sync.mjs";
import { tableStart, chessStart, move, legal } from "../super/backroom.mjs";
import { tableTransition } from "../super/table-authority.mjs";
import { SuperWorld, allowedEdit, controls, validateTrace } from "../super/world.mjs";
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
  assert.match(swSrc, /const SHELL_CACHE = "id-launchpad-shell-v3"/);
  for (const css of ["/try/community/audio.css", "/try/community/panel.css", "/try/community/follow.css"]) {
    assert.ok(swSrc.includes(`"${css}"`), `missing precache entry ${css}`);
  }

  const listeners = new Map();
  const puts = [];
  const precacheMap = new Map([
    ["https://launchpad.test/try/store/", new Response("unpersonalized-shell", { status: 200 })],
  ]);
  const stores = new Map([["id-launchpad-shell-v3", precacheMap]]);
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
  const self = {
    location: { origin: "https://launchpad.test" },
    addEventListener: (k, fn) => listeners.set(k, fn),
    skipWaiting: () => Promise.resolve(),
    clients: { claim: () => Promise.resolve() },
  };
  vm.runInNewContext(swSrc, {
    self,
    caches: cachesMock,
    fetch: async () => nextResponse,
    URL,
    Request,
    Response,
    Promise,
    Set,
    Number,
    Headers,
  });

  // 1) /try/super* bypassed completely
  for (const path of ["/try/super", "/try/super/", "/try/super/main.mjs"]) {
    let intercepted = false;
    listeners.get("fetch")({
      request: { method: "GET", url: "https://launchpad.test" + path, mode: "navigate", headers: new Headers() },
      respondWith: () => { intercepted = true; },
      waitUntil: () => {},
    });
    assert.equal(intercepted, false, `store/sw.js must ignore ${path}`);
  }

  // 2) Refuse cache.put for private, no-store, or data-private-saves="u-..." HTML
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

  // 5) signOut deletes id-launchpad-shell-v* while preserving Super and unrelated caches
  const prevFetch = globalThis.fetch;
  const prevCaches = globalThis.caches;
  const prevLoc = globalThis.location;
  const prevLS = globalThis.localStorage;
  const acctCaches = new Set(["id-launchpad-shell-v2", "id-launchpad-shell-v3", "id-super-shell-21", "other-cache"]);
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
  } finally {
    globalThis.fetch = prevFetch;
    globalThis.caches = prevCaches;
    globalThis.location = prevLoc;
    globalThis.localStorage = prevLS;
  }
  assert.equal(reloaded, 1);
  assert.deepEqual([...acctCaches].sort(), ["id-super-shell-21", "other-cache"]);
});

// --- SEC-02 ---
test("SEC-02 oracle: leaderboard_materialization stores both verified and audited runs_public rows and refuses uncorroborated audited elevation", async () => {
  const db = new DatabaseSync(":memory:");
  try {
    db.exec(`CREATE TABLE runs_public (run_id TEXT PRIMARY KEY, owner TEXT NOT NULL, app_id TEXT NOT NULL, trust TEXT NOT NULL, score REAL NOT NULL)`);
    db.prepare("INSERT INTO runs_public VALUES(?,?,?,?,?)").run("run_verified_01", OWNER_64, "rally", "verified", 100);
    db.prepare("INSERT INTO runs_public VALUES(?,?,?,?,?)").run("run_audited_01", OWNER_64_B, "rally", "audited", 250);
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
        ],
      },
      { GRAPH: d1 },
      handlers,
      { store },
    );
    const rows = new Map(db.prepare("SELECT run_id, trust FROM leaderboard_snapshots").all().map((r) => [r.run_id, r.trust]));
    assert.equal(rows.get("run_verified_01"), "verified");
    assert.equal(rows.get("run_audited_01"), "audited");
    assert.equal(rows.get("run_uncorr_01"), "verified");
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
  assert.match(panelSrc, /if \(flushErr\?\.status && flushErr\.status >= 400 && flushErr\.status < 500\) dropped\.add/);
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
  const resWithMarks = runLoop({ drawMark: (_c, p, box) => drawn.push({ id: p.id, w: box.w, h: box.h }) }, [actor]);
  assert.deepEqual(drawn, [{ id: "a1", w: 112, h: 45 }]);
  assert.equal(resWithMarks.tags.length, 0);

  const resWithoutMarks = runLoop(null, [actor]);
  assert.equal(resWithoutMarks.tags.length, 0, "must not draw blank tag when marks is unavailable and emote is empty");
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

  // RT-07: max-speed kick from x=0 stops against wall at x=1120 (within 1750px cull radius)
  const wall = { kind: "wall", x: 1120, y: 400, w: 20, h: 200, solid: true };
  const fastFrames = trajectory({ x: 0, y: 400, z: 0, vx: 800, vy: 0, vz: 0, t: now, mask: 0 }, [wall]).frames;
  assert.ok(fastFrames.every((f) => f.x <= 1120), "ball must not tunnel past wall at x=1120");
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
    // RT-09a: out-of-range online alarm never calls write()
    const state = { arcade: false, den: false, breakroom: false };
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
    // Move player 453px south of button & clear occupant from arcade
    player.y = arcadeBtn.y + 453;
    occupant.x = -550;
    occupant.y = 2950;
    env.step(0.1);
    assert.equal(writes.length, 0, "out-of-range online alarm must not write");
    assert.equal(env.roomLightLevel("arcade"), 1);

    // RT-09b: move in range, write() rejected (state.arcade stays false) -> no dimming, no reload
    player.y = arcadeBtn.y;
    env.step(0.1);
    assert.equal(writes.length, 1);
    for (let i = 0; i < 15; i++) env.step(0.15);
    assert.equal(env.roomLightLevel("arcade"), 1, "unconfirmed close must never dim room");
    assert.deepEqual(reloads, [], "unconfirmed close must never trigger onRoomEmptyReload");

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
  } finally {
    Date.now = prevNow;
  }
});

// --- RT-11 ---
test("RT-11 oracle: SuperWorld.fetch survives corrupt peer socket deserializeAttachment without returning 500", async (t) => {
  const { db, sql, transactionSync } = makeSqliteStorage();
  t.after(() => db.close());
  const badPeer = {
    readyState: 1,
    deserializeAttachment() { throw new Error("corrupt attachment"); },
    serializeAttachment() {},
    close() {},
  };
  const world = new SuperWorld({
    storage: { sql, transactionSync, getAlarm: async () => null, setAlarm: async () => {} },
    getWebSockets: () => [badPeer],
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
    assert.equal(res.status, 101);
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
