import { canonicalRunJson, sha256HexSync } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { performance } from "node:perf_hooks";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { catalogDb } from "./catalog-db.mjs";
import {
  POOL_EXCLUDED_IDS,
  compareLeaderboardRows,
  invalidateLeagueCache,
  isPoolExcluded,
  leagueResponse,
  mergeShardStandings,
  normalizeScopeToken,
} from "../src/league.mjs";
import { runsPublicSchemaSql } from "../src/runs.mjs";
import { encodePortrait, portraitFor, validPortrait } from "../community/portraits.mjs";
import packaged from "../src/packaged.json" with { type: "json" };

const origin = "https://id.test";
const endpoint = origin + "/try/league/api?";
const actor = i => ({ id: "u-" + i.toString(16).padStart(64, "0") });
const ZERO_ACTOR = { id: "u-" + "0".repeat(64) };
const profile = (name, avatar = "owl") => ({ action: "profile", name, avatar });

function rngFrom(seed) {
  let state = seed >>> 0;
  return () => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return state;
  };
}

function send(data, headers = {}) {
  const body = typeof data === "string" ? data : JSON.stringify(data);
  return {
    method: "POST",
    body,
    headers: {
      "content-type": "application/json",
      origin,
      "content-length": String(Buffer.byteLength(body)),
      ...headers,
    },
  };
}

async function read(pending, status = 200) {
  const response = await pending;
  assert.match(response.headers.get("cache-control"), /no-store/);
  assert.equal(response.headers.get("x-content-type-options"), "nosniff");
  assert.equal(response.headers.has("access-control-allow-origin"), false);
  const result = await response.json();
  assert.equal(response.status, status, JSON.stringify(result));
  if (status >= 400 && result.disabled !== true) assert.ok(result.error);
  return result;
}

// Synthetic releases isolate ranking invariants from signing and replay
// (the end-to-end suite uses real Ed25519 and a precompiled Wasm fixture).
const release = { buildSha256: "a".repeat(64), validatorSha256: "a".repeat(64) };
const proofEnv = {
  RUN_ISSUER: "https://id.test",
  RUN_VALIDATORS: new Proxy({}, { get: () => release }),
  verifyRunReceipt: async (_, signature) => signature === "fixture",
};
function receiptFor(row, extra = {}) {
  const claims = {
    format: "id.run.receipt/v1", issuer: proofEnv.RUN_ISSUER, mode: "replay",
    appId: row.app_id, playerId: row.owner, runId: row.run_id, score: row.score,
    settingsHash: row.settings_hash, finalStateHash: row.final_state_hash, ...release, ...extra,
  };
  return { receipt: { ...claims, resultId: sha256HexSync(canonicalRunJson(claims)), signature: "fixture" } };
}

function withReceipt(row) {
  row.build_sha256 = release.buildSha256;
  row.final_state_hash = "c".repeat(64);
  row.proof_json = JSON.stringify(receiptFor(row));
}

function d1Shim() {
  const db = new DatabaseSync(":memory:");
  for (const stmt of runsPublicSchemaSql) db.exec(stmt);
  const env = {
    ...proofEnv,
    GRAPH: {
      prepare(sql) {
        const make = args => ({
          async all() {
            const rows = db.prepare(sql).all(...args);
            return { results: rows };
          },
        });
        return {
          bind: (...args) => make(args),
          all: () => make([]).all(),
        };
      },
    },
  };
  const insertRun = row => {
    const defaults = {
      run_id: "run_" + Math.random().toString(36).slice(2, 12),
      owner: actor(1).id,
      app_id: "bricks",
      app_version: "1.0.0",
      build_sha256: "a".repeat(64),
      mode_root: "standard",
      world_id: null,
      cabinet_id: null,
      instance_id: null,
      seed: "1",
      settings_hash: "b".repeat(64),
      started_at: 1000,
      ended_at: 2000,
      status: "ended",
      frame_count: 10,
      total_bytes: 512,
      ticks: 10,
      rounds: 1,
      offline: 0,
      next_tick_assisted: 0,
      settings_changed: 0,
      restarted: 0,
      trust: "verified",
      replayed: 1,
      score: 100,
      metric: "points",
      final_state_hash: "c".repeat(64),
      graph_action_id: null,
      header_json: "{}",
      updated_at: 2000,
    };
    const r = { ...defaults, ...row };
    if (r.trust === "verified" && r.offline === 0 && r.replayed === 1 && !row.header_json)
      r.header_json = JSON.stringify({ scoreProof: receiptFor(r) });
    db.prepare(`INSERT OR REPLACE INTO runs_public(
      run_id, owner, app_id, app_version, build_sha256, mode_root, world_id, cabinet_id, instance_id,
      seed, settings_hash, started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
      offline, next_tick_assisted, settings_changed, restarted, trust, replayed, score, metric,
      final_state_hash, graph_action_id, header_json, updated_at
    ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)`).run(
      r.run_id, r.owner, r.app_id, r.app_version, r.build_sha256, r.mode_root, r.world_id, r.cabinet_id, r.instance_id,
      r.seed, r.settings_hash, r.started_at, r.ended_at, r.status, r.frame_count, r.total_bytes, r.ticks, r.rounds,
      r.offline, r.next_tick_assisted, r.settings_changed, r.restarted, r.trust, r.replayed, r.score, r.metric,
      r.final_state_hash, r.graph_action_id, r.header_json, r.updated_at,
    );
    return r;
  };
  return { db, env, insertRun, close: () => db.close() };
}

function harness(t, { withGraph = true } = {}) {
  const storage = catalogDb();
  const d1 = withGraph ? d1Shim() : null;
  t.after(() => {
    storage.close();
    d1?.close();
  });
  const ask = (viewer, data, params, status = 200, options = {}) => {
    const req = new Request(endpoint + params, data === undefined ? options : send(data, options.headers));
    return read(leagueResponse(req, storage, viewer, () => options.admit !== false, d1?.env ?? null), status);
  };
  return { storage, d1, ask };
}

function checkOraRankTrust(body, { includeOffline = false, cohort = null, pool = false } = {}) {
  if (pool) {
    assert.equal(body.disabled, true);
    assert.equal(body.reason, "pool_has_no_score");
    assert.deepEqual(body.rows, []);
    return;
  }
  const validTrust = new Set(["audited", "verified", "self_reported", "offline"]);
  for (const bucket of [body.rows, body.selfReportedRows, body.stepAssistedRows, body.offlineRows]) {
    let prevRank = 0;
    let prevScore = Infinity;
    let prevRow = null;
    const seen = new Set();
    for (const row of bucket) {
      assert.ok(validTrust.has(row.trust), `invalid trust ${row.trust}`);
      assert.equal(typeof row.nextTickAssisted, "boolean");
      assert.ok(validPortrait(row.avatarP2), `invalid avatarP2 ${row.avatarP2}`);
      if (!includeOffline) assert.notEqual(row.trust, "offline");
      if (row.offline) assert.match(row.badge, /\*/);
      if (cohort && cohort !== "all" && cohort !== "default") assert.equal(row.cohort, cohort);
      const dedupeKey = JSON.stringify([row.playerId, row.trust, row.nextTickAssisted, row.offline, row.cohort, row.runId ?? ""]);
      assert.equal(seen.has(dedupeKey), false, `duplicate row ${dedupeKey}`);
      seen.add(dedupeKey);
      assert.ok(Number.isInteger(row.rank) && row.rank >= 1 && row.rank >= prevRank);
      if (prevRow) {
        assert.ok(compareLeaderboardRows(prevRow, row) <= 0, `comparator order violated`);
        if (bucket === body.rows && body.trustFilter === "verified_tier") {
          assert.ok(row.score <= prevScore, `score out of order: ${row.score} > ${prevScore}`);
        }
      }
      prevRank = row.rank;
      prevScore = row.score;
      prevRow = row;
    }
  }
}

test("PBT oracle: pool exclusion blocks >=220 normalized/NFKC/BiDi/encoded variants and matches zero packaged apps", async t => {
  const { ask, storage } = harness(t);
  const next = rngFrom(20261219);
  const invisibles = ["", "\u200b", "\u200c", "\u200d", "\u202e", "\u202c", "\u2060", "\ufeff", "\u00ad"];
  const seps = ["-", "_", " ", "/", ".", "\\", " - ", " _ "];
  const toFullwidth = s => [...s].map(ch => {
    const code = ch.charCodeAt(0);
    return code >= 0x61 && code <= 0x7a ? String.fromCharCode(code + 0xfee0) : ch;
  }).join("");

  // Zero false positives across ALL 284 packaged.json apps (especially pool-chemistry).
  for (const app of packaged) {
    assert.equal(isPoolExcluded(app.id), false, `false positive on ${app.id}`);
  }
  assert.equal(isPoolExcluded("pool-chemistry"), false);
  assert.ok(POOL_EXCLUDED_IDS.includes("super-backroom-pool"));
  assert.ok(POOL_EXCLUDED_IDS.includes("backroom-pool-table"));
  assert.ok(POOL_EXCLUDED_IDS.includes("super-pool-table"));

  // 220 randomized obfuscations of excluded pool IDs.
  for (let i = 0; i < 220; i++) {
    const base = POOL_EXCLUDED_IDS[next() % POOL_EXCLUDED_IDS.length];
    const parts = base.split("-").map(part => {
      let out = part;
      if ((next() & 3) === 0) out = toFullwidth(out);
      else if ((next() & 1) === 0) out = out.toUpperCase();
      const inv = invisibles[next() % invisibles.length];
      return inv + out + invisibles[next() % invisibles.length];
    });
    const sep = seps[next() % seps.length];
    let variant = "  " + parts.join(sep) + "  ";
    if ((next() & 3) === 0) variant = encodeURIComponent(variant);
    assert.equal(isPoolExcluded(variant), true, `missed obfuscation ${JSON.stringify(variant)} from ${base}`);
    assert.equal(normalizeScopeToken(variant), base);
    if (i < 40) {
      const paramKey = i % 2 === 0 ? "scope" : "game";
      const q = `${paramKey}=${encodeURIComponent(variant)}`;
      const getRes = await ask(null, undefined, q, 200);
      checkOraRankTrust(getRes, { pool: true });
      const postRes = await ask(actor(1), { action: "score", score: 10 }, q, 403);
      assert.equal(postRes.disabled, true);
      assert.equal(postRes.reason, "pool_has_no_score");
    }
  }
  // Extra R2 obfuscations: extra aliases, dot/backslash, 3x encoding, combining marks, Hangul fillers, soft hyphen.
  for (const zw of [
    "pool\u200btable",
    "super\u200bbackroom\u200bpool",
    "super\u200cbackroom\u200dpool",
    "backroom-pool-table",
    "super-pool-table",
    "pool.table",
    "super\\backroom\\pool",
    "%252570%25256f%25256f%25256c",
    "po\u0301ol",
    "p\u034fool",
    "p\u3164ool",
    "p\uffa0ool",
    "\u00adpool",
  ]) {
    assert.equal(isPoolExcluded(zw), true, `missed obfuscated variant ${JSON.stringify(zw)}`);
    assert.equal((await ask(null, undefined, `scope=${encodeURIComponent(zw)}`, 200)).disabled, true);
  }
  // F-11: 500KB zero-width prefix must finish quickly without NFKC blowup.
  const hugeStart = performance.now();
  assert.equal(isPoolExcluded("\u200b".repeat(500_000) + "pool"), true);
  assert.ok(performance.now() - hugeStart < 50, "500KB ZWSP pool check took too long");
  // Ambiguous duplicate containing pool still vetoed.
  assert.equal((await ask(null, undefined, "scope=bricks&scope=super-backroom-pool", 200)).disabled, true);
  assert.equal((await ask(actor(1), { action: "score", score: 5 }, "game=euchre-table&game=pool", 403)).disabled, true);
  // Zero tables created or rows ever persisted for pool.
  const hasEntries = storage.sql.exec("SELECT 1 FROM sqlite_master WHERE type='table' AND name='league_entries'").toArray().length > 0;
  const entries = hasEntries ? storage.sql.exec("SELECT count(*) AS n FROM league_entries").toArray()[0].n : 0;
  assert.equal(entries, 0);
  // Also reject forged zero-ID actor and non-pool ambiguous query.
  await ask(ZERO_ACTOR, profile("Zero"), "scope=bricks", 401);
  await ask(actor(1), undefined, "game=euchre-table&scope=bricks", 400);
});

test("PBT oracle: cohort isolation across 240 randomized writes and 64-hex settingsHash matching", async t => {
  const { ask, d1 } = harness(t);
  const next = rngFrom(424242);
  const players = Array.from({ length: 8 }, (_, i) => actor(i + 1));
  for (const p of players) await ask(p, profile("P"), "scope=bricks");

  const hashA = "a".repeat(64);
  const hashB = "b".repeat(64);
  const hashC = "c".repeat(64);
  const cohorts = [hashA, hashB, hashC];
  const model = new Map(cohorts.map(c => [c, new Map()]));

  for (let i = 0; i < 240; i++) {
    const p = players[next() % players.length];
    const cohort = cohorts[next() % cohorts.length];
    const score = next() % 1000;
    const target = model.get(cohort);
    if (i % 2 === 0) {
      d1.insertRun({
        run_id: `run_coh_${i.toString().padStart(4, "0")}`,
        owner: p.id,
        app_id: "bricks",
        settings_hash: cohort,
        score,
        updated_at: 1000 + i,
      });
      const prev = target.get(p.id);
      if (prev === undefined || score > prev) target.set(p.id, score);
    } else {
      await ask(p, { action: "score", score, cohort }, "scope=bricks");
    }
  }
  for (const c of cohorts) {
    const res = await ask(null, undefined, `scope=bricks&cohort=${c}`);
    checkOraRankTrust(res, { cohort: c });
    const expected = [...model.get(c).entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
    assert.deepEqual(res.rows.map(r => [r.playerId, r.score]), expected);
    for (const r of res.rows) assert.equal(r.cohort, c);
  }
  // Wildcard and traversal cohorts cannot be posted to or queried.
  await ask(players[0], { action: "score", score: 10, cohort: "all" }, "scope=bricks", 400);
  await ask(players[0], { action: "score", score: 10, cohort: "." }, "scope=bricks", 400);
  await ask(players[0], { action: "score", score: 10, cohort: ".." }, "scope=bricks", 400);
  await ask(null, undefined, "scope=bricks&cohort=..", 400);
  // Mismatched query vs body cohort rejected.
  await ask(players[0], { action: "score", score: 10, cohort: hashB }, `scope=bricks&cohort=${hashA}`, 400);
  // cohort=default (omitted & explicit) MUST NOT mix distinct settings_hash runs!
  d1.insertRun({ run_id: "run_def_clean", owner: players[0].id, app_id: "bricks", settings_hash: "default", score: 10, updated_at: 2000 });
  const defOmitted = await ask(null, undefined, "scope=bricks");
  assert.deepEqual(defOmitted.rows.map(r => r.runId), ["run_def_clean"]);
  const defExplicit = await ask(null, undefined, "scope=bricks&cohort=default");
  assert.deepEqual(defExplicit.rows.map(r => r.runId), ["run_def_clean"]);
  // Legacy league_scores & wake_rankings cohort=default isolation.
  await ask(players[0], { action: "score", score: 500 }, "game=euchre-table&difficulty=1");
  await ask(players[1], { action: "score", score: 250 }, "game=euchre-table&difficulty=2");
  await ask(players[2], { action: "score", score: 900 }, "game=euchre-table&difficulty=3");
  const legMidDefHidden = await ask(null, undefined, "scope=euchre-table&cohort=default");
  assert.deepEqual(legMidDefHidden.selfReportedRows, []);
  assert.equal(legMidDefHidden.selfReportedAvailable, true);
  const legMidDef = await ask(null, undefined, "scope=euchre-table&cohort=default&includeSelfReported=1");
  assert.deepEqual(legMidDef.selfReportedRows.map(r => [r.playerId, r.score]), [[players[1].id, 250]]);
  await ask(players[0], { action: "score", score: 300 }, "game=pacifism&difficulty=21");
  assert.deepEqual((await ask(null, undefined, "scope=pacifism&cohort=default&includeSelfReported=1")).selfReportedRows, []);
  assert.deepEqual((await ask(null, undefined, "scope=pacifism&cohort=21")).selfReportedRows, []);
  assert.deepEqual((await ask(null, undefined, "scope=pacifism&cohort=21&includeSelfReported=1")).selfReportedRows.map(r => r.score), [300]);
  await ask(players[0], { action: "result", score: 120, frames: 300, control: "touch" }, "game=wake-rush&difficulty=0&stage=0&lap=0&control=all&sort=best");
  await ask(players[1], { action: "result", score: 950, frames: 300, control: "touch" }, "game=wake-rush&difficulty=0&stage=1&lap=0&control=all&sort=best");
  await ask(players[2], { action: "result", score: 777, frames: 300, control: "touch" }, "game=wake-rush&difficulty=2&stage=0&lap=0&control=all&sort=best");
  assert.deepEqual((await ask(null, undefined, "scope=wake-rush&cohort=default")).selfReportedRows, []);
  assert.deepEqual((await ask(null, undefined, "scope=wake-rush&cohort=default&includeSelfReported=1")).selfReportedRows.map(r => [r.playerId, r.score]), [[players[0].id, 120]]);
  assert.deepEqual((await ask(null, undefined, "scope=wake-rush&cohort=0&includeSelfReported=1")).selfReportedRows.map(r => [r.playerId, r.score]), [[players[0].id, 120]]);
  assert.deepEqual((await ask(null, undefined, "scope=wake-rush&cohort=0:1:0&includeSelfReported=1")).selfReportedRows.map(r => [r.playerId, r.score]), [[players[1].id, 950]]);
  assert.deepEqual((await ask(null, undefined, "scope=wake-rush&cohort=2&includeSelfReported=1")).selfReportedRows.map(r => [r.playerId, r.score]), [[players[2].id, 777]]);
  assert.equal((await ask(null, undefined, "scope=wake-rush&cohort=all&includeSelfReported=1")).selfReportedRows.length, 3);
});

test("PBT oracle (S13.11): independent reference oracle + commutativity/associativity/idempotence + tie-breaks & validation", () => {
  const next = rngFrom(991177);
  const games = ["bricks", "shogi", "SHOGI", "rhythm-lanes", "pool-chemistry", "super-backroom-pool", "backroom-pool-table"];
  const trusts = ["audited", "verified", "self_reported", "offline"];
  const REF_TRUST = { audited: 0, verified: 1, self_reported: 2, offline: 3 };
  const refCmp = (a, b) => {
    const t = (Object.hasOwn(REF_TRUST, a.trust) ? REF_TRUST[a.trust] : 99) - (Object.hasOwn(REF_TRUST, b.trust) ? REF_TRUST[b.trust] : 99);
    if (t) return t;
    const n = (a.nextTickAssisted ? 1 : 0) - (b.nextTickAssisted ? 1 : 0);
    if (n) return n;
    const o = (a.offline ? 1 : 0) - (b.offline ? 1 : 0);
    if (o) return o;
    const adj = (a.adjusted ? 1 : 0) - (b.adjusted ? 1 : 0);
    if (adj) return adj;
    if (a.score !== b.score) return b.score - a.score;
    if (a.updatedAt !== b.updatedAt) return a.updatedAt - b.updatedAt;
    for (const [x, y] of [
      [String(a.playerId), String(b.playerId)],
      [String(a.cohort), String(b.cohort)],
      [String(a.runId ?? ""), String(b.runId ?? "")],
      [String(a.scope), String(b.scope)],
    ]) {
      if (x !== y) return x < y ? -1 : 1;
    }
    return 0;
  };
  const refMerge = (rows, { limit, includeOffline, trust, mode }) => {
    const map = new Map();
    for (const raw of rows) {
      if (isPoolExcluded(raw.scope) || isPoolExcluded(raw.appId) || isPoolExcluded(raw.game)) continue;
      if (!Object.hasOwn(REF_TRUST, raw.trust)) continue;
      if (typeof raw.score !== "number" || !Number.isFinite(raw.score) || raw.score < 0 || raw.score > 1e9) continue;
      const scope = normalizeScopeToken(raw.scope ?? raw.appId ?? raw.game ?? "");
      const cohort = raw.cohort || "default";
      const offline = raw.offline === true || raw.trust === "offline";
      const nextTickAssisted = raw.nextTickAssisted === true;
      const adjusted = raw.adjusted === true;
      let effTrust = offline ? "offline" : raw.trust;
      if (!offline && (effTrust === "verified" || effTrust === "audited") && (nextTickAssisted || adjusted)) effTrust = "self_reported";
      if (offline && !includeOffline) continue;
      if (mode === "next_tick" && !nextTickAssisted) continue;
      if (mode === "continuous" && nextTickAssisted) continue;
      if (trust && trust !== "all") {
        if (trust === "verified_tier" && !((effTrust === "audited" || effTrust === "verified") && !nextTickAssisted && !offline && !adjusted)) continue;
        if ((trust === "verified" || trust === "audited") && !(effTrust === trust && !nextTickAssisted && !offline && !adjusted)) continue;
        if (trust === "self_reported" && !(effTrust === "self_reported" && !offline && (mode === "next_tick" || !nextTickAssisted))) continue;
        if (trust === "step_assisted" && !(nextTickAssisted && !offline)) continue;
        if (trust === "offline" && !offline) continue;
      }
      const key = JSON.stringify([raw.playerId, effTrust, nextTickAssisted, offline, adjusted, scope, cohort]);
      const cand = { ...raw, scope, cohort, score: raw.score === 0 ? 0 : raw.score, trust: effTrust, offline, nextTickAssisted, adjusted, updatedAt: Number.isFinite(raw.updatedAt) ? raw.updatedAt : Number.MAX_SAFE_INTEGER };
      const prev = map.get(key);
      if (!prev || refCmp(cand, prev) < 0) map.set(key, cand);
    }
    const sorted = [...map.values()].sort(refCmp).slice(0, limit);
    const groupByTrust = !trust || trust === "all" || trust === "offline";
    for (let i = 0; i < sorted.length; i++) {
      const p = i > 0 ? sorted[i - 1] : null;
      const tied = p && p.score === sorted[i].score && (!groupByTrust || (p.trust === sorted[i].trust && p.nextTickAssisted === sorted[i].nextTickAssisted && p.offline === sorted[i].offline && p.adjusted === sorted[i].adjusted));
      sorted[i].rank = tied ? p.rank : i + 1;
    }
    return sorted;
  };

  const trustOpts = [null, "verified_tier", "verified", "audited", "self_reported", "step_assisted", "offline", "all"];
  const modeOpts = [null, "continuous", "next_tick"];
  for (let trial = 0; trial < 240; trial++) {
    const all = [];
    const shards = [[], [], []];
    const rowCount = 15 + (next() % 30);
    for (let j = 0; j < rowCount; j++) {
      const scope = games[next() % games.length];
      const trust = trusts[next() % trusts.length];
      const row = {
        playerId: actor(1 + (next() % 8)).id,
        scope,
        cohort: (next() & 1) ? "default" : "s1",
        score: next() % 4,
        trust,
        offline: trust === "offline" || (next() % 6) === 0,
        nextTickAssisted: (next() % 4) === 0,
        adjusted: (next() % 5) === 0,
        runId: `run_${trial}_${j}`,
        updatedAt: 1000 + (next() % 3),
      };
      all.push(row);
      shards[next() % 3].push(row);
    }
    const opts = {
      limit: 3 + (next() % 15),
      includeOffline: (next() & 1) === 1,
      trust: trustOpts[next() % trustOpts.length],
      mode: modeOpts[next() % modeOpts.length],
    };
    const expected = refMerge(all, opts);
    const ab = mergeShardStandings([shards[0], shards[1]], opts);
    const ba = mergeShardStandings([shards[1], shards[0]], opts);
    assert.deepEqual(ab, ba, `commutativity failed trial ${trial}`);
    const abcLeft = mergeShardStandings([ab, shards[2]], opts);
    const bc = mergeShardStandings([shards[1], shards[2]], opts);
    const abcRight = mergeShardStandings([shards[0], bc], opts);
    assert.deepEqual(abcLeft, abcRight, `associativity failed trial ${trial}`);
    assert.deepEqual(mergeShardStandings([abcLeft, abcLeft], opts), abcLeft, `idempotence failed trial ${trial}`);
    assert.deepEqual(mergeShardStandings(shards, opts), expected, `oracle mismatch trial ${trial}`);
  }

  // Targeted M-1 & F-03 edge cases on comparator and mergeShardStandings.
  const p = actor(1).id;
  const rAdjT = { playerId: p, scope: "shogi", cohort: "c1", score: 10, trust: "self_reported", offline: false, nextTickAssisted: true, adjusted: true, updatedAt: 100, runId: "r1" };
  const rAdjF = { ...rAdjT, adjusted: false };
  assert.deepEqual(mergeShardStandings([[rAdjT], [rAdjF]]).map(r => r.adjusted), [false, true]);
  assert.deepEqual(mergeShardStandings([[rAdjF], [rAdjT]]).map(r => r.adjusted), [false, true]);
  assert.deepEqual(mergeShardStandings([[{ ...rAdjF, cohort: "b" }], [{ ...rAdjF, cohort: "a" }]]).map(r => r.cohort), ["a", "b"]);
  assert.equal(Number.isNaN(compareLeaderboardRows({ ...rAdjF, updatedAt: NaN }, { ...rAdjF, updatedAt: 5 })), false);
  assert.equal(Number.isNaN(compareLeaderboardRows({ ...rAdjF, updatedAt: Infinity }, { ...rAdjF, updatedAt: Infinity })), false);
  assert.equal(Number.isNaN(compareLeaderboardRows({ playerId: p, score: 10, trust: "toString" }, { playerId: p, score: 100, trust: "verified" })), false);
  assert.equal(Object.is(mergeShardStandings([[{ ...rAdjF, score: -0 }], [{ ...rAdjF, score: 0 }]])[0].score, 0), true);
  assert.equal(mergeShardStandings([[{ ...rAdjF, score: -5 }], [{ ...rAdjF, score: 1e9 + 1 }]]).length, 0);
  // NUL key collision impossible; appId/scope/SHOGI deduplicate.
  assert.equal(mergeShardStandings([[{ playerId: "a\0b", scope: "c", score: 10, trust: "verified" }, { playerId: "a", scope: "b\0c", score: 20, trust: "verified" }]]).length, 2);
  assert.equal(mergeShardStandings([[{ playerId: p, appId: "shogi", score: 10, trust: "verified" }, { playerId: p, scope: "SHOGI", score: 30, trust: "verified" }]]).length, 1);
  // Verified + nextTickAssisted demotes below clean self_reported; mode+trust intersect.
  assert.deepEqual(
    mergeShardStandings([[{ playerId: p, scope: "shogi", score: 10, trust: "verified", nextTickAssisted: true }, { playerId: actor(2).id, scope: "shogi", score: 999, trust: "self_reported" }]], { trust: "all" }).map(r => r.playerId),
    [actor(2).id, p],
  );
  assert.equal(mergeShardStandings([[{ playerId: p, scope: "shogi", score: 500, trust: "self_reported", nextTickAssisted: true }]], { mode: "next_tick", trust: "verified" }).length, 0);
  for (const bad of ["%252570%25256f%25256f%25256c", "super.backroom.pool", "super\\backroom\\pool", "po\u0301ol", "p\u034fool", "p\u3164ool", "p\uffa0ool", "backroom-pool-table", "super-pool-table"]) {
    assert.equal(mergeShardStandings([[{ playerId: p, scope: bad, score: 99, trust: "verified" }]]).length, 0, `leaked ${bad}`);
  }
});

test("PBT oracle: trust ordering and spoofing rejection across 220 random score combinations", async t => {
  const { ask, d1 } = harness(t);
  const next = rngFrom(55123);
  const players = Array.from({ length: 6 }, (_, i) => actor(i + 1));
  for (const p of players) await ask(p, profile("Tester"), "scope=shogi");

  // Spoof attempts must all return 400.
  for (const bad of [
    { action: "score", score: 10, trust: "verified" },
    { action: "score", score: 10, trust: "audited" },
    { action: "score", score: 10, replayed: true },
    { action: "score", score: 10, verified: true },
    { action: "score", score: 10, audited: true },
    { action: "score", score: 10, rank: 1 },
    { action: "score", score: 10, eligible: true },
    { action: "score", score: 10, playerId: players[1].id },
    { action: "score", score: 10, id: players[1].id },
    { action: "score", score: 10, owner: players[1].id },
  ]) {
    await ask(players[0], bad, "scope=shogi", 400);
  }
  await ask(players[0], '{"action":"score","score":10,"__proto__":{"admin":true}}', "scope=shogi", 400);

  let maxVerified = -1;
  for (let i = 0; i < 220; i++) {
    const p = players[next() % players.length];
    const score = next() % 1_000_000;
    const kind = next() % 5;
    if (kind === 0) {
      d1.insertRun({ run_id: `run_ver_${i}`, owner: p.id, app_id: "shogi", settings_hash: "default", score: score % 200, updated_at: 1000 + i });
      if ((score % 200) > maxVerified) maxVerified = score % 200;
    } else if (kind === 1) {
      await ask(p, { action: "score", score }, "scope=shogi");
    } else if (kind === 2) {
      await ask(p, { action: "score", score, nextTickAssisted: true }, "scope=shogi");
    } else if (kind === 3) {
      await ask(p, { action: "score", score, offline: true }, "scope=shogi");
    } else {
      // Independent offline + nextTickAssisted combination (rev_1 HIGH-1 / F-01).
      await ask(p, { action: "score", score, offline: true, nextTickAssisted: true }, "scope=shogi");
    }
  }
  const def = await ask(null, undefined, "scope=shogi");
  checkOraRankTrust(def, { includeOffline: false });
  assert.ok(def.rows.every(r => r.trust === "verified" && !r.nextTickAssisted && !r.offline));
  if (maxVerified >= 0) assert.equal(def.rows[0].score, maxVerified);
  assert.equal(def.offlineRows.length, 0);
  assert.equal(def.selfReportedRows.length, 0);
  assert.equal(def.selfReportedAvailable, true);
  assert.ok(def.stepAssistedRows.every(r => !r.offline && r.nextTickAssisted === true && r.badge === "step-assisted"));

  const withSelf = await ask(null, undefined, "scope=shogi&includeSelfReported=1");
  checkOraRankTrust(withSelf, { includeOffline: false });
  assert.ok(withSelf.selfReportedRows.every(r => r.trust === "self_reported" && !r.nextTickAssisted));

  // trust=all orders verified ahead of huge self-reported claims and never duplicates offline+step rows.
  const all = await ask(null, undefined, "scope=shogi&trust=all&includeOffline=true");
  checkOraRankTrust(all, { includeOffline: true });
  if (def.rows.length > 0 && withSelf.selfReportedRows.length > 0) {
    assert.equal(all.rows[0].trust, "verified");
  }
});

test("MBT oracle: lifecycle state machine with permanent withdrawal watermarks", async t => {
  let clock = 1_800_000_000_000;
  t.mock.method(Date, "now", () => clock);
  const { ask, storage, d1 } = harness(t);
  const next = rngFrom(880011);
  const players = Array.from({ length: 5 }, (_, i) => actor(i + 1));
  const ref = {
    profiles: new Set(),
    optout: new Set(),
    watermark: new Map(), // id -> max withdrawn_at
    verifiedRuns: [], // { owner, score, startedAt, endedAt, updatedAt }
    self: new Map(),
    step: new Map(),
    offline: new Map(),
    follows: new Map(players.map(p => [p.id, new Set()])),
    blocked: new Map(players.map(p => [p.id, new Set()])),
  };
  let seq = 0;

  for (let step = 0; step < 120; step++) {
    clock += 10;
    const p = players[next() % players.length];
    const op = next() % 8;
    const score = 1 + (next() % 500);
    if (op === 0) {
      // join / profile (clears active optout, keeps permanent watermark!)
      const p2 = encodePortrait(portraitFor(p.id, step));
      await ask(p, profile("M" + step, p2), "scope=bricks");
      ref.profiles.add(p.id);
      ref.optout.delete(p.id);
    } else if (op === 1) {
      if (ref.profiles.has(p.id)) {
        await ask(p, { action: "score", score }, "scope=bricks");
        ref.self.set(p.id, Math.max(score, ref.self.get(p.id) ?? -1));
      } else {
        await ask(p, { action: "score", score }, "scope=bricks", 409);
      }
    } else if (op === 2) {
      seq++;
      const tRun = clock;
      d1.insertRun({
        run_id: `run_mbt_${seq}`,
        owner: p.id,
        app_id: "bricks",
        settings_hash: "default",
        score,
        started_at: tRun,
        ended_at: tRun,
        updated_at: tRun,
      });
      ref.verifiedRuns.push({ owner: p.id, score, startedAt: tRun, endedAt: tRun, updatedAt: tRun });
    } else if (op === 3) {
      if (ref.profiles.has(p.id)) {
        await ask(p, { action: "score", score, nextTickAssisted: true }, "scope=bricks");
        ref.step.set(p.id, Math.max(score, ref.step.get(p.id) ?? -1));
      }
    } else if (op === 4) {
      if (ref.profiles.has(p.id)) {
        await ask(p, { action: "score", score, offline: true }, "scope=bricks");
        ref.offline.set(p.id, Math.max(score, ref.offline.get(p.id) ?? -1));
      }
    } else if (op === 5) {
      const peer = players[next() % players.length];
      if (peer.id !== p.id) {
        if ((next() & 1) === 0 && ref.profiles.has(peer.id)) {
          await ask(p, { action: "follow", id: peer.id, follow: true }, "scope=bricks");
          ref.follows.get(p.id).add(peer.id);
        } else {
          storage.sql.exec("CREATE TABLE IF NOT EXISTS social_edges(owner TEXT NOT NULL, peer TEXT NOT NULL, blocked INTEGER NOT NULL, PRIMARY KEY(owner,peer))");
          const blockVal = next() & 1;
          storage.sql.exec("INSERT OR REPLACE INTO social_edges VALUES(?,?,?)", p.id, peer.id, blockVal);
          if (blockVal) ref.blocked.get(p.id).add(peer.id);
          else {
            ref.blocked.get(p.id).delete(peer.id);
            ref.follows.get(p.id).add(peer.id);
          }
        }
      }
    } else if (op === 6) {
      await ask(p, { action: "withdraw" }, "scope=bricks");
      ref.profiles.delete(p.id);
      ref.optout.add(p.id);
      ref.watermark.set(p.id, Math.max(ref.watermark.get(p.id) ?? -1, clock));
      ref.self.delete(p.id);
      ref.step.delete(p.id);
      ref.offline.delete(p.id);
      ref.follows.get(p.id).clear();
      for (const s of ref.follows.values()) s.delete(p.id);
    } else {
      const defRes = await ask(null, undefined, "scope=bricks&includeOffline=true");
      assert.deepEqual(defRes.selfReportedRows, []);
      assert.equal(defRes.selfReportedAvailable, true);
      const res = await ask(null, undefined, "scope=bricks&includeOffline=true&includeSelfReported=1");
      checkOraRankTrust(res, { includeOffline: true });
      const verMap = new Map();
      for (const r of ref.verifiedRuns) {
        if (ref.optout.has(r.owner)) continue;
        const cutoff = ref.watermark.get(r.owner);
        if (cutoff !== undefined && !(r.startedAt > cutoff && r.endedAt > cutoff && r.updatedAt > cutoff)) continue;
        verMap.set(r.owner, Math.max(r.score, verMap.get(r.owner) ?? -1));
      }
      const expectIds = map => [...map.entries()].filter(([id]) => !ref.optout.has(id)).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).map(([id, s]) => [id, s]);
      assert.deepEqual(res.rows.map(r => [r.playerId, r.score]), expectIds(verMap));
      assert.deepEqual(res.selfReportedRows.map(r => [r.playerId, r.score]), expectIds(ref.self));
      assert.deepEqual(res.stepAssistedRows.map(r => [r.playerId, r.score]), expectIds(ref.step));
      assert.deepEqual(res.offlineRows.map(r => [r.playerId, r.score]), expectIds(ref.offline));
      const friendsRes = await ask(p, undefined, "scope=bricks&filter=friends");
      for (const r of friendsRes.rows) {
        assert.equal(ref.optout.has(r.playerId), false);
        assert.equal(ref.blocked.get(p.id).has(r.playerId), false);
      }
    }
  }
});

test("D1 runs_public oracle: kills M1/M14/M10c/M17/M25, enforces privacy/friends/page uniform 404/moderation, fail-closed without env", async t => {
  const { ask, storage, d1 } = harness(t);
  const a = actor(1), b = actor(2), c = actor(3), d = actor(4);

  storage.sql.exec("CREATE TABLE IF NOT EXISTS display_profiles(id TEXT PRIMARY KEY, alias TEXT NOT NULL, hue INTEGER)");
  storage.sql.exec("CREATE TABLE IF NOT EXISTS profile_cards(id TEXT PRIMARY KEY, avatar TEXT NOT NULL, about TEXT NOT NULL)");
  storage.sql.exec("CREATE TABLE IF NOT EXISTS private_names(owner TEXT, subject TEXT, pet TEXT, PRIMARY KEY(owner,subject))");
  storage.sql.exec("CREATE TABLE IF NOT EXISTS social_edges(owner TEXT NOT NULL, peer TEXT NOT NULL, blocked INTEGER NOT NULL, PRIMARY KEY(owner,peer))");
  storage.sql.exec("CREATE TABLE IF NOT EXISTS social_pairs(a TEXT, b TEXT, sender TEXT, ticket TEXT, accepted INTEGER NOT NULL, recent INTEGER NOT NULL, PRIMARY KEY(a,b))");
  storage.sql.exec("CREATE TABLE IF NOT EXISTS pages(id TEXT PRIMARY KEY, owner TEXT, title TEXT, scope TEXT, circle TEXT, rule TEXT)");

  const customP2 = encodePortrait(portraitFor(a.id, 7));
  storage.sql.exec("INSERT INTO profile_cards VALUES(?,?,?)", a.id, customP2, "hi");
  storage.sql.exec("INSERT INTO display_profiles VALUES(?,?,?)", b.id, "BeaconB", 120);
  storage.sql.exec("INSERT INTO private_names VALUES(?,?,?)", a.id, b.id, "SECRET_PET_NAME");
  storage.sql.exec("INSERT INTO social_edges VALUES(?,?,?)", a.id, b.id, 0);
  storage.sql.exec("INSERT INTO social_edges VALUES(?,?,?)", a.id, c.id, 1); // a blocks c (also in accepted pair below to kill M17!)
  storage.sql.exec("INSERT INTO social_pairs VALUES(?,?,?,?,?,?)", a.id, c.id, a.id, "t2", 1, 1);
  storage.sql.exec("INSERT INTO social_pairs VALUES(?,?,?,?,?,?)", a.id, d.id, a.id, "t", 1, 1);
  storage.sql.exec("INSERT INTO social_edges VALUES(?,?,?)", c.id, b.id, 1); // c blocks b (must NOT leak to a!)

  const pubPage = "1".repeat(32);
  const privPage = "2".repeat(32);
  storage.sql.exec("INSERT INTO pages VALUES(?,?,?,?,?,?)", pubPage, a.id, "Public", "public", "", "");
  storage.sql.exec("INSERT INTO pages VALUES(?,?,?,?,?,?)", privPage, a.id, "Private", "personal", "", "");

  const h = "default";
  // Synthetic pre-verify & unverified rows MUST NOT enter verified `rows`!
  d1.insertRun({ run_id: "run_preverify_1", owner: c.id, app_id: "rhythm-lanes", settings_hash: h, trust: "self_reported", replayed: 0, score: 99999 });
  d1.insertRun({ run_id: "run_starter_404", owner: b.id, app_id: "rhythm-lanes", settings_hash: h, trust: "self_reported", replayed: 0, score: 88888 });
  // M1 kill: trust='verified' with replayed=0.
  d1.insertRun({ run_id: "run_replayed_0", owner: a.id, app_id: "rhythm-lanes", settings_hash: h, trust: "verified", replayed: 0, score: 5555 });
  // M14 kill: trust='verified', replayed=1 with settings_changed=1 or restarted=1.
  d1.insertRun({ run_id: "run_settings_chg", owner: b.id, app_id: "rhythm-lanes", settings_hash: h, trust: "verified", replayed: 1, settings_changed: 1, score: 6666 });
  d1.insertRun({ run_id: "run_restarted_1", owner: d.id, app_id: "rhythm-lanes", settings_hash: h, trust: "verified", replayed: 1, restarted: 1, score: 6667 });
  // M25 kill: status='active' with verified/replayed=1 MUST NOT appear anywhere.
  d1.insertRun({ run_id: "run_active_1", owner: d.id, app_id: "rhythm-lanes", settings_hash: h, status: "active", trust: "verified", replayed: 1, score: 9999 });
  // Forged `audited` row in runs_public must NOT emit `audited`!
  d1.insertRun({ run_id: "run_fake_audit", owner: c.id, app_id: "rhythm-lanes", settings_hash: h, trust: "audited", replayed: 1, score: 77777 });
  // M17 kill: blocked peer `c` has a CLEAN verified run -> MUST stay hidden from a's friends!
  d1.insertRun({ run_id: "run_ver_c_blocked", owner: c.id, app_id: "rhythm-lanes", settings_hash: h, score: 900, metric: "bpm_score", updated_at: 50 });
  // M10c kill: equal score (400), b is older (updated_at=100) than a (updated_at=200) -> [b, a]!
  d1.insertRun({ run_id: "run_ver_a_001", owner: a.id, app_id: "rhythm-lanes", settings_hash: h, score: 400, metric: "bpm_score", updated_at: 200 });
  d1.insertRun({ run_id: "run_ver_b_001", owner: b.id, app_id: "rhythm-lanes", settings_hash: h, score: 400, metric: "bpm_score", updated_at: 100 });
  d1.insertRun({ run_id: "run_ver_d_001", owner: d.id, app_id: "rhythm-lanes", settings_hash: h, score: 250, metric: "bpm_score", updated_at: 100 });
  // step-assisted & offline runs.
  d1.insertRun({ run_id: "run_step_001", owner: a.id, app_id: "rhythm-lanes", settings_hash: h, trust: "verified", replayed: 1, next_tick_assisted: 1, score: 9999 });
  d1.insertRun({ run_id: "run_off_001", owner: d.id, app_id: "rhythm-lanes", settings_hash: h, trust: "verified", replayed: 1, offline: 1, score: 5000 });
  // Pool row sneaking into runs_public must never appear.
  d1.insertRun({ run_id: "run_pool_leak", owner: a.id, app_id: "super-backroom-pool", settings_hash: h, score: 999 });

  const def = await ask(null, undefined, "scope=rhythm-lanes");
  checkOraRankTrust(def, { includeOffline: false });
  assert.equal(def.sources.runsPublic, true);
  // Global verified rows: c (900), b (400, t=100), a (400, t=200), d (250).
  assert.deepEqual(def.rows.map(r => [r.playerId, r.score, r.rank, r.trust]), [
    [c.id, 900, 1, "verified"],
    [b.id, 400, 2, "verified"],
    [a.id, 400, 2, "verified"],
    [d.id, 250, 4, "verified"],
  ]);
  assert.equal(def.rows[1].displayName, "BeaconB");
  assert.equal(def.rows[2].avatarP2, customP2);
  assert.doesNotMatch(JSON.stringify(def), /SECRET_PET_NAME/);
  assert.equal(def.rows.some(r => r.trust === "audited"), false);
  assert.equal(def.rows.some(r => r.runId === "run_replayed_0"), false);
  assert.equal(def.rows.some(r => r.runId === "run_settings_chg"), false);
  assert.equal(def.rows.some(r => r.runId === "run_restarted_1"), false);
  assert.equal(def.rows.some(r => r.runId === "run_active_1"), false);
  assert.deepEqual(def.selfReportedRows, []);
  assert.equal(def.selfReportedAvailable, true);
  assert.equal(def.stepAssistedRows.some(r => r.runId === "run_active_1"), false);
  const defSelf = await ask(null, undefined, "scope=rhythm-lanes&includeSelfReported=1");
  assert.equal(defSelf.selfReportedRows.some(r => r.runId === "run_active_1"), false);
  assert.equal(defSelf.selfReportedRows.some(r => r.runId === "run_preverify_1"), true);
  assert.equal(defSelf.selfReportedRows.some(r => r.runId === "run_starter_404"), true);
  assert.equal(def.stepAssistedRows[0].badge, "step-assisted");
  assert.equal(def.offlineRows.length, 0);

  // mode=next_tick returns strictly stepAssistedRows.
  const stepOnly = await ask(null, undefined, "scope=rhythm-lanes&mode=next_tick");
  assert.deepEqual(stepOnly.rows.map(r => r.runId), ["run_step_001"]);

  // includeOffline=true surfaces offline * marker.
  const withOff = await ask(null, undefined, "scope=rhythm-lanes&includeOffline=true&trust=offline");
  assert.equal(withOff.rows.length, 1);
  assert.equal(withOff.rows[0].badge, "offline *");
  assert.equal(withOff.rows[0].offlineMarker, "*");

  // filter=friends & filter=mine require auth; blocked peer `c` MUST vanish from `a`'s friends (kills M17!).
  await ask(null, undefined, "scope=rhythm-lanes&filter=friends", 401);
  await ask(null, undefined, "scope=rhythm-lanes&filter=mine", 401);
  const aFriends = await ask(a, undefined, "scope=rhythm-lanes&filter=friends");
  assert.deepEqual(aFriends.rows.map(r => r.playerId), [b.id, a.id, d.id]);
  const aMine = await ask(a, undefined, "scope=rhythm-lanes&filter=mine");
  assert.deepEqual(aMine.rows.map(r => r.playerId), [a.id]);

  // runId ownership/app/offline enforcement on POST (app_id mismatch -> 403!).
  await ask(a, profile("Alpha", customP2), "scope=rhythm-lanes");
  await ask(a, { action: "score", score: 10, runId: "run_starter_404" }, "scope=rhythm-lanes", 403);
  await ask(a, { action: "score", score: 10, runId: "run_missing_999" }, "scope=rhythm-lanes", 404);
  await ask(a, { action: "score", score: 10, runId: "run_ver_a_001" }, "scope=bricks", 403);
  await ask(a, { action: "score", score: 10, runId: "run_ver_a_001" }, "scope=rhythm-lanes", 200);
  await ask(d, profile("Delta"), "scope=rhythm-lanes");
  await ask(d, { action: "score", score: 10, runId: "run_off_001", offline: false }, "scope=rhythm-lanes", 400);
  await ask(d, { action: "score", score: 10, runId: "run_off_001", offline: true }, "scope=rhythm-lanes", 200);

  // Page scope privacy: uniform 404 (zero existence oracle), owner GET without filter=mine & POST allowed, non-owner POST 404.
  assert.equal((await ask(null, undefined, `scope=page:${pubPage}`)).disabled, false);
  await ask(null, undefined, `scope=page:${privPage}`, 404);
  await ask(b, undefined, `scope=page:${privPage}&filter=mine`, 404);
  await ask(b, undefined, `scope=page:${"9".repeat(32)}&filter=mine`, 404);
  assert.equal((await ask(a, undefined, `scope=page:${privPage}`)).disabled, false);
  assert.equal((await ask(a, undefined, `scope=page:${privPage}&filter=mine`)).disabled, false);
  await ask(b, { action: "score", score: 42 }, `scope=page:${pubPage}`, 404);
  await ask(b, { action: "score", score: 42 }, `scope=page:${privPage}`, 404);
  await ask(a, { action: "score", score: 42 }, `scope=page:${privPage}`, 200);

  // Moderation hides player/run cleanly.
  storage.sql.exec("INSERT INTO league_moderation VALUES(?,?,?,?,?)", "run_ver_b_001", "run", "rhythm-lanes", "bot", 1);
  storage.sql.exec("INSERT INTO league_moderation VALUES(?,?,?,?,?)", c.id, "player", null, "abuse", 1);
  storage.sql.exec("INSERT INTO league_moderation VALUES(?,?,?,?,?)", d.id, "player", null, "abuse", 1);
  const afterMod = await ask(null, undefined, "scope=rhythm-lanes");
  assert.deepEqual(afterMod.rows.map(r => r.playerId), [a.id]);

  // Withdraw works even without league_players profile row (tombstones runs_public!).
  await ask(a, { action: "withdraw" }, "scope=rhythm-lanes");
  assert.deepEqual((await ask(null, undefined, "scope=rhythm-lanes")).rows, []);

  // Fail-closed when env is null (GET -> sources.runsPublic=false; POST with runId -> 503!).
  const noEnv = harness(t, { withGraph: false });
  const closed = await noEnv.ask(null, undefined, "scope=rhythm-lanes");
  assert.equal(closed.sources.runsPublic, false);
  assert.deepEqual(closed.rows, []);
  await noEnv.ask(a, profile("NoEnv"), "scope=rhythm-lanes");
  await noEnv.ask(a, { action: "score", score: 50, runId: "run_foreign_1234" }, "scope=rhythm-lanes", 503);
});

test("R2 remediation oracle: VETO-1 D1 outage 503, VETO-2/HIGH-1 mode x trust & disjoint buckets, H-1 watermark, H-2 NULL/bad flags, H-3 legacy moderation, M-5/F-05/L-1/F-07", async t => {
  // VETO-1: throwing D1 shim fails closed with 503 on both POST runId and GET (never silently swallows!).
  const sBlip = catalogDb();
  t.after(() => sBlip.close());
  const blipEnv = {
    GRAPH: {
      prepare() {
        return {
          bind() { return this; },
          async all() { throw new Error("D1_TIMEOUT"); },
        };
      },
    },
  };
  const postBlip = (viewer, data, q, e = blipEnv) =>
    leagueResponse(new Request(endpoint + q, send(data)), sBlip, viewer, () => true, e);
  await read(postBlip(actor(1), profile("Alice"), "scope=bricks", null), 200);
  await read(postBlip(actor(1), { action: "score", score: 500, runId: "run_foreign_victim_123" }, "scope=bricks"), 503);
  const persisted = sBlip.sql.exec("SELECT count(*) AS n FROM league_entries").toArray()[0].n;
  assert.equal(persisted, 0);
  await read(leagueResponse(new Request(endpoint + "scope=bricks"), sBlip, null, () => true, blipEnv), 503);

  // VETO-2 / M-2 / rev_1 HIGH-1 / rev_2 HIGH-1 / F-01: disjoint buckets & strict mode AND trust intersection.
  const { ask, storage, d1 } = harness(t);
  const p1 = actor(1), p2 = actor(2), p3 = actor(3);
  await ask(p1, profile("One"), "scope=bricks");
  await ask(p2, profile("Two"), "scope=bricks");
  await ask(p3, profile("Three"), "scope=bricks");
  await ask(p1, { action: "score", score: 1000, offline: true, nextTickAssisted: true }, "scope=bricks");
  await ask(p2, { action: "score", score: 50, offline: false, nextTickAssisted: true }, "scope=bricks");
  d1.insertRun({ run_id: "run_off_step_d1", owner: p3.id, app_id: "bricks", settings_hash: "default", offline: 1, next_tick_assisted: 1, score: 500 });
  const bothAll = await ask(null, undefined, "scope=bricks&includeOffline=true&trust=all");
  checkOraRankTrust(bothAll, { includeOffline: true });
  assert.equal(bothAll.rows.length, 3);
  assert.equal(bothAll.stepAssistedRows.length, 1);
  assert.equal(bothAll.stepAssistedRows[0].playerId, p2.id);
  assert.equal(bothAll.stepAssistedRows[0].rank, 1);
  assert.equal(bothAll.offlineRows.length, 2);
  assert.ok(bothAll.offlineRows.every(r => r.badge === "offline * · step-assisted"));
  // mode=next_tick MUST intersect with trust!
  assert.deepEqual((await ask(null, undefined, "scope=bricks&mode=next_tick&trust=verified")).rows, []);
  assert.deepEqual((await ask(null, undefined, "scope=bricks&mode=next_tick&trust=audited")).rows, []);
  assert.deepEqual((await ask(null, undefined, "scope=bricks&mode=next_tick&trust=verified_tier")).rows, []);
  assert.deepEqual((await ask(null, undefined, "scope=bricks&mode=next_tick&trust=self_reported")).rows.map(r => r.playerId), [p2.id]);
  assert.deepEqual((await ask(null, undefined, "scope=bricks&mode=next_tick&trust=offline&includeOffline=false")).rows, []);
  assert.deepEqual((await ask(null, undefined, "scope=bricks&mode=next_tick&trust=offline&includeOffline=true")).rows.map(r => r.playerId), [p1.id, p3.id]);
  assert.deepEqual((await ask(null, undefined, "scope=bricks&mode=next_tick&trust=all&includeOffline=true")).rows.map(r => r.playerId), [p2.id, p1.id, p3.id]);
  assert.deepEqual((await ask(null, undefined, "scope=bricks&mode=continuous&trust=step_assisted")).rows, []);
  assert.deepEqual((await ask(null, undefined, "scope=bricks&mode=continuous&trust=all&includeOffline=true")).rows, []);

  // H-1: pre-withdrawal runs_public row (even if re-verified later with updated_at > cutoff!) MUST NOT resurrect on rejoin.
  const wActor = actor(10);
  const preWd = Date.now() - 5000;
  d1.insertRun({ run_id: "run_pre_wd_1", owner: wActor.id, app_id: "shogi", settings_hash: "default", score: 1234, started_at: preWd, ended_at: preWd, updated_at: Date.now() + 999999 });
  assert.equal((await ask(null, undefined, "scope=shogi")).rows.length, 1);
  await ask(wActor, { action: "withdraw" }, "scope=shogi");
  assert.equal((await ask(null, undefined, "scope=shogi")).rows.length, 0);
  await ask(wActor, profile("Reborn"), "scope=rhythm-lanes");
  assert.equal((await ask(null, undefined, "scope=shogi")).rows.length, 0);
  const postWd = Date.now() + 5000;
  d1.insertRun({ run_id: "run_post_wd_1", owner: wActor.id, app_id: "shogi", settings_hash: "default", score: 456, started_at: postWd, ended_at: postWd, updated_at: postWd });
  invalidateLeagueCache(storage);
  assert.deepEqual((await ask(null, undefined, "scope=shogi")).rows.map(r => r.runId), ["run_post_wd_1"]);

  // H-2: NULL flags and string/hex/space/negative/huge scores in runs_public fail closed (real SQLite + corrupt JS D1 shim).
  const h2Db = new DatabaseSync(":memory:");
  t.after(() => h2Db.close());
  h2Db.exec("CREATE TABLE runs_public(run_id TEXT PRIMARY KEY, owner TEXT, app_id TEXT, settings_hash TEXT, started_at INTEGER, ended_at INTEGER, status TEXT, score REAL, metric TEXT, trust TEXT, replayed INTEGER, offline INTEGER, next_tick_assisted INTEGER, settings_changed INTEGER, restarted INTEGER, updated_at INTEGER)");
  const ins = h2Db.prepare("INSERT INTO runs_public VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)");
  ins.run("r_null_nt", actor(21).id, "checkers", "default", 1, 2, "ended", 777, "points", "verified", 1, 0, null, null, null, 10);
  ins.run("r_hex_score", actor(23).id, "checkers", "default", 1, 2, "ended", "0x10", "points", "verified", 1, 0, 0, 0, 0, 10);
  ins.run("r_spc_score", actor(24).id, "checkers", "default", 1, 2, "ended", "   ", "points", "verified", 1, 0, 0, 0, 0, 10);
  ins.run("r_neg_score", actor(25).id, "checkers", "default", 1, 2, "ended", -5, "points", "verified", 1, 0, 0, 0, 0, 10);
  ins.run("r_big_score", actor(26).id, "checkers", "default", 1, 2, "ended", 1e15, "points", "verified", 1, 0, 0, 0, 0, 10);
  ins.run("r_null_off", actor(27).id, "checkers", "default", 1, 2, "ended", 500, "points", "verified", 1, null, 0, 0, 0, 10);
  for (const name of ["build_sha256", "final_state_hash", "header_json"])
    h2Db.exec(`ALTER TABLE runs_public ADD COLUMN ${name} TEXT`);
  const h2Env = { GRAPH: { prepare: sql => ({ bind(...a) { return { async all() { return { results: h2Db.prepare(sql).all(...a) }; } }; }, async all() { return { results: h2Db.prepare(sql).all() }; } }) } };
  const h2Def = await read(leagueResponse(new Request(endpoint + "scope=checkers"), storage, null, () => true, h2Env), 200);
  assert.deepEqual(h2Def.rows, []);
  assert.deepEqual(h2Def.selfReportedRows, []);
  assert.equal(h2Def.selfReportedAvailable, true);
  assert.deepEqual(h2Def.offlineRows, []);
  const h2DefSelf = await read(leagueResponse(new Request(endpoint + "scope=checkers&includeSelfReported=1"), storage, null, () => true, h2Env), 200);
  assert.deepEqual(h2DefSelf.selfReportedRows.map(r => r.runId), ["r_null_nt"]);
  const h2Res = await read(leagueResponse(new Request(endpoint + "scope=checkers&trust=all&includeOffline=true"), storage, null, () => true, h2Env), 200);
  assert.equal(h2Res.rows.some(r => r.trust === "verified"), false);
  assert.deepEqual(h2Res.rows.map(r => [r.runId, r.trust]), [
    ["r_null_nt", "self_reported"],
    ["r_null_off", "offline"],
  ]);
  // Raw JS corrupt D1 shim returning string scores, arrays, string flags, and NULL offline.
  const shimRows = [
    { run_id: "s_str_999", owner: actor(31).id, app_id: "chess", settings_hash: "default", started_at: 1, ended_at: 2, status: "ended", score: "999", metric: "points", trust: "verified", replayed: 1, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: 10 },
    { run_id: "s_arr_0", owner: actor(32).id, app_id: "chess", settings_hash: "default", started_at: 1, ended_at: 2, status: "ended", score: [], metric: "points", trust: "verified", replayed: 1, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: 10 },
    { run_id: "s_str_off", owner: actor(33).id, app_id: "chess", settings_hash: "default", started_at: 1, ended_at: 2, status: "ended", score: 500, metric: "points", trust: "verified", replayed: 1, offline: "0", next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: 10 },
    { run_id: "s_str_rep", owner: actor(34).id, app_id: "chess", settings_hash: "default", started_at: 1, ended_at: 2, status: "ended", score: 501, metric: "points", trust: "verified", replayed: "1", offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: 10 },
    { run_id: "s_null_off", owner: actor(35).id, app_id: "chess", settings_hash: "default", started_at: 1, ended_at: 2, status: "ended", score: 502, metric: "points", trust: "verified", replayed: 1, offline: null, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: 10 },
  ];
  const shimEnv = { GRAPH: { prepare: sql => ({ bind() { return { async all() { return { results: sql.includes("sqlite_master") ? [{ ok: 1 }] : shimRows }; } }; }, async all() { return { results: sql.includes("sqlite_master") ? [{ ok: 1 }] : shimRows }; } }) } };
  const shimRes = await read(leagueResponse(new Request(endpoint + "scope=chess&trust=all&includeOffline=true"), storage, null, () => true, shimEnv), 200);
  assert.equal(shimRes.rows.some(r => r.trust === "verified"), false);
  assert.deepEqual(shimRes.rows.map(r => r.runId), ["s_str_rep", "s_null_off", "s_str_off"]);
  assert.equal(shimRes.rows[0].trust, "self_reported");
  assert.equal(shimRes.rows[1].trust, "offline");
  assert.equal(shimRes.rows[2].trust, "offline");

  // H-3: legacy moderation filters BEFORE competition ranking and LIMIT 100.
  for (let i = 1; i <= 101; i++) {
    const u = actor(1000 + i);
    await ask(u, profile("L" + i), "game=euchre-table&difficulty=2");
    await ask(u, { action: "score", score: 2000 - i }, "game=euchre-table&difficulty=2");
    await ask(u, { action: "score", score: 2000 - i }, "game=pacifism&difficulty=21");
    await ask(u, { action: "result", score: 2000 - i, frames: 300, control: "touch" }, "game=wake-rush&difficulty=0&stage=0&lap=0&control=all&sort=best");
  }
  const banned = actor(1001);
  storage.sql.exec("INSERT INTO league_moderation VALUES(?,?,?,?,?)", banned.id, "player", null, "abuse", 1);
  for (const q of [
    "game=euchre-table&difficulty=2",
    "game=pacifism&difficulty=21",
    "game=wake-rush&difficulty=0&stage=0&lap=0&control=all&sort=best",
  ]) {
    const leg = await ask(null, undefined, q);
    assert.equal(leg.rows.length, 100, q);
    assert.equal(leg.rows[0].id, actor(1002).id, q);
    assert.equal(leg.rows[0].rank, 1, q);
    assert.equal(leg.rows.at(-1).id, actor(1101).id, q);
    assert.equal(leg.rows.some(r => r.id === banned.id), false, q);
  }

  // M-5 / F-05 / L-1 / F-07: alias sanitization, validText invisibles, 32-cohort cap, case-insensitive content-type.
  const aliasBad = actor(50);
  storage.sql.exec("CREATE TABLE IF NOT EXISTS display_profiles(id TEXT PRIMARY KEY, alias TEXT NOT NULL, hue INTEGER)");
  storage.sql.exec("INSERT INTO display_profiles VALUES(?,?,?)", aliasBad.id, "<script>alert(1)</script>\u202e" + "X".repeat(10000), 120);
  d1.insertRun({ run_id: "run_alias_bad", owner: aliasBad.id, app_id: "mancala", settings_hash: "default", score: 50 });
  const mancala = await ask(null, undefined, "scope=mancala");
  assert.ok(mancala.rows[0].displayName.length <= 24);
  assert.doesNotMatch(mancala.rows[0].displayName, /<script>|\u202e/);
  for (const badName of ["a\u200bb", "ok\u00adb", "p\u3164", "p\uffa0"]) {
    await ask(p1, profile(badName), "scope=bricks", 400);
  }
  await ask(p1, { action: "score", score: 11 }, "scope=reversi", 200, { headers: { "content-type": "APPLICATION/JSON" } });
  for (let cIdx = 0; cIdx < 32; cIdx++) {
    await ask(p1, { action: "score", score: 10 + cIdx, cohort: `c-${cIdx}` }, "scope=captest", 200, { admit: true });
  }
  await ask(p1, { action: "score", score: 99, cohort: "c-0" }, "scope=captest", 200);
  await ask(p1, { action: "score", score: 99, cohort: "c-32" }, "scope=captest", 409);
});

test("#27669 & #27700 oracle: all flagship apps + 10+ accounts + 1000-row & 2000-row latency benchmark", async t => {
  const { ask, d1, storage } = harness(t);
  const flagship = [
    "shogi", "rhythm-lanes", "connect-four", "reversi", "mancala",
    "checkers", "chess", "metronome-tap-tempo", "pool-chemistry",
  ];
  const p1 = actor(1);
  await ask(p1, profile("Flagship"), "scope=shogi");
  for (const app of flagship) {
    const postHidden = await ask(p1, { action: "score", score: 123, metric: "points", cohort: "season-1" }, `scope=${app}&cohort=season-1`);
    assert.equal(postHidden.disabled, false);
    assert.equal(postHidden.selfReportedAvailable, true);
    assert.deepEqual(postHidden.selfReportedRows, []);
    const post = await ask(null, undefined, `scope=${app}&cohort=season-1&includeSelfReported=1`);
    assert.equal(post.disabled, false);
    assert.equal(post.selfReportedRows[0].score, 123);
    assert.equal(post.selfReportedRows[0].metric, "points");
  }
  // 10+ eligible verified accounts with ties.
  for (let i = 1; i <= 15; i++) {
    d1.insertRun({
      run_id: `run_ten_${i.toString().padStart(3, "0")}`,
      owner: actor(i).id,
      app_id: "shogi",
      settings_hash: "default",
      score: i <= 3 ? 500 : 500 - i,
      updated_at: 2000 + i,
    });
  }
  const ten = await ask(null, undefined, "scope=shogi");
  assert.equal(ten.rows.length, 15);
  assert.deepEqual(ten.rows.slice(0, 4).map(r => r.rank), [1, 1, 1, 4]);

  const measure = async (label, count, hash) => {
    const pct = (arr, p) => arr[Math.min(arr.length - 1, Math.ceil(p * arr.length) - 1)];
    const statsOf = arr => {
      const s = [...arr].sort((a, b) => a - b);
      return { p50: pct(s, 0.5), p95: pct(s, 0.95), p99: pct(s, 0.99), max: s[s.length - 1] };
    };
    const coldSamples = [];
    for (let k = 0; k < 5; k++) {
      invalidateLeagueCache(storage);
      const start = performance.now();
      const res = await ask(null, undefined, `scope=bricks&cohort=${hash}`);
      const elapsed = performance.now() - start;
      assert.equal(res.rows.length, 100);
      coldSamples.push(elapsed);
    }
    const cold = statsOf(coldSamples);
    console.log(`M2b ${label} cold (N=${count}, 5 samples) ms: p50=${cold.p50.toFixed(2)} p95=${cold.p95.toFixed(2)} p99=${cold.p99.toFixed(2)} max=${cold.max.toFixed(2)}`);

    const samples = [];
    for (let k = 0; k < 25; k++) {
      const start = performance.now();
      const res = await ask(null, undefined, `scope=bricks&cohort=${hash}`);
      const elapsed = performance.now() - start;
      assert.equal(res.rows.length, 100);
      samples.push(elapsed);
    }
    const stats = statsOf(samples);
    console.log(`M2b ${label} warm (N=${count}, 25 samples) ms: p50=${stats.p50.toFixed(2)} p95=${stats.p95.toFixed(2)} p99=${stats.p99.toFixed(2)} max=${stats.max.toFixed(2)}`);
    return { cold, warm: stats };
  };

  // Verify mock D1 schema creates the partial index runs_public_board_rank (src/runs.mjs:101).
  const idxRows = d1.db.prepare("SELECT name, sql FROM sqlite_master WHERE type='index' AND name='runs_public_board_rank'").all();
  assert.equal(idxRows.length, 1, "mock D1 schema must create runs_public_board_rank partial index");
  assert.match(idxRows[0].sql, /WHERE status='ended' AND score IS NOT NULL/i);

  // 1000-row benchmark in `runs_public`.
  const benchHash = "f".repeat(64);
  for (let i = 1; i <= 1000; i++) {
    d1.insertRun({
      run_id: `run_bench_${i.toString().padStart(4, "0")}`,
      owner: actor(100 + i).id,
      app_id: "bricks",
      settings_hash: benchHash,
      score: (i * 37) % 10000,
      updated_at: 5000 + i,
    });
  }
  const s1000 = await measure("1000-row leaderboard latency", 1000, benchHash);
  assert.ok(s1000.warm.p50 < 5, `expected N=1000 warm p50 < 5ms, got ${s1000.warm.p50.toFixed(2)}ms`);
  assert.ok(s1000.warm.p95 < 100, `expected N=1000 warm p95 < 100ms, got ${s1000.warm.p95.toFixed(2)}ms`);

  // 2000-row benchmark (reported honestly; covering index + partial index from runsPublicSchemaSql).
  for (let i = 1001; i <= 2000; i++) {
    d1.insertRun({
      run_id: `run_bench_${i.toString().padStart(4, "0")}`,
      owner: actor(100 + i).id,
      app_id: "bricks",
      settings_hash: benchHash,
      score: (i * 37) % 10000,
      updated_at: 5000 + i,
    });
  }
  invalidateLeagueCache(storage);
  await measure("2000-row leaderboard latency", 2000, benchHash);
});

test("workerd oracle: Miniflare serves legacy + generalized id.leaderboard/v1 + Pool veto with zero CORS and private no-store", async t => {
  const require = createRequire(import.meta.url);
  const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
  const { outputFiles } = await build({
    entryPoints: [fileURLToPath(new URL("../src/public.ts", import.meta.url))], format: "esm", bundle: true,
    write: false, external: ["cloudflare:*", "node:*"],
  });
  const options = {
    cf: {},
    workers: [{
      name: "league-gen",
      modules: [{ type: "ESModule", path: "public.mjs", contents: outputFiles[0].text }],
      compatibilityDate: "2026-10-01",
      compatibilityFlags: ["nodejs_compat"],
      durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
      serviceBindings: {
        STARTER: () => new Response("<html><body></body></html>", { headers: { "content-type": "text/html" } }),
      },
    }],
  };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());

  // Legacy pacifism intact.
  const pac = await read(mf.dispatchFetch(endpoint + "game=pacifism&difficulty=21"));
  assert.deepEqual(pac, { viewer: null, profile: null, following: [], rows: [], best: null, selfReported: true });

  // Pool veto on GET & POST.
  const poolGet = await read(mf.dispatchFetch(endpoint + "scope=super-backroom-pool"));
  checkOraRankTrust(poolGet, { pool: true });
  const poolPost = await read(mf.dispatchFetch(endpoint + "scope=super-backroom-pool", send({ action: "score", score: 1 })), 403);
  assert.equal(poolPost.disabled, true);
  assert.equal(poolPost.reason, "pool_has_no_score");

  // Generalized scopes work cleanly (sources.runsPublic=false until public.ts passes this.env).
  for (const app of ["shogi", "rhythm-lanes", "pool-chemistry"]) {
    const res = await read(mf.dispatchFetch(endpoint + `scope=${app}`));
    assert.equal(res.format, "id.leaderboard/v1");
    assert.equal(res.disabled, false);
    assert.equal(res.sources.runsPublic, false);
    checkOraRankTrust(res);
  }

  // Auth + cross-origin rejections.
  await read(mf.dispatchFetch(endpoint + "scope=shogi&filter=mine"), 401);
  await read(mf.dispatchFetch(endpoint + "scope=shogi", send({ action: "score", score: 1 }, { origin: "https://evil.test" })), 403);
  await read(mf.dispatchFetch(endpoint + "scope=shogi", send({ action: "score", score: 1 })), 401);
});

test("R3 regression oracle: R2-H1 offlineStepMap, R2-M4 watermark ended_at/updated_at, R2-M1 post-commit D1, R2-M2 mode echo, R2-M3 mergeShard flags/scope/upd, R2-L1/L2 hygiene & upstream solo boards", async t => {
  // R2-H1: plain offline row MUST NOT shadow offline+nextTickAssisted row for the same player (entries + runs_public).
  const { ask, storage, d1 } = harness(t);
  const alice = actor(1), bob = actor(2), carol = actor(3);
  await ask(alice, profile("Alice"), "scope=shogi");
  await ask(alice, { action: "score", score: 10, offline: true }, "scope=shogi");
  await ask(alice, { action: "score", score: 9999, offline: true, nextTickAssisted: true }, "scope=shogi");
  await ask(alice, { action: "score", score: 77, offline: false, nextTickAssisted: true }, "scope=shogi");
  d1.insertRun({ run_id: "run_bob_off_plain", owner: bob.id, app_id: "shogi", settings_hash: "default", offline: 1, next_tick_assisted: 0, score: 5 });
  d1.insertRun({ run_id: "run_bob_off_step", owner: bob.id, app_id: "shogi", settings_hash: "default", offline: 1, next_tick_assisted: 1, score: 8888 });
  d1.insertRun({ run_id: "run_carol_off_step", owner: carol.id, app_id: "shogi", settings_hash: "default", offline: 1, next_tick_assisted: 1, score: 7777 });

  const offAll = await ask(null, undefined, "scope=shogi&trust=offline&includeOffline=true");
  checkOraRankTrust(offAll, { includeOffline: true });
  assert.equal(offAll.mode, "all");
  assert.deepEqual(offAll.offlineRows.map(r => [r.playerId, r.score, r.nextTickAssisted]), [
    [alice.id, 10, false],
    [bob.id, 5, false],
    [alice.id, 9999, true],
    [bob.id, 8888, true],
    [carol.id, 7777, true],
  ]);
  assert.deepEqual(offAll.rows.map(r => [r.playerId, r.score, r.nextTickAssisted]), [
    [alice.id, 10, false],
    [bob.id, 5, false],
    [alice.id, 9999, true],
    [bob.id, 8888, true],
    [carol.id, 7777, true],
  ]);
  const offCont = await ask(null, undefined, "scope=shogi&trust=offline&mode=continuous&includeOffline=true");
  assert.equal(offCont.mode, "continuous");
  assert.deepEqual(offCont.rows.map(r => [r.playerId, r.score, r.nextTickAssisted]), [
    [alice.id, 10, false],
    [bob.id, 5, false],
  ]);
  const offStep = await ask(null, undefined, "scope=shogi&trust=offline&mode=next_tick&includeOffline=true");
  assert.equal(offStep.mode, "next_tick");
  assert.deepEqual(offStep.rows.map(r => [r.playerId, r.score, r.nextTickAssisted, r.badge]), [
    [alice.id, 9999, true, "offline * · step-assisted"],
    [bob.id, 8888, true, "offline * · step-assisted"],
    [carol.id, 7777, true, "offline * · step-assisted"],
  ]);
  const allStep = await ask(null, undefined, "scope=shogi&trust=all&mode=next_tick&includeOffline=true");
  assert.equal(allStep.mode, "next_tick");
  assert.deepEqual(allStep.rows.map(r => [r.playerId, r.score, r.offline, r.nextTickAssisted]), [
    [alice.id, 77, false, true],
    [alice.id, 9999, true, true],
    [bob.id, 8888, true, true],
    [carol.id, 7777, true, true],
  ]);

  // R2-M2: honest body.mode round-trips directly into mergeShardStandings without dropping step-assisted rows.
  const allOmitted = await ask(null, undefined, "scope=shogi&trust=all&includeOffline=true");
  assert.equal(allOmitted.mode, "all");
  const roundTripped = mergeShardStandings([allOmitted.rows.map(r => ({ ...r, scope: "shogi" }))], {
    includeOffline: true,
    trust: allOmitted.trustFilter,
    mode: allOmitted.mode,
  });
  assert.equal(roundTripped.length, allOmitted.rows.length);
  assert.equal(roundTripped.some(r => r.nextTickAssisted && r.offline), true);
  assert.equal((await ask(null, undefined, "scope=shogi&trust=step_assisted")).mode, "next_tick");
  assert.equal((await ask(null, undefined, "scope=shogi")).mode, "continuous");

  // R2-M4: watermark fails closed on ended_at === null and negative updated_at never falls back.
  const wmUser = actor(11);
  await ask(wmUser, profile("WmUser"), "scope=mancala");
  await ask(wmUser, { action: "withdraw" }, "scope=mancala");
  const cutoff = storage.sql.exec("SELECT withdrawn_at FROM league_optout_watermarks WHERE id=?", wmUser.id).toArray()[0].withdrawn_at;
  await ask(wmUser, profile("WmRejoin"), "scope=chess");
  const wmRows = [
    { run_id: "r_wm_null_end", owner: wmUser.id, app_id: "mancala", settings_hash: "default", started_at: cutoff + 100, ended_at: null, status: "ended", score: 900, metric: "points", trust: "verified", replayed: 1, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: cutoff + 200 },
    { run_id: "r_wm_both_null", owner: wmUser.id, app_id: "mancala", settings_hash: "default", started_at: cutoff + 100, ended_at: null, status: "ended", score: 850, metric: "points", trust: "verified", replayed: 1, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: null },
    { run_id: "r_wm_neg_upd", owner: wmUser.id, app_id: "mancala", settings_hash: "default", started_at: cutoff + 100, ended_at: cutoff + 200, status: "ended", score: 800, metric: "points", trust: "verified", replayed: 1, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: -1 },
    { run_id: "r_wm_post_ok", owner: wmUser.id, app_id: "mancala", settings_hash: "default", started_at: cutoff + 100, ended_at: cutoff + 200, status: "ended", score: 50, metric: "points", trust: "verified", replayed: 1, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: cutoff + 200 },
  ];
  wmRows.forEach(withReceipt);
  const wmEnv = {
    ...proofEnv,
    GRAPH: {
      prepare: sql => ({
        bind() { return { async all() { return { results: sql.includes("sqlite_master") ? [{ ok: 1 }] : wmRows }; } }; },
        async all() { return { results: sql.includes("sqlite_master") ? [{ ok: 1 }] : wmRows }; },
      }),
    },
  };
  const wmRes = await read(leagueResponse(new Request(endpoint + "scope=mancala"), storage, null, () => true, wmEnv), 200);
  assert.deepEqual(wmRes.rows.map(r => r.runId), ["r_wm_post_ok"]);

  // R2-M1: POST without runId returns HTTP 200 standingsUnavailable:true when D1 fails after SQLite commit.
  const sPost = catalogDb();
  t.after(() => sPost.close());
  const badEnv = {
    GRAPH: {
      prepare: () => ({
        bind() { return this; },
        async all() { throw new Error("D1_TIMEOUT"); },
      }),
    },
  };
  const profDegraded = await read(leagueResponse(new Request(endpoint + "scope=shogi", send(profile("Resilient"))), sPost, alice, () => true, badEnv), 200);
  assert.equal(profDegraded.ok, true);
  assert.equal(profDegraded.standingsUnavailable, true);
  assert.equal(profDegraded.sources.entries, false);
  const scoreDegraded = await read(leagueResponse(new Request(endpoint + "scope=shogi", send({ action: "score", score: 555, cohort: "timeout-ok" })), sPost, alice, () => true, badEnv), 200);
  assert.equal(scoreDegraded.ok, true);
  assert.equal(scoreDegraded.standingsUnavailable, true);
  assert.equal(scoreDegraded.sources.entries, true);
  assert.equal(sPost.sql.exec("SELECT score FROM league_entries WHERE id=? AND cohort=?", alice.id, "timeout-ok").toArray()[0].score, 555);
  // POST WITH runId STILL fails closed with 503 and 0 extra persisted rows.
  await read(leagueResponse(new Request(endpoint + "scope=shogi", send({ action: "score", score: 666, cohort: "runid-fail", runId: "run_should_fail_503" })), sPost, alice, () => true, badEnv), 503);
  assert.equal(sPost.sql.exec("SELECT count(*) AS n FROM league_entries WHERE cohort=?", "runid-fail").toArray()[0].n, 0);

  // R2-M3: mergeShardStandings fail-closed non-boolean flags, empty scope fallback, negative updatedAt clamp.
  const numMerged = mergeShardStandings([[{
    playerId: alice.id, scope: "", appId: "shogi", score: 999, trust: "verified",
    offline: 1, nextTickAssisted: "1", adjusted: {}, updatedAt: -5,
  }, {
    playerId: bob.id, scope: "shogi", score: 100, trust: "verified", updatedAt: 0,
  }, {
    playerId: carol.id, scope: "shogi", score: 100, trust: "verified", updatedAt: -5,
  }]], { trust: "verified", includeOffline: false });
  assert.deepEqual(numMerged.map(r => [r.playerId, r.scope, r.updatedAt]), [
    [bob.id, "shogi", 0],
    [carol.id, "shogi", Number.MAX_SAFE_INTEGER],
  ]);
  const numAll = mergeShardStandings([[{
    playerId: alice.id, scope: "", appId: "shogi", score: 999, trust: "verified",
    offline: 1, nextTickAssisted: "1", adjusted: {},
  }]], { trust: "all", includeOffline: true });
  assert.deepEqual(numAll.map(r => [r.scope, r.trust, r.offline, r.nextTickAssisted, r.adjusted]), [
    ["shogi", "offline", true, true, true],
  ]);

  // R2-L1: Hangul fillers, CGJ, Braille blank rejected; read-side metric & run_id sanitized; POST metric HTML rejected.
  for (const badName of ["a\u115fb", "\u115f", "\u1160", "a\u034fb", "\u2800"]) {
    await ask(alice, profile(badName), "scope=shogi", 400);
  }
  await ask(alice, { action: "score", score: 10, metric: "<script>alert(1)</script>" }, "scope=shogi", 400);
  const corruptReadRows = [
    { run_id: "<script>\u202e</script>", owner: alice.id, app_id: "checkers", settings_hash: "default", started_at: 1, ended_at: 2, status: "ended", score: 42, metric: "<img src=x onerror=1>\u202e\u0000", trust: "verified", replayed: 1, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: 10 },
    { run_id: "ok_run_1", owner: bob.id, app_id: "checkers", settings_hash: "default", started_at: 1, ended_at: 2, status: "ended", score: 40, metric: "points", trust: "verified", replayed: 1, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: 10 },
  ];
  const corruptEnv = {
    GRAPH: {
      prepare: sql => ({
        bind() { return { async all() { return { results: sql.includes("sqlite_master") ? [{ ok: 1 }] : corruptReadRows }; } }; },
        async all() { return { results: sql.includes("sqlite_master") ? [{ ok: 1 }] : corruptReadRows }; },
      }),
    },
  };
  const corruptDef = await read(leagueResponse(new Request(endpoint + "scope=checkers"), storage, null, () => true, corruptEnv), 200);
  assert.deepEqual(corruptDef.selfReportedRows, []);
  assert.equal(corruptDef.selfReportedAvailable, true);
  const corruptRes = await read(leagueResponse(new Request(endpoint + "scope=checkers&includeSelfReported=1"), storage, null, () => true, corruptEnv), 200);
  assert.equal(corruptRes.selfReportedRows[0].metric, null);
  assert.equal("runId" in corruptRes.selfReportedRows[0], false);
  assert.equal(corruptRes.selfReportedRows[1].metric, "points");
  assert.equal(corruptRes.selfReportedRows[1].runId, "ok_run_1");

  // R2-L2: tighter d1TableExists, POST charset validation, runId status/next_tick_assisted/moderation checks.
  const makeErrEnv = msg => ({
    GRAPH: {
      prepare: () => ({
        bind() { return this; },
        async all() { throw new Error(msg); },
      }),
    },
  });
  await read(leagueResponse(new Request(endpoint + "scope=reversi"), storage, null, () => true, makeErrEnv("D1_TIMEOUT: no such table: runs_public")), 503);
  await read(leagueResponse(new Request(endpoint + "scope=reversi"), storage, null, () => true, makeErrEnv("no such table: other_tbl")), 503);
  const missingTbl = await read(leagueResponse(new Request(endpoint + "scope=reversi"), storage, null, () => true, makeErrEnv("D1_ERROR: no such table: runs_public: SQLITE_ERROR")), 200);
  assert.equal(missingTbl.sources.runsPublic, false);
  await ask(alice, { action: "score", score: 10 }, "scope=reversi", 415, { headers: { "content-type": "application/json; charset=iso-8859-1" } });
  await ask(alice, { action: "score", score: 10 }, "scope=reversi", 200, { headers: { "content-type": 'application/json; charset="UTF-8"' } });
  d1.insertRun({ run_id: "run_active_001", owner: alice.id, app_id: "reversi", settings_hash: "default", status: "active", score: 50 });
  d1.insertRun({ run_id: "run_step_001", owner: alice.id, app_id: "reversi", settings_hash: "default", status: "ended", next_tick_assisted: 1, score: 50 });
  d1.insertRun({ run_id: "run_mod_001", owner: alice.id, app_id: "reversi", settings_hash: "default", status: "ended", score: 50 });
  storage.sql.exec("INSERT INTO league_moderation VALUES(?,?,?,?,?)", "run_mod_001", "run", "reversi", "cheating", 1);
  await ask(alice, { action: "score", score: 50, runId: "run_active_001" }, "scope=reversi", 400);
  await ask(alice, { action: "score", score: 50, runId: "run_step_001", nextTickAssisted: false }, "scope=reversi", 400);
  await ask(alice, { action: "score", score: 50, runId: "run_step_001", nextTickAssisted: true }, "scope=reversi", 200);
  await ask(alice, { action: "score", score: 50, runId: "run_mod_001" }, "scope=reversi", 403);

  // R2-C2-02 / R2-C2-03 / VETO-R3-1: real 6x and 8x full-hex percent-encoded pool & Braille blank excluded.
  const enc6 = "%252525252570%25252525256f%25252525256f%25252525256c";
  const enc8 = "%2525252525252570%252525252525256f%252525252525256f%252525252525256c";
  assert.equal(isPoolExcluded(enc6), true);
  assert.equal(isPoolExcluded(enc8), true);
  assert.equal(isPoolExcluded("p\u2800ool"), true);
  assert.equal(mergeShardStandings([[{ playerId: alice.id, scope: enc6, score: 99, trust: "verified" }]]).length, 0);
  assert.equal(mergeShardStandings([[{ playerId: alice.id, scope: enc8, score: 99, trust: "verified" }]]).length, 0);

  // Upstream merge check: hasSoloBoard / validPoints preserved & unified with generalized moderation + Pool exclusion.
  const sSolo = catalogDb();
  t.after(() => sSolo.close());
  const soloAsk = (who, body, q, status = 200) =>
    read(leagueResponse(new Request(endpoint + q, body ? send(body) : undefined), sSolo, who, () => true, null), status);
  await soloAsk(alice, profile("SoloA"), "game=bricks&difficulty=2");
  await soloAsk(bob, profile("SoloB"), "game=bricks&difficulty=2");
  await soloAsk(alice, { action: "score", score: 99 }, "game=bricks&difficulty=2", 400);
  await soloAsk(alice, { action: "score", score: 400 }, "game=bricks&difficulty=2", 200);
  await soloAsk(bob, { action: "score", score: 300 }, "game=bricks&difficulty=2", 200);
  const soloGen = await soloAsk(null, undefined, "scope=bricks&trust=self_reported");
  assert.deepEqual(soloGen.rows.map(r => [r.playerId, r.score, r.cohort]), [
    [alice.id, 400, "2"],
    [bob.id, 300, "2"],
  ]);
  sSolo.sql.exec("INSERT INTO league_moderation VALUES(?,?,?,?,?)", alice.id, "player", "bricks", "abuse", 1);
  invalidateLeagueCache(sSolo);
  const soloMod = await soloAsk(null, undefined, "game=bricks&difficulty=2");
  assert.deepEqual(soloMod.rows.map(r => [r.id, r.rank]), [[bob.id, 1]]);
  const soloGenMod = await soloAsk(null, undefined, "scope=bricks&trust=self_reported");
  assert.deepEqual(soloGenMod.rows.map(r => r.playerId), [bob.id]);

  // R4 regression oracles: R3-M1, R3-M2, R3-L1, R3-L3 (unbalanced charset, Khmer vowels, negative timestamps).
  // R3-M1: POST with runId where 3rd D1 call (trailing standings read) fails returns 200 standingsUnavailable:true.
  const sFlaky = catalogDb();
  t.after(() => sFlaky.close());
  await read(leagueResponse(new Request(endpoint + "scope=shogi", send(profile("Flaky"))), sFlaky, alice, () => true, null), 200);
  let flakyCalls = 0;
  const flakyEnv = {
    GRAPH: {
      prepare: sql => {
        const exec = async () => {
          if (++flakyCalls >= 3) throw new Error("D1_TIMEOUT");
          return {
            results: sql.includes("sqlite_master")
              ? [{ ok: 1 }]
              : [{ owner: alice.id, app_id: "shogi", status: "ended", offline: 0, next_tick_assisted: 0 }],
          };
        };
        return { bind: () => ({ all: exec }), all: exec };
      },
    },
  };
  const flakyRes = await read(
    leagueResponse(new Request(endpoint + "scope=shogi", send({ action: "score", score: 123, cohort: "flaky-commit", runId: "run_flaky_001" })), sFlaky, alice, () => true, flakyEnv),
    200,
  );
  assert.equal(flakyRes.ok, true);
  assert.equal(flakyRes.standingsUnavailable, true);
  assert.equal(flakyRes.sources.entries, true);
  assert.equal(flakyCalls, 3);
  assert.equal(sFlaky.sql.exec("SELECT count(*) AS n FROM league_entries WHERE cohort=?", "flaky-commit").toArray()[0].n, 1);
  const wdDegraded = await read(
    leagueResponse(new Request(endpoint + "scope=shogi", send({ action: "withdraw" })), sFlaky, alice, () => true, badEnv),
    200,
  );
  assert.equal(wdDegraded.ok, true);
  assert.equal(wdDegraded.standingsUnavailable, true);
  assert.equal(wdDegraded.sources.entries, false);
  assert.equal(sFlaky.sql.exec("SELECT count(*) AS n FROM league_entries WHERE scope=?", "shogi").toArray()[0].n, 0);

  // R3-M2: updated_at null/undefined, watermark-less ended_at null, and inverted started_at > ended_at fail closed.
  const wmRowsR4 = [
    { run_id: "r_wm_upd_null", owner: wmUser.id, app_id: "go", settings_hash: "default", started_at: cutoff + 100, ended_at: cutoff + 200, status: "ended", score: 900, metric: "points", trust: "verified", replayed: 1, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: null },
    { run_id: "r_wm_upd_undef", owner: wmUser.id, app_id: "go", settings_hash: "default", started_at: cutoff + 100, ended_at: cutoff + 200, status: "ended", score: 890, metric: "points", trust: "verified", replayed: 1, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0 },
    { run_id: "r_wm_inverted", owner: wmUser.id, app_id: "go", settings_hash: "default", started_at: cutoff + 300, ended_at: cutoff + 200, status: "ended", score: 880, metric: "points", trust: "verified", replayed: 1, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: cutoff + 400 },
    { run_id: "r_nowm_end_null", owner: alice.id, app_id: "go", settings_hash: "default", started_at: 100, ended_at: null, status: "ended", score: 700, metric: "points", trust: "verified", replayed: 1, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: 200 },
    { run_id: "r_nowm_start_null", owner: alice.id, app_id: "go", settings_hash: "default", started_at: null, ended_at: 200, status: "ended", score: 690, metric: "points", trust: "verified", replayed: 1, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: 200 },
    { run_id: "r_nowm_inverted", owner: alice.id, app_id: "go", settings_hash: "default", started_at: 300, ended_at: 200, status: "ended", score: 680, metric: "points", trust: "verified", replayed: 1, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: 400 },
    { run_id: "r_nowm_ok", owner: bob.id, app_id: "go", settings_hash: "default", started_at: 100, ended_at: 200, status: "ended", score: 42, metric: "points", trust: "verified", replayed: 1, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: 200 },
  ];
  wmRowsR4.forEach(withReceipt);
  const wmEnvR4 = {
    ...proofEnv,
    GRAPH: {
      prepare: sql => {
        const exec = async () => ({ results: sql.includes("sqlite_master") ? [{ ok: 1 }] : wmRowsR4 });
        return { bind: () => ({ all: exec }), all: exec };
      },
    },
  };
  const wmResR4 = await read(leagueResponse(new Request(endpoint + "scope=go"), storage, null, () => true, wmEnvR4), 200);
  assert.deepEqual(wmResR4.rows.map(r => r.runId), ["r_nowm_ok"]);

  // R3-L1: mergeShardStandings skips invisible/punctuation-only scope, fails closed on null flags, rejects bogus mode.
  const r4Merged = mergeShardStandings([[
    { playerId: alice.id, scope: "\u2800", appId: "shogi", score: 50, trust: "verified" },
    { playerId: bob.id, scope: "\u200b", appId: "shogi", score: 40, trust: "verified" },
    { playerId: carol.id, scope: "---", appId: "shogi", score: 30, trust: "verified" },
    { playerId: alice.id, scope: "go", score: 999, trust: "verified", offline: null, nextTickAssisted: null, adjusted: null },
  ]], { trust: "all", includeOffline: true });
  assert.deepEqual(
    r4Merged.map(r => [r.playerId, r.scope, r.trust, r.offline, r.nextTickAssisted, r.adjusted]),
    [
      [alice.id, "shogi", "verified", false, false, false],
      [bob.id, "shogi", "verified", false, false, false],
      [carol.id, "shogi", "verified", false, false, false],
      [alice.id, "go", "offline", true, true, true],
    ],
  );
  assert.deepEqual(
    mergeShardStandings([[{ playerId: alice.id, scope: "shogi", score: 50, trust: "verified", nextTickAssisted: true }]], { mode: "bogus", trust: "all" }),
    [],
  );

  // R3-L3: unbalanced charset quotes -> 415; Khmer inherent vowels U+17B4 / U+17B5 rejected -> 400.
  await ask(alice, { action: "score", score: 10 }, "scope=reversi", 415, { headers: { "content-type": 'application/json; charset="utf-8' } });
  await ask(alice, { action: "score", score: 10 }, "scope=reversi", 415, { headers: { "content-type": 'application/json; charset=utf-8"' } });
  await ask(alice, { action: "score", score: 10 }, "scope=reversi", 415, { headers: { "content-type": 'application/json; charset="' } });
  await ask(alice, profile("a\u17b4b"), "scope=shogi", 400);
  await ask(alice, profile("\u17b5"), "scope=shogi", 400);

  // rev_1/rev_2 LOW-2: negative league_entries.updated_at & wake_rankings.posted clamp to MAX_SAFE_INTEGER (lose tie-break).
  const sTie = catalogDb();
  t.after(() => sTie.close());
  const tieAsk = (who, body, q, status = 200) =>
    read(leagueResponse(new Request(endpoint + q, body ? send(body) : undefined), sTie, who, () => true, null), status);
  await tieAsk(alice, profile("NegA"), "scope=go");
  await tieAsk(bob, profile("PosB"), "scope=go");
  sTie.sql.exec("INSERT INTO league_entries VALUES(?,?,?,?,?,?,?,?,?,?,?)", alice.id, "go", "default", 500, "points", "self_reported", 0, 0, 0, null, -100);
  sTie.sql.exec("INSERT INTO league_entries VALUES(?,?,?,?,?,?,?,?,?,?,?)", bob.id, "go", "default", 500, "points", "self_reported", 0, 0, 0, null, 1000);
  const entTie = await tieAsk(null, undefined, "scope=go&trust=self_reported");
  assert.deepEqual(entTie.rows.map(r => [r.playerId, r.updatedAt]), [
    [bob.id, 1000],
    [alice.id, Number.MAX_SAFE_INTEGER],
  ]);
  sTie.sql.exec("INSERT INTO wake_rankings VALUES(?,?,?,?,?,?,?,?,?,?)", alice.id, 0, 0, 0, "best", "all", "keyboard", 700, 100, -50);
  sTie.sql.exec("INSERT INTO wake_rankings VALUES(?,?,?,?,?,?,?,?,?,?)", bob.id, 0, 0, 0, "best", "all", "keyboard", 700, 100, 500);
  const wakeTie = await tieAsk(null, undefined, "scope=wake-rush&trust=self_reported");
  assert.deepEqual(wakeTie.rows.map(r => [r.playerId, r.updatedAt]), [
    [bob.id, 500],
    [alice.id, Number.MAX_SAFE_INTEGER],
  ]);
});

test("Unicode dash pool scope normalization oracle (#28234) • GET 200 disabled and POST 403 for all Unicode dash and ideographic full stop variants", async (t) => {
  // Oracle: Unicode Dash_Punctuation (\p{Pd}), hyphen bullet (\u2043), minus sign (\u2212),
  // ideographic full stop (\u3002), and halfwidth ideographic full stop (\uff61)
  // collapse to ASCII '-' identically to '-', so pool exclusion cannot be bypassed raw or percent-encoded.
  const storage = catalogDb();
  t.after(() => storage.close());
  const dashes = ["\u2010", "\u2011", "\u2012", "\u2013", "\u2014", "\u2015", "\u2043", "\u2212", "\ufe63", "\uff0d", "\u3002", "\uff61"];
  for (const ch of dashes) {
    const raw = `super${ch}backroom${ch}pool`;
    const enc1 = encodeURIComponent(raw);
    const enc2 = encodeURIComponent(enc1);
    for (const variant of [raw, enc1, enc2]) {
      assert.equal(normalizeScopeToken(variant), "super-backroom-pool", `sep U+${ch.codePointAt(0).toString(16)}`);
      assert.equal(isPoolExcluded(variant), true, `excluded U+${ch.codePointAt(0).toString(16)}`);
    }
    const expectedDisabled = {
      format: "id.leaderboard/v1",
      scope: "super-backroom-pool",
      disabled: true,
      reason: "pool_has_no_score",
      defaultIncludeSelfReported: false,
      rows: [],
      selfReportedRows: [],
      stepAssistedRows: [],
      offlineRows: [],
    };
    // GET returns 200 disabled with empty rows.
    const getRes = await read(
      leagueResponse(new Request(endpoint + "scope=" + enc1), storage, null, () => true, null),
      200,
    );
    assert.deepEqual(getRes, expectedDisabled);
    // Double-encoded GET also returns 200 disabled.
    const getRes2 = await read(
      leagueResponse(new Request(endpoint + "scope=" + enc2), storage, null, () => true, null),
      200,
    );
    assert.deepEqual(getRes2, expectedDisabled);
    // POST returns 403 disabled.
    const postRes = await read(
      leagueResponse(new Request(endpoint + "scope=" + enc1, send({ action: "score", score: 42 })), storage, actor(7), () => true, null),
      403,
    );
    assert.equal(postRes.disabled, true);
    assert.equal(postRes.reason, "pool_has_no_score");
  }
  // Normal scope tokens remain completely unaffected.
  assert.equal(normalizeScopeToken("midway"), "midway");
  assert.equal(normalizeScopeToken("asteroids-web"), "asteroids-web");
  assert.equal(normalizeScopeToken("super-backroom-pool"), "super-backroom-pool");
  assert.equal(isPoolExcluded("midway"), false);
  assert.equal(isPoolExcluded("asteroids-web"), false);
});

test("officialProof & d1TableExists cache isolation (#27962 item 5 / #28328): hits valid entries, misses every tampered key/issuer/validator field, never caches failures or missing tables", async t => {
  const storage = catalogDb();
  const db = new DatabaseSync(":memory:");
  t.after(() => {
    storage.close();
    db.close();
  });

  let verifyCalls = 0;
  let verifyAllow = true;
  let tableCheckCalls = 0;
  const currentRelease = { buildSha256: "a".repeat(64), validatorSha256: "a".repeat(64) };
  const env = {
    RUN_ISSUER: "https://id.test",
    RUN_VALIDATORS: { bricks: currentRelease },
    verifyRunReceipt: async (_msg, signature) => {
      verifyCalls++;
      return verifyAllow && signature === "fixture";
    },
    GRAPH: {
      prepare(sql) {
        if (/sqlite_master/i.test(sql)) tableCheckCalls++;
        const make = args => ({
          async all() {
            return { results: db.prepare(sql).all(...args) };
          },
        });
        return {
          bind: (...args) => make(args),
          all: () => make([]).all(),
        };
      },
    },
  };

  const getBoard = (scope = "bricks", query = "") =>
    read(leagueResponse(new Request(`${endpoint}scope=${scope}${query}`), storage, null, () => true, env), 200);

  // 1. d1TableExists must NOT cache false: missing table is re-checked and picked up as soon as created.
  const beforeTable = await getBoard();
  assert.equal(beforeTable.sources.runsPublic, false);
  assert.equal(tableCheckCalls, 1);
  const beforeTable2 = await getBoard();
  assert.equal(beforeTable2.sources.runsPublic, false);
  assert.equal(tableCheckCalls, 2, "false d1TableExists must never be cached");

  for (const stmt of runsPublicSchemaSql) db.exec(stmt);
  const baseRow = {
    run_id: "run_cache_001",
    owner: actor(1).id,
    app_id: "bricks",
    app_version: "1.0.0",
    build_sha256: "a".repeat(64),
    mode_root: "standard",
    world_id: null,
    cabinet_id: null,
    instance_id: null,
    seed: "1",
    settings_hash: "default",
    started_at: 1000,
    ended_at: 2000,
    status: "ended",
    frame_count: 10,
    total_bytes: 512,
    ticks: 10,
    rounds: 1,
    offline: 0,
    next_tick_assisted: 0,
    settings_changed: 0,
    restarted: 0,
    trust: "verified",
    replayed: 1,
    score: 500,
    metric: "points",
    final_state_hash: "c".repeat(64),
    graph_action_id: null,
    header_json: "{}",
    updated_at: 2000,
  };
  baseRow.header_json = JSON.stringify({ scoreProof: receiptFor(baseRow) });

  const putRow = r => {
    invalidateLeagueCache(storage);
    db.exec("DELETE FROM runs_public");
    db.prepare(`INSERT INTO runs_public(
      run_id, owner, app_id, app_version, build_sha256, mode_root, world_id, cabinet_id, instance_id,
      seed, settings_hash, started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
      offline, next_tick_assisted, settings_changed, restarted, trust, replayed, score, metric,
      final_state_hash, graph_action_id, header_json, updated_at
    ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)`).run(
      r.run_id, r.owner, r.app_id, r.app_version, r.build_sha256, r.mode_root, r.world_id, r.cabinet_id, r.instance_id,
      r.seed, r.settings_hash, r.started_at, r.ended_at, r.status, r.frame_count, r.total_bytes, r.ticks, r.rounds,
      r.offline, r.next_tick_assisted, r.settings_changed, r.restarted, r.trust, r.replayed, r.score, r.metric,
      r.final_state_hash, r.graph_action_id, r.header_json, r.updated_at,
    );
  };
  putRow(baseRow);

  // 2. Negative receipt verification is never cached.
  verifyAllow = false;
  const failFirst = await getBoard();
  assert.equal(failFirst.sources.runsPublic, true);
  assert.equal(tableCheckCalls, 3, "table creation noticed immediately");
  assert.equal(failFirst.rows.length, 0, "failed verification must fail closed");
  assert.equal(verifyCalls, 1);

  verifyAllow = true;
  invalidateLeagueCache(storage);
  const passSecond = await getBoard();
  assert.equal(tableCheckCalls, 3, "true d1TableExists must be cached per db");
  assert.equal(passSecond.rows.length, 1, "negative verification must not be cached");
  assert.equal(verifyCalls, 2);

  // 3. Repeated identical verified row hits officialProof cache (no repeat verifyRunReceipt call).
  const passThird = await getBoard();
  assert.equal(tableCheckCalls, 3);
  assert.equal(passThird.rows.length, 1);
  assert.equal(verifyCalls, 2, "valid receipt should hit officialProof cache");

  // 4. Tampering ANY signed field misses cache and fails closed.
  const tamperedProof = JSON.parse(baseRow.header_json);
  tamperedProof.scoreProof.receipt.signature = "tampered";
  const tampers = [
    ["run_id", { run_id: "run_cache_999" }],
    ["owner", { owner: actor(2).id }],
    ["app_id", { app_id: "shogi" }, "shogi"],
    ["trust", { trust: "audited" }],
    ["score", { score: 999 }],
    ["settings_hash", { settings_hash: "d".repeat(64) }, "bricks", "&cohort=" + "d".repeat(64)],
    ["build_sha256", { build_sha256: "e".repeat(64) }],
    ["final_state_hash", { final_state_hash: "f".repeat(64) }],
    ["proof_json", { header_json: JSON.stringify(tamperedProof) }],
  ];
  for (const [field, patch, scope = "bricks", query = ""] of tampers) {
    putRow({ ...baseRow, ...patch });
    const res = await getBoard(scope, query);
    assert.equal(res.rows.length, 0, `tampering ${field} must miss cache and fail closed`);
  }

  // 5. Changing env.RUN_ISSUER misses cache and fails closed.
  putRow(baseRow);
  env.RUN_ISSUER = "https://other.test";
  assert.equal((await getBoard()).rows.length, 0, "issuer change must miss cache and fail closed");
  env.RUN_ISSUER = "https://id.test";
  assert.equal((await getBoard()).rows.length, 1);
  assert.equal(verifyCalls, 3, "tampered proof_json caused 1 extra signature check; issuer miss failed claim check first");

  // 6. Changing installed validatorSha256 or buildSha256 misses cache and fails closed.
  env.RUN_VALIDATORS = { bricks: { buildSha256: "a".repeat(64), validatorSha256: "9".repeat(64) } };
  assert.equal((await getBoard()).rows.length, 0, "validatorSha256 change must miss cache and fail closed");
  assert.equal(verifyCalls, 4, "validatorSha256 miss re-ran verification before rejecting");

  env.RUN_VALIDATORS = { bricks: { buildSha256: "8".repeat(64), validatorSha256: "a".repeat(64) } };
  assert.equal((await getBoard()).rows.length, 0, "buildSha256 change must miss cache and fail closed");
  assert.equal(verifyCalls, 5, "buildSha256 miss re-ran verification before rejecting");

  // Restoring original installed release serves cached valid entry cleanly.
  env.RUN_VALIDATORS = { bricks: currentRelease };
  assert.equal((await getBoard()).rows.length, 1);
  assert.equal(verifyCalls, 5, "original key remains cached without redundant verification");
});


test("shard oracle: keep each build, mode and cohort's high score with its original receipt", () => {
  const make = (runId, score, trust, build, gameMode, cohort = "standard") => ({
    playerId: actor(1).id, scope: "bricks", cohort, score, trust, runId, updatedAt: 10,
    receipt: { runId, score, buildSha256: build.repeat(64), gameMode, mode: trust === "audited" ? "live" : "replay" },
  });
  const best = make("best", 90, "verified", "a", "solo");
  const live = make("live", 80, "audited", "a", "solo");
  const older = make("older", 70, "verified", "b", "solo");
  const duo = make("duo", 60, "verified", "a", "duo");
  const fast = make("fast", 50, "verified", "a", "solo", "fast");
  const shards = [[best, older], [live, duo], [fast, best]];
  const expected = [best, older, duo, fast].map((row, i) => ({
    ...row, rank: i + 1, adjusted: false, nextTickAssisted: false, offline: false,
  }));
  for (const order of [shards, [...shards].reverse(), [mergeShardStandings(shards.slice(0, 2)), shards[2]]]) {
    assert.deepEqual(mergeShardStandings(order), expected);
  }
  assert.deepEqual(mergeShardStandings(shards, {trust: "audited"}).map(r => r.runId), ["live"]);
  const tied = make("witness", 90, "audited", "a", "solo");
  assert.equal(mergeShardStandings([[best], [tied]])[0].receipt, tied.receipt);
});

test("same executable keeps separate winners across signed competition boundaries", () => {
  const make = (runId, score, patch = {}) => ({
    playerId: actor(1).id, scope: "bricks", cohort: "standard", score, runId, updatedAt: 10,
    trust: patch.mode === "live" ? "audited" : "verified",
    receipt: { runId, score, appId: "bricks", issuer: "https://one.test", mode: "replay", gameMode: "solo",
      buildSha256: "a".repeat(64), validatorSha256: "b".repeat(64), revision: "c".repeat(40),
      abi: "id.roc-web-wasm/v1", settingsHash: "d".repeat(64), ...patch },
  });
  const rows = [
    make("best", 90), make("validator", 80, { validatorSha256: "e".repeat(64) }),
    make("source", 70, { revision: "f".repeat(40) }), make("abi", 60, { abi: "id.roc-web-wasm/v2" }),
    make("rules", 50, { settingsHash: "1".repeat(64) }), make("server", 40, { issuer: "https://two.test" }),
    make("old", 30, { settingsHash: undefined, settings: { speed: 1 } }),
    make("fast", 20, { settingsHash: undefined, settings: { speed: 2 } }),
  ];
  const shards = [rows.slice(1, 4), [make("lower", 45, { mode: "live" }), ...rows.slice(4)], [rows[0]]];
  for (const order of [shards, [...shards].reverse(), [mergeShardStandings(shards.slice(0, 2)), shards[2]]]) {
    assert.deepEqual(mergeShardStandings(order).map(r => r.receipt), rows.map(r => r.receipt));
  }
});

test("materialized top-100 board cache (#27962 item 5 / #28328 item 3): hits anonymous global reads (<5ms p50, 0 redundant D1 queries), invalidates on every write/withdraw/profile/moderation, bypasses personalized & Pool scopes", async t => {
  const storage = catalogDb();
  const d1 = d1Shim();
  t.after(() => {
    storage.close();
    d1.close();
  });

  let d1QueryCount = 0;
  const origPrepare = d1.env.GRAPH.prepare.bind(d1.env.GRAPH);
  const env = {
    ...d1.env,
    GRAPH: {
      prepare(sql) {
        d1QueryCount++;
        return origPrepare(sql);
      },
    },
  };

  const ask = (viewer, data, params, status = 200) => {
    const req = new Request(endpoint + params, data === undefined ? undefined : send(data));
    return read(leagueResponse(req, storage, viewer, () => true, env), status);
  };

  // Seed runs_public with 120 verified rows so board returns top-100 and uses runs_public_board_rank.
  const idx = d1.db.prepare("SELECT sql FROM sqlite_master WHERE type='index' AND name='runs_public_board_rank'").get();
  assert.ok(idx, "runs_public_board_rank index must exist");
  for (let i = 1; i <= 120; i++) {
    d1.insertRun({
      run_id: `run_mat_${i.toString().padStart(3, "0")}`,
      owner: actor(i).id,
      app_id: "bricks",
      settings_hash: "default",
      score: 1000 + i,
      updated_at: 2000 + i,
    });
  }

  // 1. Cold anonymous global read hits D1 and populates the cache.
  const cold = await ask(null, undefined, "scope=bricks");
  assert.equal(cold.rows.length, 100);
  assert.equal(cold.sources.runsPublic, true);
  assert.ok(d1QueryCount >= 2, `expected D1 table check + board read, got ${d1QueryCount}`);
  const afterCold = d1QueryCount;

  // 2. Warm anonymous global reads hit materialized cache: zero redundant D1 queries & <5ms p50.
  const warmSamples = [];
  for (let k = 0; k < 25; k++) {
    const start = performance.now();
    const res = await ask(null, undefined, "scope=bricks");
    warmSamples.push(performance.now() - start);
    assert.equal(res.rows.length, 100);
    assert.equal(res.rows[0].score, 1120);
  }
  assert.equal(d1QueryCount, afterCold, "warm anonymous global GET must issue zero redundant D1 queries");
  warmSamples.sort((a, b) => a - b);
  const warmP50 = warmSamples[Math.ceil(0.5 * warmSamples.length) - 1];
  assert.ok(warmP50 < 5, `expected warm p50 < 5ms, got ${warmP50.toFixed(2)}ms`);

  // 3. Different cache-key parameters miss cleanly and keep separate entries.
  const allTrust = await ask(null, undefined, "scope=bricks&trust=all");
  assert.equal(allTrust.trustFilter, "all");
  assert.equal(d1QueryCount, afterCold + 1, "trust=all must miss verified_tier cache entry");

  // 4. Bypass rules: authenticated global, filter=mine, filter=friends, Pool-excluded scopes never hit cache.
  const p1 = actor(120);
  const beforeBypass = d1QueryCount;
  const authGlobal = await ask(p1, undefined, "scope=bricks");
  assert.equal(authGlobal.viewer, p1.id);
  assert.equal(d1QueryCount, beforeBypass + 1, "authenticated global view must bypass cache");

  const mine = await ask(p1, undefined, "scope=bricks&filter=mine");
  assert.equal(mine.viewer, p1.id);
  assert.equal(d1QueryCount, beforeBypass + 2, "filter=mine must bypass cache");

  const friends = await ask(p1, undefined, "scope=bricks&filter=friends");
  assert.equal(friends.viewer, p1.id);
  assert.equal(d1QueryCount, beforeBypass + 3, "filter=friends must bypass cache");

  const poolRes = await ask(null, undefined, "scope=super-backroom-pool");
  assert.equal(poolRes.disabled, true);
  assert.equal(poolRes.reason, "pool_has_no_score");
  assert.equal(d1QueryCount, beforeBypass + 3, "Pool-excluded scope must veto before D1/cache");

  // 5. Mutations immediately invalidate cached standings (zero stale reads).
  // 5a. Profile write invalidates cache immediately and new displayName appears.
  const beforeProfile = d1QueryCount;
  await ask(p1, profile("ChampUpdated"), "scope=bricks");
  assert.ok(d1QueryCount > beforeProfile);
  const afterProfileQueries = d1QueryCount;
  const afterProfileGet = await ask(null, undefined, "scope=bricks");
  assert.equal(afterProfileGet.rows[0].displayName, "ChampUpdated");
  assert.equal(d1QueryCount, afterProfileQueries + 1, "profile write must invalidate cached board");

  // 5b. Score write invalidates cache immediately.
  const afterScoreWarm = d1QueryCount;
  await ask(p1, { action: "score", score: 5000 }, "scope=bricks&trust=self_reported");
  const afterScorePost = d1QueryCount;
  const selfBoard = await ask(null, undefined, "scope=bricks&trust=self_reported");
  assert.equal(selfBoard.rows[0].score, 5000);
  assert.equal(d1QueryCount, afterScorePost + 1, "score write must invalidate cached board");
  assert.ok(afterScorePost > afterScoreWarm);

  // 5c. Withdraw immediately invalidates cache (top row disappears).
  await ask(p1, { action: "withdraw" }, "scope=bricks");
  const afterWithdraw = d1QueryCount;
  const afterWithdrawGet = await ask(null, undefined, "scope=bricks");
  assert.equal(afterWithdrawGet.rows[0].score, 1119, "withdraw must immediately drop player from cached board");
  assert.equal(d1QueryCount, afterWithdraw + 1, "withdraw must invalidate cached board");

  // 5d. External moderation write + invalidateLeagueCache(storage) immediately hides player.
  storage.sql.exec("INSERT INTO league_moderation VALUES(?,?,?,?,?)", actor(119).id, "player", "bricks", "test", Date.now());
  invalidateLeagueCache(storage);
  const afterMod = d1QueryCount;
  const afterModGet = await ask(null, undefined, "scope=bricks");
  assert.equal(afterModGet.rows[0].score, 1118, "moderation + invalidateLeagueCache must immediately hide player");
  assert.equal(d1QueryCount, afterMod + 1);

  // 5e. TTL expiry (5s) forces a fresh read automatically without explicit invalidation.
  const realNow = Date.now;
  const baseNow = realNow();
  try {
    Date.now = () => baseNow + 6000;
    const afterTtlGet = await ask(null, undefined, "scope=bricks");
    assert.equal(afterTtlGet.rows[0].score, 1118);
    assert.equal(d1QueryCount, afterMod + 2, "expired 5s TTL must re-query D1");
  } finally {
    Date.now = realNow;
  }

  // 6. Legacy POST also invalidates generalized cached board (e.g., player profile update on ?game=).
  const beforeLegacy = d1QueryCount;
  await ask(actor(118), profile("LegacyAlias"), "game=pacifism&difficulty=21");
  const afterLegacyGet = await ask(null, undefined, "scope=bricks");
  assert.equal(afterLegacyGet.rows[0].displayName, "LegacyAlias");
  assert.equal(d1QueryCount, beforeLegacy + 1, "legacy POST must invalidate generalized board cache");
});

test("R5-M1 oracle: 9,420-row full ranking, viewerRank #9,420, pagination, aroundViewer, trust=all, validation, cache separation, and Pool veto", async (t) => {
  const storage = catalogDb();
  const d1 = d1Shim();
  t.after(() => {
    storage.close();
    d1.close();
  });

  // Track D1 queries to verify pagination/limit cache separation and zero extra queries.
  let d1QueryCount = 0;
  const origPrepare = d1.env.GRAPH.prepare.bind(d1.env.GRAPH);
  const env = {
    ...d1.env,
    GRAPH: {
      prepare(sql) {
        d1QueryCount++;
        return origPrepare(sql);
      },
    },
  };
  const ask = (viewer, data, params, status = 200) => {
    const req = new Request(endpoint + params, data === undefined ? undefined : send(data));
    return read(leagueResponse(req, storage, viewer, () => true, env), status);
  };

  // Seed display_profiles & player profile via leagueResponse so tables exist first.
  const viewerBottom = actor(9420);
  const viewerPortrait = encodePortrait(portraitFor(viewerBottom.id));
  await ask(viewerBottom, profile("BottomRunner", viewerPortrait), "scope=bricks");
  storage.sql.exec("CREATE TABLE IF NOT EXISTS display_profiles(id TEXT PRIMARY KEY, alias TEXT NOT NULL, hue INTEGER)");

  // Bulk insert 9,419 runs_public rows (1..9419) in a single transaction, plus:
  // - viewer #9420 via league_entries (proves mixed runs_public + entries ranking)
  // - a deliberate tie at rank #9418/#9419 (both score 2)
  // - top rows include verified (Ed25519 receipt), step-assisted, and self-reported rows
  const insert = d1.db.prepare(`
    INSERT INTO runs_public(
      run_id, owner, app_id, app_version, build_sha256, mode_root, world_id, cabinet_id, instance_id,
      seed, settings_hash, started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
      offline, next_tick_assisted, settings_changed, restarted, trust, replayed, score, metric,
      final_state_hash, graph_action_id, header_json, updated_at
    ) VALUES(?,?,?,?,?,?,NULL,NULL,NULL,'1','default',1000,2000,'ended',10,100,10,1,0,?,0,0,?,?,?,'points',?,NULL,?,?)
  `);
  d1.db.exec("BEGIN");
  for (let i = 1; i <= 9418; i++) {
    const score = i === 9418 ? 2 : i === 9417 ? 2 : 10000 - i;
    insert.run(
      `r9420_${String(i).padStart(5, "0")}`,
      actor(i).id,
      "bricks",
      "1.0.0",
      "a".repeat(64),
      "standard",
      0,
      "self_reported",
      0,
      score,
      "c".repeat(64),
      "{}",
      2000 + i,
    );
  }
  d1.db.exec("COMMIT");

  // Add one real Ed25519-signed verified row (highest score -> #1 under trust=all)
  d1.insertRun({
    run_id: "r9420_verified_01",
    owner: actor(99999).id,
    app_id: "bricks",
    settings_hash: "default",
    score: 12000,
    updated_at: 1500,
  });
  // Total distinct players across runs_public (9418 + 1 = 9419) + viewer #9420 in league_entries = 9,420!
  storage.sql.exec(
    "INSERT INTO league_entries(id, scope, cohort, score, metric, trust, next_tick_assisted, adjusted, offline, run_id, updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)",
    viewerBottom.id,
    "bricks",
    "default",
    1,
    "points",
    "self_reported",
    0,
    0,
    0,
    null,
    99999,
  );
  // Step-assisted run on a separate check (so main board count stays exact 9,420 with viewer at #9,420)
  d1.insertRun({
    run_id: "r9420_step_01",
    owner: actor(50).id,
    app_id: "bricks-step",
    settings_hash: "default",
    trust: "self_reported",
    replayed: 0,
    next_tick_assisted: 1,
    score: 500,
    header_json: "{}",
    updated_at: 5000,
  });
  const stepBoard = await ask(null, undefined, "scope=bricks-step&trust=all");
  assert.equal(stepBoard.rows.length, 1);
  assert.equal(stepBoard.rows[0].nextTickAssisted, true);
  assert.equal(stepBoard.rows[0].badge, "step-assisted");

  // 1. Default page with trust=all for viewer at exact bottom rank #9,420
  const page1 = await ask(viewerBottom, undefined, "scope=bricks&trust=all");
  assert.equal(page1.rows.length, 100);
  assert.equal(page1.totalPlayers, 9420);
  assert.equal(page1.offset, 0);
  assert.equal(page1.hasMore, true);
  assert.equal(page1.nextCursor, "100");
  assert.equal(page1.rows[0].trust, "verified");
  assert.equal(page1.rows[0].rank, 1);
  assert.equal(page1.rows[0].score, 12000);
  assert.equal(page1.rows[1].trust, "self_reported");
  assert.equal(page1.rows[1].badge, "self-reported");
  assert.equal(page1.rows[1].rank, 2);
  assert.ok(page1.viewerRank, "viewerRank must be present for ranked viewer at #9,420");
  assert.equal(page1.viewerRank.rank, 9420);
  assert.equal(page1.viewerRank.totalPlayers, 9420);
  assert.equal(page1.viewerRank.score, 1);
  assert.equal(page1.viewerRank.trust, "self_reported");
  assert.equal(page1.viewerRank.row.playerId, viewerBottom.id);
  assert.equal(page1.viewerRank.row.displayName, "BottomRunner");
  assert.equal(validPortrait(page1.viewerRank.row.avatarP2), true);
  assert.equal(page1.viewerRank.row.rank, 9420);
  assert.equal(page1.viewerWindow, undefined, "viewerWindow omitted when aroundViewer is not set");

  // 2. Deep offset page at bottom: offset=9400&limit=50 -> ranks ending at 9420, hasMore=false, nextCursor=null
  const tail = await ask(viewerBottom, undefined, "scope=bricks&trust=all&offset=9400&limit=50");
  assert.equal(tail.offset, 9400);
  assert.equal(tail.totalPlayers, 9420);
  assert.equal(tail.rows.length, 20);
  assert.equal(tail.hasMore, false);
  assert.equal(tail.nextCursor, null);
  assert.equal(tail.rows.at(-1).playerId, viewerBottom.id);
  assert.equal(tail.rows.at(-1).rank, 9420);
  assert.equal(tail.rows.at(-1).displayName, "BottomRunner");
  // Tied rows right above #9,420 share the exact same competition rank (9418)
  assert.equal(tail.rows.at(-2).score, 2);
  assert.equal(tail.rows.at(-3).score, 2);
  assert.equal(tail.rows.at(-2).rank, 9418);
  assert.equal(tail.rows.at(-3).rank, 9418);

  // 3. Cursor pagination: cursor=100&limit=25 -> exact rows 101..125, offset=100, nextCursor="125"
  const cur = await ask(null, undefined, "scope=bricks&trust=all&cursor=100&limit=25");
  assert.equal(cur.offset, 100);
  assert.equal(cur.rows.length, 25);
  assert.equal(cur.hasMore, true);
  assert.equal(cur.nextCursor, "125");
  assert.equal(cur.totalPlayers, 9420);
  assert.equal(cur.rows[0].rank, 101, "page 2 must preserve true global rank, never reset to 1");
  assert.equal(cur.viewerRank, null, "guest viewer must have viewerRank === null");

  // 4. Unranked signed-in viewer -> viewerRank === null
  const unranked = actor(888888);
  const unrankedRes = await ask(unranked, undefined, "scope=bricks&trust=all&aroundViewer=1");
  assert.equal(unrankedRes.viewerRank, null);
  assert.deepEqual(unrankedRes.viewerWindow, []);

  // 5. aroundViewer=1 returns surrounding window ending at #9,420 with enriched identities
  const around = await ask(viewerBottom, undefined, "scope=bricks&trust=all&aroundViewer=1");
  assert.ok(Array.isArray(around.viewerWindow));
  assert.equal(around.viewerWindow.length, 6); // 5 above + viewer at bottom
  assert.equal(around.viewerWindow.at(-1).playerId, viewerBottom.id);
  assert.equal(around.viewerWindow.at(-1).rank, 9420);
  assert.equal(around.viewerWindow.at(-1).displayName, "BottomRunner");
  assert.equal(validPortrait(around.viewerWindow.at(-1).avatarP2), true);
  assert.ok(around.viewerWindow.every((r) => r.displayName && validPortrait(r.avatarP2)));

  // 6. limit=500 safely caps to MAX_PAGE_LIMIT (250)
  const capped = await ask(null, undefined, "scope=bricks&trust=all&limit=500");
  assert.equal(capped.rows.length, 250);
  assert.equal(capped.hasMore, true);
  assert.equal(capped.nextCursor, "250");

  // 7. Pagination & aroundViewer parameter validation -> 400
  for (const badQuery of [
    "scope=bricks&limit=0",
    "scope=bricks&limit=-5",
    "scope=bricks&limit=abc",
    "scope=bricks&offset=-1",
    "scope=bricks&offset=1.5",
    "scope=bricks&cursor=abc",
    "scope=bricks&offset=0&cursor=10",
    "scope=bricks&aroundViewer=yes",
  ]) {
    await ask(null, undefined, badQuery, 400);
  }

  // 8. Cache key separation (offset=0 vs offset=100, limit=10 vs limit=100) and aroundViewer=1 bypasses cache
  invalidateLeagueCache(storage);
  const c0 = d1QueryCount;
  await ask(null, undefined, "scope=bricks&trust=all&offset=0&limit=10");
  assert.equal(d1QueryCount, c0 + 1);
  // Warm hit on identical params -> 0 extra D1 queries
  await ask(null, undefined, "scope=bricks&trust=all&offset=0&limit=10");
  assert.equal(d1QueryCount, c0 + 1);
  // Different offset -> cache miss (+1)
  await ask(null, undefined, "scope=bricks&trust=all&offset=100&limit=10");
  assert.equal(d1QueryCount, c0 + 2);
  // Different limit -> cache miss (+1)
  await ask(null, undefined, "scope=bricks&trust=all&offset=0&limit=100");
  assert.equal(d1QueryCount, c0 + 3);
  // aroundViewer=1 -> bypasses anonymous cache (+1 every call)
  await ask(null, undefined, "scope=bricks&trust=all&offset=0&limit=10&aroundViewer=1");
  assert.equal(d1QueryCount, c0 + 4);
  await ask(null, undefined, "scope=bricks&trust=all&offset=0&limit=10&aroundViewer=1");
  assert.equal(d1QueryCount, c0 + 5);

  // 9. Pool-excluded scope with offset/limit/aroundViewer still vetoes immediately with zero D1 queries
  const beforePool = d1QueryCount;
  const poolRes = await ask(viewerBottom, undefined, "scope=super-backroom-pool&offset=0&limit=50&aroundViewer=1");
  assert.deepEqual(poolRes, {
    format: "id.leaderboard/v1",
    scope: "super-backroom-pool",
    disabled: true,
    reason: "pool_has_no_score",
    defaultIncludeSelfReported: false,
    rows: [],
    selfReportedRows: [],
    stepAssistedRows: [],
    offlineRows: [],
  });
  assert.equal(d1QueryCount, beforePool);
});

test("R5-M7 oracle: wake_verified is indexed in generalizedStandings for wake-rush with fail-closed proofs, cohort filtering, optoutWatermarks, and trust-first dedupe", async (t) => {
  const { ask, storage } = harness(t);
  const onlyVerified = actor(1);
  const arcadeVerified = actor(2);
  const bothTied = actor(3);
  const bothSelfHigher = actor(4);
  const onlySelfStorm = actor(5);
  const lowVerified = actor(6);
  const orphanPlayer = actor(7);
  const badIssuerPlayer = actor(8);
  const emptyIssuerPlayer = actor(9);
  const corruptReceiptPlayer = actor(10);
  const optoutPlayer = actor(11);
  const rules = "wake-rush/60hz-wr1/v1";
  const buildSha = "b".repeat(64);
  const rev = "1".repeat(40);
  const makeReceipt = (player, artifact, diff, stage, lap, score, frames, posted) => JSON.stringify({
    format: "id.run.receipt/v1",
    appId: "wake-rush",
    mode: "replay",
    issuer: origin,
    playerId: player.id,
    runId: artifact,
    receivedAt: posted,
    revision: rev,
    abi: rules,
    buildSha256: buildSha,
    validatorSha256: buildSha,
    seed: 0,
    settings: { difficulty: diff, stage, lap, control: "touch" },
    settingsHash: "c".repeat(64),
    metric: "points",
    score,
    frames,
    elapsedMs: Math.round(frames * 1000 / 60),
    evidenceSha256: artifact,
    finalStateHash: "d".repeat(64),
    resultId: artifact,
  });
  const seedVerified = (player, diff, stage, lap, score, frames, posted, tag, opts = {}) => {
    const artifact = tag.repeat(64);
    const receipt = opts.receipt ?? makeReceipt(player, artifact, diff, stage, lap, score, frames, posted);
    if (!opts.orphan) {
      storage.sql.exec(
        "INSERT INTO wake_proofs VALUES(?,?,?,?,?,?,?)",
        artifact, player.id, artifact, opts.issuer ?? origin, receipt, "{}", 2,
      );
    }
    storage.sql.exec(
      "INSERT INTO wake_verified VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
      player.id, rules, buildSha, diff, stage, lap, "best", "all", "touch", score, frames, posted, artifact,
    );
    return artifact;
  };

  for (const [p, name] of [
    [onlyVerified, "VerifiedOnly"],
    [arcadeVerified, "ArcadePilot"],
    [bothTied, "TiedPilot"],
    [bothSelfHigher, "SelfHigherPilot"],
    [onlySelfStorm, "StormRunner"],
    [lowVerified, "LowVerified"],
    [orphanPlayer, "OrphanPilot"],
    [badIssuerPlayer, "BadIssuerPilot"],
    [emptyIssuerPlayer, "EmptyIssuerPilot"],
    [corruptReceiptPlayer, "CorruptReceiptPilot"],
    [optoutPlayer, "OptoutPilot"],
  ]) {
    await ask(p, { action: "profile", name }, "game=wake-rush&difficulty=0&stage=0&lap=0&control=all&sort=best");
  }

  // 1. Player with ONLY a wake_verified Calm full-run row (0:0:0).
  seedVerified(onlyVerified, 0, 0, 0, 500, 1200, 1000, "1");
  // 2. Player with wake_verified Arcade full-run row (1:0:0) — excluded on cohort=default, included on cohort=all.
  seedVerified(arcadeVerified, 1, 0, 0, 900, 1100, 2000, "2");
  // 3. Player with BOTH wake_verified and wake_rankings tied at 600 (0:0:0) -> deduped once, verified wins tie.
  seedVerified(bothTied, 0, 0, 0, 600, 1000, 3000, "3");
  await ask(bothTied, { action: "result", score: 600, frames: 900, control: "touch" }, "game=wake-rush&difficulty=0&stage=0&lap=0&control=all&sort=best");
  // 4. Player with wake_verified (400 on 0:0:0) AND higher wake_rankings (850 on 0:1:1) -> keeps verified 400 (never demoted behind V100!).
  seedVerified(bothSelfHigher, 0, 0, 0, 400, 1300, 4000, "4");
  await ask(bothSelfHigher, { action: "result", score: 850, frames: 800, control: "touch" }, "game=wake-rush&difficulty=0&stage=1&lap=1&control=all&sort=best");
  // 5. Player with only wake_rankings Storm row (2:0:0) -> excluded on cohort=default, included on cohort=all.
  await ask(onlySelfStorm, { action: "result", score: 777, frames: 1500, control: "touch" }, "game=wake-rush&difficulty=2&stage=0&lap=0&control=all&sort=best");
  // 6. Low-scoring verified player (100 on 0:0:0) to prove bothSelfHigher (verified 400 + self 850) stays ABOVE lowVerified (verified 100).
  seedVerified(lowVerified, 0, 0, 0, 100, 1600, 5000, "5");
  // 7. Second verified cohort for ArcadePilot (0:0:0 with lower score 300) to prove trust=verified&cohort=all deduplicates per player keeping 900.
  seedVerified(arcadeVerified, 0, 0, 0, 300, 1400, 5500, "6");

  // Fail-closed rows that MUST NEVER be emitted as verified:
  seedVerified(orphanPlayer, 0, 0, 0, 9999, 100, 6000, "7", { orphan: true });
  seedVerified(badIssuerPlayer, 0, 0, 0, 9998, 100, 6100, "8", { issuer: "https://evil.example" });
  seedVerified(emptyIssuerPlayer, 0, 0, 0, 9997, 100, 6200, "9", { issuer: "" });
  seedVerified(corruptReceiptPlayer, 0, 0, 0, 9996, 100, 6300, "a", { receipt: "{not-json" });
  // Pre-optout wake_verified row must be excluded by league_optout_watermarks.
  seedVerified(optoutPlayer, 0, 0, 0, 9995, 100, 5000, "b");
  storage.sql.exec("INSERT INTO league_optout_watermarks VALUES(?, ?)", optoutPlayer.id, 6000);

  // cohort=all & trust=all: only the 6 valid players counted ONCE each!
  const allTrust = await ask(onlyVerified, undefined, "scope=wake-rush&trust=all&cohort=all&aroundViewer=1");
  assert.equal(allTrust.totalPlayers, 6);
  assert.ok(allTrust.viewerRank, "verified-only player must have real viewerRank");
  assert.equal(allTrust.viewerRank.totalPlayers, 6);
  assert.equal(allTrust.viewerRank.trust, "verified");
  assert.equal(allTrust.viewerRank.score, 500);
  assert.equal(allTrust.viewerRank.row.displayName, "VerifiedOnly");
  assert.equal(validPortrait(allTrust.viewerRank.row.avatarP2), true);
  assert.equal(new Set(allTrust.rows.map(r => r.playerId)).size, 6);

  // Exact trust-first order: ArcadePilot (v:900), TiedPilot (v:600), VerifiedOnly (v:500),
  // SelfHigherPilot (v:400, NOT demoted to sr:850!), LowVerified (v:100), StormRunner (sr:777).
  assert.deepEqual(
    allTrust.rows.map(r => [r.playerId, r.trust, r.score]),
    [
      [arcadeVerified.id, "verified", 900],
      [bothTied.id, "verified", 600],
      [onlyVerified.id, "verified", 500],
      [bothSelfHigher.id, "verified", 400],
      [lowVerified.id, "verified", 100],
      [onlySelfStorm.id, "self_reported", 777],
    ],
  );

  // trust=verified & cohort=all includes all 5 valid verified players ONCE each (ArcadePilot kept at 900, not duplicated with 300).
  const verAll = await ask(onlyVerified, undefined, "scope=wake-rush&trust=verified&cohort=all&aroundViewer=1");
  assert.equal(verAll.totalPlayers, 5);
  assert.equal(new Set(verAll.rows.map(r => r.playerId)).size, 5);
  assert.ok(verAll.rows.every(r => r.trust === "verified"));
  assert.equal(verAll.rows.find(r => r.playerId === arcadeVerified.id).score, 900);
  assert.ok(verAll.viewerRank);
  assert.equal(verAll.viewerRank.totalPlayers, 5);
  assert.equal(verAll.viewerRank.rank, 3); // 900 (#1), 600 (#2), 500 (#3), 400 (#4), 100 (#5)

  // Missing env.RUN_ISSUER fails closed (no verified rows emitted).
  const noEnvRes = await read(
    leagueResponse(
      new Request(`${endpoint}scope=wake-rush&trust=verified&cohort=all`),
      storage,
      onlyVerified,
      () => true,
      null,
    ),
    200,
  );
  assert.equal(noEnvRes.totalPlayers, 0);

  // trust=self_reported skips wake_verified completely.
  const srOnly = await ask(onlyVerified, undefined, "scope=wake-rush&trust=self_reported&cohort=all");
  assert.ok(srOnly.rows.every(r => r.trust === "self_reported"));
  assert.equal(srOnly.rows.find(r => r.playerId === onlyVerified.id), undefined);

  // cohort=default excludes Arcade (1:0:0), Storm (2:0:0), and split/lap>1 (0:1:1); ArcadePilot's 0:0:0 (300) IS present.
  const defAll = await ask(onlySelfStorm, undefined, "scope=wake-rush&trust=all&cohort=default&aroundViewer=1");
  assert.equal(defAll.totalPlayers, 5);
  assert.equal(defAll.viewerRank, null, "Storm-only player must be excluded on cohort=default");
  assert.deepEqual(
    new Set(defAll.rows.map(r => r.playerId)),
    new Set([onlyVerified.id, bothTied.id, bothSelfHigher.id, lowVerified.id, arcadeVerified.id]),
  );

  // Explicit difficulty cohort=1 includes only ArcadePilot (900).
  const arcadeOnly = await ask(arcadeVerified, undefined, "scope=wake-rush&trust=all&cohort=1&aroundViewer=1");
  assert.equal(arcadeOnly.totalPlayers, 1);
  assert.equal(arcadeOnly.viewerRank.rank, 1);
  assert.equal(arcadeOnly.viewerRank.score, 900);

  // Moderation on wake_verified artifact (2*64) hides ArcadePilot's 1:0:0 row, leaving its 0:0:0 (300) row on cohort=all.
  storage.sql.exec(
    "INSERT INTO league_moderation VALUES(?, 'run', 'wake-rush', 'test', 9999)",
    `wake-rush:${"2".repeat(64)}`,
  );
  const afterMod = await ask(arcadeVerified, undefined, "scope=wake-rush&trust=verified&cohort=all&aroundViewer=1");
  assert.equal(afterMod.totalPlayers, 5);
  assert.equal(afterMod.viewerRank.score, 300);
  // Moderating its remaining artifact hides it completely.
  storage.sql.exec(
    "INSERT INTO league_moderation VALUES(?, 'run', 'wake-rush', 'test', 9999)",
    `wake-rush:${"6".repeat(64)}`,
  );
  const afterModAll = await ask(arcadeVerified, undefined, "scope=wake-rush&trust=verified&cohort=all&aroundViewer=1");
  assert.equal(afterModAll.totalPlayers, 4);
  assert.equal(afterModAll.viewerRank, null);
});

test("Bricks rank oracle: policy and settings separate signed scores before shard ranking", () => {
  const entry = (i,score,scoringPolicy,settingsHash="a".repeat(64)) => ({
    scope:"bricks", playerId:actor(i).id, score, trust:"verified", runId:"bricks-"+i+"-"+score, updatedAt:10,
    receipt:{ appId:"bricks", buildSha256:"b".repeat(64), settingsHash, scoringPolicy },
  });
  const rows=[
    entry(1,80,"bricks-combo-v2"),entry(2,80,"bricks-combo-v2"),entry(3,70,"bricks-classic-v1"),
    entry(1,60,undefined),entry(4,55,"bricks-combo-v2","c".repeat(64)),entry(5,45,"bricks-combo-v2"),
  ];
  for (const shards of [[rows],[rows.slice(3),rows.slice(0,3)]]) {
    const ranked=mergeShardStandings(shards);
    assert.deepEqual(ranked.map(r=>[r.score,r.rank]),[[80,1],[80,1],[70,1],[60,1],[55,1],[45,3]]);
    const live={...entry(6,50,"bricks-combo-v2"),trust:"audited"};
    const byScore=mergeShardStandings([...shards,[live]]).sort((a,b)=>b.score-a.score);
    assert.deepEqual(byScore.map(r=>r.rank),[1,1,1,1,1,3,4]);
  }
});

test("Pacifism ruleset membership is scoped before verified rank, pagination and legacy tiers", async t => {
  const { ask, d1 } = harness(t);
  function finished(n, run_id, score, walls, mode = "pacifism") {
    const row = d1.insertRun({ owner:actor(n).id, run_id, score, app_id:"pacifism",
      settings_hash:(walls === "safe" ? "d" : "b").repeat(64) });
    d1.insertRun({ ...row, header_json:JSON.stringify({ scoreProof:receiptFor(row,{
      gameMode:mode, settings:{ walls, curve:"ramp-v1" },
    }) }) });
  }
  finished(1,"run_pac_classic_1",400,"classic");
  finished(1,"run_pac_safe_1",900,"safe");
  finished(2,"run_pac_classic_2",500,"classic");
  finished(3,"run_pac_safe_3",1000,"safe");
  finished(4,"run_pac_shepard_4",1500,"classic","shepard");
  // An unclassified D1 history row must not be guessed into a ruleset.
  d1.insertRun({ owner:actor(5).id, run_id:"run_pac_missing_5", score:2000, app_id:"pacifism", trust:"self_reported" });
  await ask(actor(6), profile("Mode pilot"), "game=pacifism&difficulty=21");
  await ask(actor(6), {action:"score",score:300}, "game=pacifism&difficulty=21");
  await ask(actor(6), {action:"score",score:850}, "game=pacifism&difficulty=22");
  const strict = mode => "scope=pacifism&trust=verified&aroundViewer=1&ruleset="+mode+"&limit=1";
  const classic = await ask(actor(1), undefined, strict(21));
  assert.equal(classic.ruleset,21);
  assert.equal(classic.totalPlayers,2);
  assert.equal(classic.viewerRank.rank,2);
  assert.deepEqual(classic.rows.map(r=>r.score),[500]);
  assert.deepEqual(classic.viewerWindow.map(r=>r.score),[500,400]);
  assert.deepEqual((await ask(actor(1),undefined,strict(21)+"&offset="+classic.nextCursor)).rows.map(r=>r.score),[400]);
  const safe = await ask(actor(1), undefined, strict(22));
  assert.equal(safe.totalPlayers,2);
  assert.equal(safe.viewerRank.rank,2);
  assert.deepEqual(safe.viewerWindow.map(r=>r.score),[1000,900]);
  assert.deepEqual((await ask(null,undefined,"scope=pacifism&ruleset=21&trust=all")).selfReportedRows.map(r=>r.score),[300]);
  assert.deepEqual((await ask(null,undefined,"scope=pacifism&ruleset=22&trust=all")).selfReportedRows.map(r=>r.score),[850]);
  assert.deepEqual((await ask(null,undefined,"scope=pacifism&ruleset=25&trust=verified")).rows.map(r=>r.score),[1500]);
  const all = await ask(null,undefined,"scope=pacifism&cohort=all&trust=all");
  assert.ok(all.rows.some(r=>r.score===1500));
  assert.ok(all.selfReportedRows.some(r=>r.score===2000));
  await ask(null,undefined,"scope=bricks&ruleset=21",400);
  await ask(null,undefined,"scope=pacifism&ruleset=29",400);
  await ask(null,undefined,"scope=pacifism&cohort=22&ruleset=21",400);
  await ask(actor(1),{action:"score",score:9000},"scope=pacifism&ruleset=21",400);
});
