import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { performance } from "node:perf_hooks";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { build } from "esbuild";
import { catalogDb } from "./catalog-db.mjs";
import {
  POOL_EXCLUDED_IDS,
  compareLeaderboardRows,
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

function d1Shim() {
  const db = new DatabaseSync(":memory:");
  for (const stmt of runsPublicSchemaSql) db.exec(stmt);
  const env = {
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
    for (const row of bucket) {
      assert.ok(validTrust.has(row.trust), `invalid trust ${row.trust}`);
      assert.equal(typeof row.nextTickAssisted, "boolean");
      assert.ok(validPortrait(row.avatarP2), `invalid avatarP2 ${row.avatarP2}`);
      if (!includeOffline) assert.notEqual(row.trust, "offline");
      if (row.offline) assert.match(row.badge, /\*/);
      if (cohort && cohort !== "all" && cohort !== "default") assert.equal(row.cohort, cohort);
      assert.ok(Number.isInteger(row.rank) && row.rank >= 1 && row.rank >= prevRank);
      if (bucket !== body.rows || body.trustFilter !== "all") {
        assert.ok(row.score <= prevScore, `score out of order: ${row.score} > ${prevScore}`);
      }
      prevRank = row.rank;
      prevScore = row.score;
    }
  }
}

test("PBT oracle: pool exclusion blocks >=220 normalized/NFKC/BiDi/encoded variants and matches zero packaged apps", async t => {
  const { ask, storage } = harness(t);
  const next = rngFrom(20261219);
  const invisibles = ["", "\u200b", "\u200c", "\u200d", "\u202e", "\u202c", "\u2060", "\ufeff", "\u00ad"];
  const seps = ["-", "_", " ", "/", " - ", " _ "];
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
  // Zero-width format characters placed between words still cannot bypass exclusion.
  for (const zw of ["pool\u200btable", "super\u200bbackroom\u200bpool", "super\u200cbackroom\u200dpool"]) {
    assert.equal(isPoolExcluded(zw), true, `missed zero-width variant ${JSON.stringify(zw)}`);
    assert.equal((await ask(null, undefined, `scope=${encodeURIComponent(zw)}`, 200)).disabled, true);
  }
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
  // Wildcard cohort cannot be posted to.
  await ask(players[0], { action: "score", score: 10, cohort: "all" }, "scope=bricks", 400);
  // Mismatched query vs body cohort rejected.
  await ask(players[0], { action: "score", score: 10, cohort: hashB }, `scope=bricks&cohort=${hashA}`, 400);
});

test("PBT oracle (S13.11): deterministic tie-break, competition ranks, and topN(merge(perGameShards)) === topN(global)", () => {
  const next = rngFrom(991177);
  const games = ["bricks", "shogi", "rhythm-lanes", "pool-chemistry", "super-backroom-pool"];
  const trusts = ["audited", "verified", "self_reported", "offline"];

  for (let trial = 0; trial < 220; trial++) {
    const all = [];
    const shardCount = 2 + (next() % 4);
    const shards = Array.from({ length: shardCount }, () => []);
    const rowCount = 15 + (next() % 35);
    for (let j = 0; j < rowCount; j++) {
      const scope = games[next() % games.length];
      const trust = trusts[next() % trusts.length];
      const row = {
        playerId: actor(1 + (next() % 10)).id,
        scope,
        cohort: (next() & 1) ? "default" : "s1",
        score: next() % 6, // force heavy ties!
        trust,
        offline: trust === "offline",
        nextTickAssisted: (next() % 5) === 0,
        adjusted: (next() % 7) === 0,
        runId: `run_${trial}_${j}`,
        updatedAt: 1000 + (next() % 5),
      };
      all.push(row);
      shards[next() % shardCount].push(row);
    }
    const trustOpt = [null, "verified_tier", "all", "self_reported"][next() % 4];
    const includeOffline = (next() & 1) === 1;
    const limit = 3 + (next() % 15);
    const global = mergeShardStandings([all], { limit, includeOffline, trust: trustOpt });
    const sharded = mergeShardStandings(shards, { limit, includeOffline, trust: trustOpt });
    assert.deepEqual(sharded, global, `trial ${trial} mismatch`);
    for (const r of sharded) {
      assert.equal(isPoolExcluded(r.scope), false);
      if (!includeOffline) assert.equal(r.offline, false);
    }
    // Verify competition rank invariant 1, 1, 3.
    for (let k = 1; k < sharded.length; k++) {
      assert.ok(compareLeaderboardRows(sharded[k - 1], sharded[k]) <= 0);
      const tied = sharded[k].score === sharded[k - 1].score && sharded[k].trust === sharded[k - 1].trust;
      assert.equal(sharded[k].rank, tied ? sharded[k - 1].rank : k + 1);
    }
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
    const kind = next() % 4;
    if (kind === 0) {
      d1.insertRun({ run_id: `run_ver_${i}`, owner: p.id, app_id: "shogi", score: score % 200, updated_at: 1000 + i });
      if ((score % 200) > maxVerified) maxVerified = score % 200;
    } else if (kind === 1) {
      await ask(p, { action: "score", score }, "scope=shogi");
    } else if (kind === 2) {
      await ask(p, { action: "score", score, nextTickAssisted: true }, "scope=shogi");
    } else {
      await ask(p, { action: "score", score, offline: true }, "scope=shogi");
    }
  }
  const def = await ask(null, undefined, "scope=shogi");
  checkOraRankTrust(def, { includeOffline: false });
  assert.ok(def.rows.every(r => r.trust === "verified" && !r.nextTickAssisted && !r.offline));
  if (maxVerified >= 0) assert.equal(def.rows[0].score, maxVerified);
  assert.equal(def.offlineRows.length, 0);
  assert.ok(def.selfReportedRows.every(r => r.trust === "self_reported" && !r.nextTickAssisted));
  assert.ok(def.stepAssistedRows.every(r => r.nextTickAssisted === true && r.badge === "step-assisted"));

  // trust=all orders verified ahead of huge self-reported claims.
  const all = await ask(null, undefined, "scope=shogi&trust=all&includeOffline=true");
  checkOraRankTrust(all, { includeOffline: true });
  if (def.rows.length > 0 && def.selfReportedRows.length > 0) {
    assert.equal(all.rows[0].trust, "verified");
  }
});

test("MBT oracle: lifecycle state machine (join -> submit -> verify -> next_tick -> offline -> follow/block -> withdraw -> rejoin)", async t => {
  const { ask, storage, d1 } = harness(t);
  const next = rngFrom(880011);
  const players = Array.from({ length: 5 }, (_, i) => actor(i + 1));
  const ref = {
    profiles: new Set(),
    optout: new Set(),
    verified: new Map(), // id -> max score
    self: new Map(),
    step: new Map(),
    offline: new Map(),
    follows: new Map(players.map(p => [p.id, new Set()])),
    blocked: new Map(players.map(p => [p.id, new Set()])),
  };
  let seq = 0;

  for (let step = 0; step < 120; step++) {
    const p = players[next() % players.length];
    const op = next() % 8;
    const score = 1 + (next() % 500);
    if (op === 0) {
      // join / profile (clears optout tombstone)
      const p2 = encodePortrait(portraitFor(p.id, step));
      await ask(p, profile("M" + step, p2), "scope=bricks");
      ref.profiles.add(p.id);
      ref.optout.delete(p.id);
    } else if (op === 1) {
      // self_reported score
      if (ref.profiles.has(p.id)) {
        await ask(p, { action: "score", score }, "scope=bricks");
        ref.self.set(p.id, Math.max(score, ref.self.get(p.id) ?? -1));
      } else {
        await ask(p, { action: "score", score }, "scope=bricks", 409);
      }
    } else if (op === 2) {
      // server verified runs_public row
      d1.insertRun({ run_id: `run_mbt_${++seq}`, owner: p.id, app_id: "bricks", score, updated_at: 1000 + seq });
      ref.verified.set(p.id, Math.max(score, ref.verified.get(p.id) ?? -1));
    } else if (op === 3) {
      // next_tick score
      if (ref.profiles.has(p.id)) {
        await ask(p, { action: "score", score, nextTickAssisted: true }, "scope=bricks");
        ref.step.set(p.id, Math.max(score, ref.step.get(p.id) ?? -1));
      }
    } else if (op === 4) {
      // offline score
      if (ref.profiles.has(p.id)) {
        await ask(p, { action: "score", score, offline: true }, "scope=bricks");
        ref.offline.set(p.id, Math.max(score, ref.offline.get(p.id) ?? -1));
      }
    } else if (op === 5) {
      // follow or block peer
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
      // withdraw (tombstones runs_public + clears DO entries + follows)
      await ask(p, { action: "withdraw" }, "scope=bricks");
      ref.profiles.delete(p.id);
      ref.optout.add(p.id);
      ref.self.delete(p.id);
      ref.step.delete(p.id);
      ref.offline.delete(p.id);
      ref.follows.get(p.id).clear();
      for (const s of ref.follows.values()) s.delete(p.id);
    } else {
      // verify full snapshot against reference model
      const res = await ask(null, undefined, "scope=bricks&includeOffline=true");
      checkOraRankTrust(res, { includeOffline: true });
      const expectIds = map => [...map.entries()].filter(([id]) => !ref.optout.has(id)).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).map(([id, s]) => [id, s]);
      assert.deepEqual(res.rows.map(r => [r.playerId, r.score]), expectIds(ref.verified));
      assert.deepEqual(res.selfReportedRows.map(r => [r.playerId, r.score]), expectIds(ref.self));
      assert.deepEqual(res.stepAssistedRows.map(r => [r.playerId, r.score]), expectIds(ref.step));
      assert.deepEqual(res.offlineRows.map(r => [r.playerId, r.score]), expectIds(ref.offline));
      // Check friends view for `p` never includes blocked peers or opted-out peers.
      const friendsRes = await ask(p, undefined, "scope=bricks&filter=friends");
      for (const r of friendsRes.rows) {
        assert.equal(ref.optout.has(r.playerId), false);
        assert.equal(ref.blocked.get(p.id).has(r.playerId), false);
      }
    }
  }
});

test("D1 runs_public oracle: STARTER=404/500 & pre-verify stay out of verified, privacy/friends/page/moderation enforced, fail-closed without env", async t => {
  const { ask, storage, d1 } = harness(t);
  const a = actor(1), b = actor(2), c = actor(3), d = actor(4);

  // Set up profile_cards, display_profiles, private_names (must NEVER leak!), social_edges, social_pairs, pages.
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
  storage.sql.exec("INSERT INTO social_edges VALUES(?,?,?)", a.id, b.id, 0); // a follows b
  storage.sql.exec("INSERT INTO social_edges VALUES(?,?,?)", a.id, c.id, 1); // a blocks c
  storage.sql.exec("INSERT INTO social_pairs VALUES(?,?,?,?,?,?)", a.id, d.id, a.id, "t", 1, 1); // mutual friend
  // c also blocks b (must NOT leak to a!)
  storage.sql.exec("INSERT INTO social_edges VALUES(?,?,?)", c.id, b.id, 1);

  const pubPage = "1".repeat(32);
  const privPage = "2".repeat(32);
  storage.sql.exec("INSERT INTO pages VALUES(?,?,?,?,?,?)", pubPage, a.id, "Public", "public", "", "");
  storage.sql.exec("INSERT INTO pages VALUES(?,?,?,?,?,?)", privPage, a.id, "Private", "personal", "", "");

  // Pre-verify & STARTER=404/500 rows with huge client-claimed scores MUST NOT enter verified `rows`!
  d1.insertRun({ run_id: "run_preverify_1", owner: c.id, app_id: "rhythm-lanes", trust: "self_reported", replayed: 0, score: 99999 });
  d1.insertRun({ run_id: "run_starter_404", owner: b.id, app_id: "rhythm-lanes", trust: "self_reported", replayed: 0, score: 88888 });
  // Forged `audited` row in runs_public must NOT emit `audited`!
  d1.insertRun({ run_id: "run_fake_audit", owner: c.id, app_id: "rhythm-lanes", trust: "audited", replayed: 1, score: 77777 });
  // Valid replayed verified runs.
  d1.insertRun({ run_id: "run_ver_a_001", owner: a.id, app_id: "rhythm-lanes", score: 400, metric: "bpm_score", updated_at: 100 });
  d1.insertRun({ run_id: "run_ver_b_001", owner: b.id, app_id: "rhythm-lanes", score: 400, metric: "bpm_score", updated_at: 100 });
  d1.insertRun({ run_id: "run_ver_d_001", owner: d.id, app_id: "rhythm-lanes", score: 250, metric: "bpm_score", updated_at: 100 });
  // step-assisted & offline runs.
  d1.insertRun({ run_id: "run_step_001", owner: a.id, app_id: "rhythm-lanes", trust: "verified", replayed: 1, next_tick_assisted: 1, score: 9999 });
  d1.insertRun({ run_id: "run_off_001", owner: d.id, app_id: "rhythm-lanes", trust: "verified", replayed: 1, offline: 1, score: 5000 });
  // Pool row sneaking into runs_public must never appear.
  d1.insertRun({ run_id: "run_pool_leak", owner: a.id, app_id: "super-backroom-pool", score: 999 });

  const def = await ask(null, undefined, "scope=rhythm-lanes");
  checkOraRankTrust(def, { includeOffline: false });
  assert.equal(def.sources.runsPublic, true);
  assert.deepEqual(def.rows.map(r => [r.playerId, r.score, r.rank, r.trust]), [
    [a.id, 400, 1, "verified"],
    [b.id, 400, 1, "verified"],
    [d.id, 250, 3, "verified"],
  ]);
  assert.equal(def.rows[0].avatarP2, customP2);
  assert.equal(def.rows[1].displayName, "BeaconB");
  assert.doesNotMatch(JSON.stringify(def), /SECRET_PET_NAME/);
  assert.equal(def.rows.some(r => r.trust === "audited"), false);
  assert.equal(def.selfReportedRows.some(r => r.runId === "run_preverify_1"), true);
  assert.equal(def.selfReportedRows.some(r => r.runId === "run_starter_404"), true);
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

  // filter=friends & filter=mine require auth.
  await ask(null, undefined, "scope=rhythm-lanes&filter=friends", 401);
  await ask(null, undefined, "scope=rhythm-lanes&filter=mine", 401);
  const aFriends = await ask(a, undefined, "scope=rhythm-lanes&filter=friends");
  assert.deepEqual(aFriends.rows.map(r => r.playerId), [a.id, b.id, d.id]);
  const aMine = await ask(a, undefined, "scope=rhythm-lanes&filter=mine");
  assert.deepEqual(aMine.rows.map(r => r.playerId), [a.id]);

  // runId ownership enforcement on POST.
  await ask(a, profile("Alpha", customP2), "scope=rhythm-lanes");
  await ask(a, { action: "score", score: 10, runId: "run_starter_404" }, "scope=rhythm-lanes", 403);
  await ask(a, { action: "score", score: 10, runId: "run_missing_999" }, "scope=rhythm-lanes", 404);
  await ask(a, { action: "score", score: 10, runId: "run_ver_a_001" }, "scope=bricks", 400);
  await ask(a, { action: "score", score: 10, runId: "run_ver_a_001" }, "scope=rhythm-lanes", 200);

  // Page scope privacy.
  assert.equal((await ask(null, undefined, `scope=page:${pubPage}`)).disabled, false);
  await ask(null, undefined, `scope=page:${privPage}`, 404);
  await ask(b, undefined, `scope=page:${privPage}&filter=mine`, 403);
  assert.equal((await ask(a, undefined, `scope=page:${privPage}&filter=mine`)).disabled, false);

  // Moderation hides player/run cleanly.
  storage.sql.exec("INSERT INTO league_moderation VALUES(?,?,?,?,?)", "run_ver_b_001", "run", "rhythm-lanes", "bot", 1);
  storage.sql.exec("INSERT INTO league_moderation VALUES(?,?,?,?,?)", d.id, "player", null, "abuse", 1);
  const afterMod = await ask(null, undefined, "scope=rhythm-lanes");
  assert.deepEqual(afterMod.rows.map(r => r.playerId), [a.id]);

  // Withdraw works even without league_players profile row (tombstones runs_public!).
  await ask(a, { action: "withdraw" }, "scope=rhythm-lanes");
  assert.deepEqual((await ask(null, undefined, "scope=rhythm-lanes")).rows, []);

  // Fail-closed when env is null.
  const noEnv = harness(t, { withGraph: false });
  const closed = await noEnv.ask(null, undefined, "scope=rhythm-lanes");
  assert.equal(closed.sources.runsPublic, false);
  assert.deepEqual(closed.rows, []);
});

test("#27669 & #27700 oracle: all flagship apps + 10+ accounts + 1000-row benchmark < 100ms", async t => {
  const { ask, d1 } = harness(t);
  const flagship = [
    "shogi", "rhythm-lanes", "connect-four", "reversi", "mancala",
    "checkers", "chess", "metronome-tap-tempo", "pool-chemistry",
  ];
  const p1 = actor(1);
  await ask(p1, profile("Flagship"), "scope=shogi");
  for (const app of flagship) {
    const post = await ask(p1, { action: "score", score: 123, metric: "points", cohort: "season-1" }, `scope=${app}&cohort=season-1`);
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
      score: i <= 3 ? 500 : 500 - i,
      updated_at: 2000 + i,
    });
  }
  const ten = await ask(null, undefined, "scope=shogi");
  assert.equal(ten.rows.length, 15);
  assert.deepEqual(ten.rows.slice(0, 4).map(r => r.rank), [1, 1, 1, 4]);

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
  const samples = [];
  for (let k = 0; k < 25; k++) {
    const start = performance.now();
    const res = await ask(null, undefined, `scope=bricks&cohort=${benchHash}`);
    const elapsed = performance.now() - start;
    assert.equal(res.rows.length, 100);
    samples.push(elapsed);
  }
  samples.sort((a, b) => a - b);
  const p50 = samples[Math.floor(samples.length * 0.5)];
  const p95 = samples[Math.floor(samples.length * 0.95)];
  const p99 = samples[samples.length - 1];
  console.log(`M2b 1000-row leaderboard latency ms: p50=${p50.toFixed(2)} p95=${p95.toFixed(2)} p99=${p99.toFixed(2)}`);
  assert.ok(p99 < 100, `expected p99 < 100ms, got ${p99.toFixed(2)}ms`);
});

test("workerd oracle: Miniflare serves legacy + generalized id.leaderboard/v1 + Pool veto with zero CORS and private no-store", async t => {
  const require = createRequire(import.meta.url);
  const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
  const { outputFiles } = await build({
    entryPoints: ["src/public.ts"], format: "esm", bundle: true,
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
