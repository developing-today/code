import test from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

import {
  DEFAULT_VERIFIED_TIERS,
  VERIFICATION_TIERS,
  compareLeaderboardRows,
  leagueResponse,
  mergeShardStandings,
} from "../src/league.mjs";
import {
  ensureRunsPublicD1,
  publicReplayCounts,
  queryRunsPublicRank,
  routeRuns,
  runsInternal,
  runsPublicSchemaSql,
  serveRuns,
} from "../src/runs.mjs";
import { canonicalRunJson, sha256HexSync } from "../../id/examples/roc-web-wasm/web/live-session.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const origin = "https://developing.today";
const endpoint = origin + "/try/league/api?";

function actor(n) {
  return { id: "u-" + n.toString(16).padStart(64, "0"), guest: false };
}

function makeStorage() {
  const db = new DatabaseSync(":memory:");
  return {
    db,
    sql: {
      exec(sql, ...args) {
        const stmt = db.prepare(sql);
        const bound = args.map((a) => (a instanceof ArrayBuffer ? new Uint8Array(a) : a));
        if (/^\s*(SELECT|PRAGMA)|RETURNING\b/i.test(sql)) {
          const rows = stmt.all(...bound);
          return { toArray: () => rows };
        }
        stmt.run(...bound);
        return { toArray: () => [] };
      },
    },
    transactionSync(fn) {
      db.exec("BEGIN IMMEDIATE");
      try {
        const out = fn();
        db.exec("COMMIT");
        return out;
      } catch (e) {
        try { db.exec("ROLLBACK"); } catch { /* noop */ }
        throw e;
      }
    },
  };
}

function makeD1(initSchema = true) {
  const db = new DatabaseSync(":memory:");
  if (initSchema) {
    for (const stmt of runsPublicSchemaSql) db.exec(stmt);
  }
  const prepare = (sql) => {
    const runWith = (args) => ({
      async all() {
        const stmt = db.prepare(sql);
        if (/^\s*(SELECT|PRAGMA)/i.test(sql)) {
          return { results: stmt.all(...args) };
        }
        stmt.run(...args);
        return { results: [] };
      },
      async first() {
        const stmt = db.prepare(sql);
        return stmt.get(...args) ?? null;
      },
      async run() {
        const stmt = db.prepare(sql);
        const res = stmt.run(...args);
        return { success: true, meta: { changes: Number(res.changes ?? 0) } };
      },
    });
    const base = runWith([]);
    return {
      ...base,
      bind(...args) {
        return runWith(args);
      },
    };
  };
  return {
    db,
    prepare,
    async batch(stmts) {
      const out = [];
      for (const s of stmts) out.push(await s.run());
      return out;
    },
  };
}

async function makeSigner() {
  const pair = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const sign = async (text) => {
    const sig = await crypto.subtle.sign("Ed25519", pair.privateKey, new TextEncoder().encode(text));
    return Buffer.from(sig).toString("base64url");
  };
  const verify = async (text, b64) => {
    const sig = Buffer.from(b64, "base64url");
    return crypto.subtle.verify("Ed25519", pair.publicKey, sig, new TextEncoder().encode(text));
  };
  return { sign, verify };
}

async function makeSignedVmProof({
  sign,
  issuer,
  playerId,
  runId,
  appId,
  score,
  boardId = "main",
  omitBoardId = false,
  verificationTier = "verified_replay",
  omitVerificationTier = false,
  systemId = "nes",
  cartridgeSha256 = "c".repeat(64),
  abi = "id.vm-replay/v1",
  metrics = undefined,
  combat = undefined,
  outcome = undefined,
  opponentElo = undefined,
  opponentId = undefined,
  settingsHash = "default",
  finalStateHash = "f".repeat(64),
}) {
  const claims = {
    format: "id.run.receipt/v1",
    issuer,
    mode: "replay",
    playerId,
    runId,
    appId,
    ...(!omitBoardId ? { boardId } : {}),
    score,
    settingsHash,
    buildSha256: cartridgeSha256,
    finalStateHash,
    systemId,
    cartridgeSha256,
    abi,
    ...(!omitVerificationTier ? { verificationTier } : {}),
    ...(metrics ? { metrics } : {}),
    ...(combat ? { combat } : {}),
    ...(outcome !== undefined ? { outcome } : {}),
    ...(opponentElo !== undefined ? { opponentElo } : {}),
    ...(opponentId !== undefined ? { opponentId } : {}),
  };
  const resultId = sha256HexSync(canonicalRunJson(claims));
  const signed = { ...claims, resultId };
  const signature = await sign(canonicalRunJson(signed));
  return { receipt: { ...signed, signature } };
}

async function callLeague(storage, env, viewer, queryStr, body = undefined) {
  const method = body === undefined ? "GET" : "POST";
  const payload = body === undefined ? undefined : JSON.stringify(body);
  const req = new Request(endpoint + queryStr, {
    method,
    headers: payload
      ? {
          "content-type": "application/json",
          "content-length": String(Buffer.byteLength(payload)),
          origin,
        }
      : {},
    body: payload,
  });
  const res = await leagueResponse(req, storage, viewer, () => true, env);
  return { status: res.status, body: await res.json() };
}

test("oracle (F8): 5 verification tiers, strict default hiding of self_reported, opt-in lookup, and signed VM receipt tiers", async () => {
  const storage = makeStorage();
  const d1 = makeD1(true);
  const { sign, verify } = await makeSigner();
  const issuer = origin;
  const env = {
    GRAPH: d1,
    RUN_ISSUER: issuer,
    verifyRunReceipt: verify,
    RUN_VALIDATORS: {
      bricks: { buildSha256: "b".repeat(64), validatorSha256: "v".repeat(64) },
    },
  };

  assert.deepEqual(VERIFICATION_TIERS, [
    "verified_roc",
    "verified_replay",
    "verified_ram_watch",
    "verified_host_abi",
    "self_reported",
  ]);
  assert.deepEqual(DEFAULT_VERIFIED_TIERS, [
    "verified_roc",
    "verified_replay",
    "verified_ram_watch",
    "verified_host_abi",
  ]);

  const p1 = actor(1);
  const p2 = actor(2);
  const p3 = actor(3);
  const p4 = actor(4);

  // Insert 3 verified VM cartridge runs with distinct verification tiers + 1 tampered unsigned claim.
  const insertVmRun = async (runId, owner, score, verificationTier, abi, { tamper = false, boardId = "main", metrics = null } = {}) => {
    const cartSha = "a".repeat(64);
    const proof = await makeSignedVmProof({
      sign,
      issuer,
      playerId: owner,
      runId,
      appId: "falling-nes",
      score: tamper ? score + 1 : score,
      boardId,
      verificationTier,
      systemId: "nes",
      cartridgeSha256: cartSha,
      abi,
      metrics,
    });
    const headerJson = JSON.stringify({
      format: "id.run/v1",
      runId,
      appId: "falling-nes",
      boardId,
      systemId: "nes",
      cartridgeSha256: cartSha,
      scoreProof: proof,
    });
    d1.db.prepare(`
      INSERT INTO runs_public(
        run_id, owner, app_id, app_version, build_sha256, mode_root, seed, settings_hash,
        started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
        offline, next_tick_assisted, settings_changed, restarted, trust, replayed,
        score, metric, final_state_hash, header_json, updated_at,
        board_id, sort_direction, metrics_json, verification_tier, system_id, cartridge_sha256
      ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
    `).run(
      runId, owner, "falling-nes", "1", cartSha, "system", "0", "default",
      1000, 2000, "ended", 10, 512, 600, 1,
      0, 0, 0, 0, "verified", 1,
      score, "points", "f".repeat(64), headerJson, 2000,
      boardId, "desc", metrics ? JSON.stringify(metrics) : null, verificationTier, "nes", cartSha,
    );
  };

  await insertVmRun("run_vm_replay_01", p1.id, 1500, "verified_replay", "id.vm-replay/v1", { metrics: { score: 1500, levelReached: 4 } });
  await insertVmRun("run_vm_watch_02", p2.id, 2200, "verified_ram_watch", "id.vm-watch/v1", { metrics: { score: 2200, levelReached: 6 } });
  await insertVmRun("run_vm_abi_03", p3.id, 1800, "verified_host_abi", "id.vm-telemetry/v1", { metrics: { score: 1800, levelReached: 5 } });
  // Tampered receipt claiming score 999999 must fail closed to self_reported!
  await insertVmRun("run_vm_tamper_04", p4.id, 999999, "verified_replay", "id.vm-replay/v1", { tamper: true });

  // Also submit an Option 4 self-reported PB via POST op="submit_self_reported".
  const submitRes = await callLeague(storage, env, p4, "scope=falling-nes", {
    op: "submit_self_reported",
    score: 50000,
    metrics: { score: 50000, levelReached: 10 },
  });
  assert.equal(submitRes.status, 200);
  assert.equal(submitRes.body.selfReportedAvailable, true);
  assert.deepEqual(submitRes.body.selfReportedRows, [], "POST default response must NOT leak selfReportedRows");

  // Default GET returns ONLY verified tiers and hides selfReportedRows!
  const def = await callLeague(storage, env, null, "scope=falling-nes");
  assert.equal(def.status, 200);
  assert.equal("board" in def.body, false, "non-competition leaderboard must NOT set top-level `board` (compat with app-services.mjs:305)");
  assert.equal(def.body.boardId, "main");
  assert.equal(def.body.boardSpec.direction, "desc");
  assert.ok(Array.isArray(def.body.boards) && def.body.boards.length >= 1);
  assert.deepEqual(def.body.verificationTiers, VERIFICATION_TIERS);
  assert.equal(def.body.selfReportedAvailable, true);
  assert.deepEqual(def.body.selfReportedRows, []);
  assert.deepEqual(
    def.body.rows.map((r) => [r.playerId, r.score, r.trust, r.verificationTier, r.rank]),
    [
      [p2.id, 2200, "verified", "verified_ram_watch", 1],
      [p3.id, 1800, "verified", "verified_host_abi", 2],
      [p1.id, 1500, "verified", "verified_replay", 3],
    ],
  );
  assert.deepEqual(def.body.rows[0].metrics, { score: 2200, levelReached: 6 });

  // Filter by specific verificationTier (cache key must also stay isolated from default!).
  const onlyWatch = await callLeague(storage, env, null, "scope=falling-nes&verificationTier=verified_ram_watch");
  assert.equal(onlyWatch.status, 200);
  assert.deepEqual(onlyWatch.body.rows.map((r) => r.playerId), [p2.id]);
  assert.deepEqual(onlyWatch.body.selfReportedRows, []);

  const onlyAbi = await callLeague(storage, env, null, "scope=falling-nes&trust=verified_host_abi");
  assert.equal(onlyAbi.status, 200);
  assert.deepEqual(onlyAbi.body.rows.map((r) => r.playerId), [p3.id]);

  // Conflicting trust + verificationTier rejected with 400.
  const conflict = await callLeague(storage, env, null, "scope=falling-nes&trust=audited&verificationTier=self_reported");
  assert.equal(conflict.status, 400);

  // Explicit opt-in includeSelfReported=1 surfaces Option 4 rows without polluting verified `rows`.
  const optIn = await callLeague(storage, env, null, "scope=falling-nes&includeSelfReported=1");
  assert.equal(optIn.status, 200);
  assert.equal(optIn.body.rows.length, 3);
  assert.ok(optIn.body.selfReportedRows.length >= 1);
  assert.equal(optIn.body.selfReportedRows[0].playerId, p4.id);
  assert.equal(optIn.body.selfReportedRows[0].verificationTier, "self_reported");

  // Explicit trust=self_reported returns self_reported entries in `rows` AND `selfReportedRows`.
  const selfOnly = await callLeague(storage, env, null, "scope=falling-nes&trust=self_reported");
  assert.equal(selfOnly.status, 200);
  assert.equal(selfOnly.body.rows[0].playerId, p4.id);
  assert.equal(selfOnly.body.rows[0].verificationTier, "self_reported");
});

test("oracle (F7): multi-board isolation, ASC racing time trials + tiebreakers, platformer levels, and ad-hoc custom boards", async () => {
  const storage = makeStorage();
  const env = {};
  const p1 = actor(11);
  const p2 = actor(12);
  const p3 = actor(13);

  // Racing ASC board (`stunt-bike-trials`, main: timeMs ASC, tiebreakers: deaths ASC, bestLapMs ASC).
  await callLeague(storage, env, p1, "scope=stunt-bike-trials", {
    op: "submit_self_reported",
    metrics: { timeMs: 42000, deaths: 2, bestLapMs: 13900, splitsMs: [14000, 13900, 14100] },
  });
  await callLeague(storage, env, p2, "scope=stunt-bike-trials", {
    op: "submit_self_reported",
    metrics: { timeMs: 42000, deaths: 0, bestLapMs: 14100 },
  });
  await callLeague(storage, env, p3, "scope=stunt-bike-trials", {
    op: "submit_self_reported",
    metrics: { timeMs: 39500, deaths: 1, bestLapMs: 13000 },
  });
  // Slower time by p3 must NOT overwrite p3's faster 39500ms PB!
  await callLeague(storage, env, p3, "scope=stunt-bike-trials", {
    op: "submit_self_reported",
    metrics: { timeMs: 45000, deaths: 0, bestLapMs: 15000 },
  });
  // Faster time by p1 (38000ms) DOES overwrite 42000ms!
  await callLeague(storage, env, p1, "scope=stunt-bike-trials", {
    op: "submit_self_reported",
    metrics: { timeMs: 38000, deaths: 1, bestLapMs: 12500 },
  });
  // Also post to a DIFFERENT board (`track:course-1:race`) — must stay completely isolated from `main`!
  await callLeague(storage, env, p2, "scope=stunt-bike-trials&boardId=track:course-1:race", {
    op: "submit_self_reported",
    boardId: "track:course-1:race",
    metrics: { timeMs: 25000, bestLapMs: 12000 },
  });

  const raceMain = await callLeague(storage, env, null, "scope=stunt-bike-trials&trust=self_reported");
  assert.equal(raceMain.status, 200);
  assert.equal(raceMain.body.boardSpec.direction, "asc");
  assert.deepEqual(
    raceMain.body.rows.map((r) => [r.playerId, r.score, r.rank]),
    [
      [p1.id, 38000, 1],
      [p3.id, 39500, 2],
      [p2.id, 42000, 3],
    ],
  );
  const raceTrack = await callLeague(storage, env, null, "scope=stunt-bike-trials&boardId=track:course-1:race&trust=self_reported");
  assert.deepEqual(raceTrack.body.rows.map((r) => [r.playerId, r.score]), [[p2.id, 25000]]);

  // Platformer level progression (`echo-spire`: main = levelsCompleted DESC, deaths ASC, timeMs ASC; level:1 = timeMs ASC).
  await callLeague(storage, env, p1, "scope=echo-spire", {
    op: "submit_self_reported",
    metrics: { levelsCompleted: 12, deaths: 5, timeMs: 90000 },
  });
  await callLeague(storage, env, p2, "scope=echo-spire", {
    op: "submit_self_reported",
    metrics: { levelsCompleted: 12, deaths: 1, timeMs: 95000 },
  });
  // Tiebreaker improvement: p1 improves deaths from 5 -> 1 and faster time 85000ms at same levelsCompleted=12!
  await callLeague(storage, env, p1, "scope=echo-spire", {
    op: "submit_self_reported",
    metrics: { levelsCompleted: 12, deaths: 1, timeMs: 85000 },
  });
  const spireMain = await callLeague(storage, env, null, "scope=echo-spire&trust=self_reported");
  assert.deepEqual(
    spireMain.body.rows.map((r) => [r.playerId, r.score, r.metrics.deaths, r.metrics.timeMs, r.rank]),
    [
      [p1.id, 12, 1, 85000, 1],
      [p2.id, 12, 1, 95000, 2],
    ],
  );

  // Arbitrary scoreless app (`notes-wall`) still supports Option 4 self-reported PB lookup!
  const anyAppPost = await callLeague(storage, env, p1, "scope=notes-wall", {
    op: "submit_self_reported",
    score: 77,
    metric: "notes",
  });
  assert.equal(anyAppPost.status, 200);
  const anyAppDef = await callLeague(storage, env, null, "scope=notes-wall");
  assert.equal(anyAppDef.body.selfReportedAvailable, true);
  assert.deepEqual(anyAppDef.body.selfReportedRows, []);
  const anyAppSelf = await callLeague(storage, env, null, "scope=notes-wall&includeSelfReported=1");
  assert.equal(anyAppSelf.body.selfReportedRows[0].score, 77);

  // Registered board direction cannot be inverted by client.
  const badDir = await callLeague(storage, env, p1, "scope=stunt-bike-trials", {
    op: "submit_self_reported",
    score: 100,
    sortDirection: "desc",
  });
  assert.equal(badDir.status, 400);

  // Forbidden server-owned keys rejected.
  const forgedTier = await callLeague(storage, env, p1, "scope=echo-spire", {
    op: "submit_self_reported",
    score: 12,
    verificationTier: "verified_roc",
  });
  assert.equal(forgedTier.status, 400);

  // mergeShardStandings ASC + tiebreaker parity.
  const mergedAsc = mergeShardStandings(
    [
      [{ playerId: p1.id, scope: "stunt-bike-trials", score: 40000, trust: "verified", verificationTier: "verified_replay", metrics: { deaths: 2 }, updatedAt: 10 }],
      [{ playerId: p2.id, scope: "stunt-bike-trials", score: 40000, trust: "verified", verificationTier: "verified_replay", metrics: { deaths: 0 }, updatedAt: 20 }],
    ],
    { trust: "verified_replay", direction: "asc", tiebreakers: [{ key: "deaths", direction: "asc" }] },
  );
  assert.deepEqual(mergedAsc.map((r) => [r.playerId, r.rank]), [[p2.id, 1], [p1.id, 2]]);
  assert.ok(compareLeaderboardRows(mergedAsc[0], mergedAsc[1], { direction: "asc", tiebreakers: [{ key: "deaths", direction: "asc" }] }) < 0);
});

test("oracle (F7): op=record_match W/L/D, K/D/A, deterministic Elo, streaks, runId dedupe, verified vs self_reported separation & withdrawal cleanup", async () => {
  const storage = makeStorage();
  const d1 = makeD1(true);
  const { sign, verify } = await makeSigner();
  const issuer = origin;
  const env = { GRAPH: d1, RUN_ISSUER: issuer, verifyRunReceipt: verify };
  const p1 = actor(21);
  const p2 = actor(22);

  // Record 2 wins + 1 loss for p1 on vector-tank match:kda (self-reported)
  const r1 = await callLeague(storage, env, p1, "scope=vector-tank&boardId=match:kda", {
    op: "record_match",
    boardId: "match:kda",
    outcome: "win",
    kills: 8,
    deaths: 2,
    assists: 4,
    opponentElo: 1200,
  });
  assert.equal(r1.status, 200);
  assert.equal(r1.body.matchStats.elo, 1216);
  assert.equal(r1.body.matchStats.eloDelta, 16);
  assert.equal(r1.body.matchStats.wins, 1);
  assert.equal(r1.body.matchStats.kda, 6);
  assert.equal(r1.body.matchStats.winRate, 1);
  assert.equal(r1.body.matchStats.streak, 1);
  assert.equal(r1.body.matchStats.bestStreak, 1);
  assert.equal(r1.body.matchStats.verificationTier, "self_reported");

  const r2 = await callLeague(storage, env, p1, "scope=vector-tank&boardId=match:kda", {
    op: "record_match",
    boardId: "match:kda",
    outcome: "win",
    kills: 4,
    deaths: 2,
    assists: 2,
    opponentElo: 1400,
  });
  assert.equal(r2.status, 200);
  assert.ok(r2.body.matchStats.elo > 1235, "upset win vs 1400 Elo yields > 19 delta");
  assert.equal(r2.body.matchStats.streak, 2);
  assert.equal(r2.body.matchStats.bestStreak, 2);
  assert.equal(r2.body.matchStats.kda, 4.5); // (12 + 6) / 4

  const r3 = await callLeague(storage, env, p1, "scope=vector-tank&boardId=match:kda", {
    op: "record_match",
    boardId: "match:kda",
    outcome: "loss",
    kills: 1,
    deaths: 2,
    assists: 1,
    opponentElo: 1200,
  });
  assert.equal(r3.status, 200);
  assert.equal(r3.body.matchStats.wins, 2);
  assert.equal(r3.body.matchStats.losses, 1);
  assert.equal(r3.body.matchStats.streak, -1);
  assert.equal(r3.body.matchStats.bestStreak, 2);

  // p2 records a verified match backed by a signed VM receipt runId -> enters verified_tier!
  const cartSha = "d".repeat(64);
  const runId = "run_match_verified_01";
  const proof = await makeSignedVmProof({
    sign,
    issuer,
    playerId: p2.id,
    runId,
    appId: "vector-tank",
    score: 10,
    boardId: "match:kda",
    verificationTier: "verified_replay",
    systemId: "wasm4",
    cartridgeSha256: cartSha,
    abi: "id.vm-replay/v1",
    combat: { outcome: "win", kills: 10, deaths: 1, assists: 2 },
  });
  d1.db.prepare(`
    INSERT INTO runs_public(
      run_id, owner, app_id, app_version, build_sha256, mode_root, seed, settings_hash,
      started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
      offline, next_tick_assisted, settings_changed, restarted, trust, replayed,
      score, metric, final_state_hash, header_json, updated_at,
      board_id, sort_direction, metrics_json, verification_tier, system_id, cartridge_sha256
    ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
  `).run(
    runId, p2.id, "vector-tank", "1", cartSha, "system", "0", "default",
    1000, 2000, "ended", 10, 512, 600, 1,
    0, 0, 0, 0, "verified", 1,
    10, "kda", "f".repeat(64), JSON.stringify({ format: "id.run/v1", runId, appId: "vector-tank", scoreProof: proof }), 2000,
    "match:kda", "desc", null, "verified_replay", "wasm4", cartSha,
  );

  const verMatch = await callLeague(storage, env, p2, "scope=vector-tank&boardId=match:kda", {
    op: "record_match",
    boardId: "match:kda",
    outcome: "win",
    kills: 10,
    deaths: 1,
    assists: 2,
    runId,
  });
  assert.equal(verMatch.status, 200);
  assert.equal(verMatch.body.matchStats.verificationTier, "verified_replay");
  assert.equal(verMatch.body.matchStats.kda, 12);

  // Replay-farming the same runId MUST fail with 409!
  const dupMatch = await callLeague(storage, env, p2, "scope=vector-tank&boardId=match:kda", {
    op: "record_match",
    boardId: "match:kda",
    outcome: "win",
    kills: 10,
    deaths: 1,
    assists: 2,
    runId,
  });
  assert.equal(dupMatch.status, 409);

  // Default GET shows ONLY p2 (verified_replay), hides p1 (self_reported).
  const defKda = await callLeague(storage, env, null, "scope=vector-tank&boardId=match:kda");
  assert.equal(defKda.status, 200);
  assert.deepEqual(defKda.body.rows.map((r) => [r.playerId, r.score, r.verificationTier]), [[p2.id, 12, "verified_replay"]]);
  assert.equal(defKda.body.rows[0].matchStats.kills, 10);
  assert.deepEqual(defKda.body.selfReportedRows, []);

  // Opt-in includeSelfReported=1 surfaces p1's matchStats.
  const optKda = await callLeague(storage, env, null, "scope=vector-tank&boardId=match:kda&includeSelfReported=1");
  assert.equal(optKda.body.selfReportedRows.length, 1);
  assert.equal(optKda.body.selfReportedRows[0].playerId, p1.id);
  assert.equal(optKda.body.selfReportedRows[0].matchStats.wins, 2);

  // Cannot forge server-owned elo/wins/kda fields in record_match.
  const forgedElo = await callLeague(storage, env, p1, "scope=vector-tank&boardId=match:kda", {
    op: "record_match",
    outcome: "win",
    elo: 3999,
  });
  assert.equal(forgedElo.status, 400);

  // Withdrawal cleans league_board_entries, league_match_stats, and league_match_runs!
  const wd = await callLeague(storage, env, p2, "scope=vector-tank", { action: "withdraw" });
  assert.equal(wd.status, 200);
  assert.equal(storage.db.prepare("SELECT count(*) AS n FROM league_match_stats WHERE player_id=?").get(p2.id).n, 0);
  assert.equal(storage.db.prepare("SELECT count(*) AS n FROM league_match_runs WHERE player_id=?").get(p2.id).n, 0);

  // Pool veto on both new POST ops.
  const poolMatch = await callLeague(storage, env, p1, "scope=pool", { op: "record_match", outcome: "win" });
  assert.equal(poolMatch.status, 403);
  const poolSelf = await callLeague(storage, env, p1, "scope=super-backroom-pool", { op: "submit_self_reported", score: 5 });
  assert.equal(poolSelf.status, 403);
});

test("oracle (F7/F8): pre-M2 SQLite additive migration (D1 & DO), ASC + boardId queryRunsPublicRank covering index, and cartridge publicReplayCounts", async () => {
  // 1. Pre-M2 D1 table (30 columns, missing the 6 new columns) migrates cleanly via ensureRunsPublicD1!
  const legacyD1 = makeD1(false);
  legacyD1.db.exec(`CREATE TABLE runs_public (
    run_id TEXT PRIMARY KEY, owner TEXT NOT NULL, app_id TEXT NOT NULL, app_version TEXT NOT NULL,
    build_sha256 TEXT NOT NULL, mode_root TEXT NOT NULL, world_id TEXT, cabinet_id TEXT, instance_id TEXT,
    seed TEXT NOT NULL, settings_hash TEXT NOT NULL, started_at INTEGER NOT NULL, ended_at INTEGER,
    status TEXT NOT NULL, frame_count INTEGER NOT NULL, total_bytes INTEGER NOT NULL, ticks INTEGER NOT NULL,
    rounds INTEGER NOT NULL, offline INTEGER NOT NULL, next_tick_assisted INTEGER NOT NULL,
    settings_changed INTEGER NOT NULL, restarted INTEGER NOT NULL, trust TEXT NOT NULL, replayed INTEGER NOT NULL,
    score REAL, metric TEXT, final_state_hash TEXT, graph_action_id TEXT, header_json TEXT NOT NULL, updated_at INTEGER NOT NULL
  )`);
  await ensureRunsPublicD1(legacyD1);
  const migratedCols = new Set(legacyD1.db.prepare("PRAGMA table_info(runs_public)").all().map((c) => c.name));
  for (const col of ["board_id", "sort_direction", "metrics_json", "verification_tier", "system_id", "cartridge_sha256"]) {
    assert.equal(migratedCols.has(col), true, `missing migrated D1 column ${col}`);
  }

  // Insert racing ASC runs across two boards + a cartridge ended run + a Pool run.
  const insertRow = (id, appId, boardId, score, status = "ended", systemId = null) => {
    legacyD1.db.prepare(`
      INSERT INTO runs_public(
        run_id, owner, app_id, app_version, build_sha256, mode_root, seed, settings_hash,
        started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
        offline, next_tick_assisted, settings_changed, restarted, trust, replayed,
        score, metric, header_json, updated_at, board_id, sort_direction, system_id
      ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
    `).run(
      id, actor(1).id, appId, "1", "a".repeat(64), systemId ? "system" : "player", "0", "s1",
      100, 200, status, 5, 100, 10, 1, 0, 0, 0, 0, "verified", 1,
      score, "timeMs", "{}", 200, boardId, "asc", systemId,
    );
  };
  insertRow("r_lap_1", "lantern-karts", "track:circuit-1:lap", 12500);
  insertRow("r_lap_2", "lantern-karts", "track:circuit-1:lap", 11200);
  insertRow("r_lap_3", "lantern-karts", "track:circuit-1:lap", 11200);
  insertRow("r_lap_4", "lantern-karts", "track:circuit-1:lap", 14000);
  insertRow("r_race_1", "lantern-karts", "track:circuit-1:race", 9000); // different board!
  insertRow("r_cart_1", "zork-mini-cart", "main", null, "ended", "zmachine");
  insertRow("r_cart_2", "zork-mini-cart", "main", null, "ended", "zmachine");
  insertRow("r_pool_1", "pool", "main", 500, "ended", null);

  // ASC competition ranking isolated by boardId
  assert.deepEqual(
    await queryRunsPublicRank(legacyD1, { appId: "lantern-karts", boardId: "track:circuit-1:lap", settingsHash: "s1", score: 11200, direction: "asc" }),
    { rank: 1, totalPlayers: 4 },
  );
  assert.deepEqual(
    await queryRunsPublicRank(legacyD1, { appId: "lantern-karts", boardId: "track:circuit-1:lap", settingsHash: "s1", score: 12500, direction: "asc" }),
    { rank: 3, totalPlayers: 4 },
  );
  assert.deepEqual(
    await queryRunsPublicRank(legacyD1, { appId: "lantern-karts", boardId: "track:circuit-1:lap", settingsHash: "s1", score: 14000, direction: "asc" }),
    { rank: 4, totalPlayers: 4 },
  );
  // Pool excluded
  assert.deepEqual(
    await queryRunsPublicRank(legacyD1, { appId: "pool", boardId: "main", score: 500, direction: "desc" }),
    { rank: null, totalPlayers: 0 },
  );

  // Verify EXPLAIN QUERY PLAN uses COVERING INDEX with zero TEMP B-TREE for boardId + ASC!
  const plan = legacyD1.db.prepare(
    "EXPLAIN QUERY PLAN SELECT COUNT(*) AS n FROM runs_public WHERE app_id=? AND board_id=? AND settings_hash=? AND status='ended' AND score IS NOT NULL AND score < ?",
  ).all("lantern-karts", "track:circuit-1:lap", "s1", 12500);
  const planText = plan.map((r) => r.detail).join(" | ");
  assert.match(planText, /COVERING INDEX runs_public_board_id_rank/i, `expected covering index, got: ${planText}`);
  assert.doesNotMatch(planText, /TEMP B-TREE/i, `unexpected TEMP B-TREE in: ${planText}`);

  // publicReplayCounts counts ended cartridge runs and excludes Pool!
  const counts = await publicReplayCounts(legacyD1);
  assert.equal(counts.get("zork-mini-cart"), 2);
  assert.equal(counts.has("pool"), false);

  // 2. Pre-M2 DO `run_heads` migrates cleanly via createDoTables inside serveRuns!
  const doStorage = makeStorage();
  doStorage.db.exec(`CREATE TABLE run_heads (
    run_id TEXT PRIMARY KEY, app_id TEXT NOT NULL, app_version TEXT NOT NULL, build_sha256 TEXT NOT NULL,
    mode_root TEXT NOT NULL, world_id TEXT, cabinet_id TEXT, instance_id TEXT, seed TEXT NOT NULL,
    settings_hash TEXT NOT NULL, started_at INTEGER NOT NULL, ended_at INTEGER, status TEXT NOT NULL,
    last_mode TEXT NOT NULL, next_seq INTEGER NOT NULL, last_now_ms INTEGER, frame_count INTEGER NOT NULL,
    total_bytes INTEGER NOT NULL, updates INTEGER NOT NULL, ticks INTEGER NOT NULL, rounds INTEGER NOT NULL,
    offline INTEGER NOT NULL, next_tick_assisted INTEGER NOT NULL, settings_changed INTEGER NOT NULL,
    restarted INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0, public_graph INTEGER NOT NULL DEFAULT 1,
    private_archive INTEGER NOT NULL DEFAULT 1, trust TEXT NOT NULL DEFAULT 'self_reported',
    replayed INTEGER NOT NULL DEFAULT 0, score REAL, metric TEXT, final_state_hash TEXT,
    graph_action_id TEXT, header_json TEXT NOT NULL, updated_at INTEGER NOT NULL
  )`);
  const ownerId = actor(30).id;
  const fakeStore = { idFromName: (n) => ({ toString: () => n }) };
  const fakeState = { id: fakeStore.idFromName("player-runs-v1-" + ownerId), storage: doStorage };
  const startReq = new Request("https://runs.internal" + runsInternal, {
    method: "POST",
    headers: { "x-runs-owner": ownerId, "content-type": "application/json" },
    body: JSON.stringify({
      op: "start",
      headerBytes: 200,
      body: {
        format: "id.run/v1",
        runId: "run_cart_migrate_01",
        appId: "zork-mini-cart",
        modeRoot: "system",
        boardId: "min-moves",
        systemId: "zmachine",
        cartridgeSha256: "e".repeat(64),
      },
    }),
  });
  const startRes = await serveRuns(fakeState, { STORE: fakeStore }, startReq);
  assert.equal(startRes.status, 200);
  const startJson = await startRes.json();
  assert.equal(startJson.run.boardId, "min-moves");
  assert.equal(startJson.run.sortDirection, "asc");
  assert.equal(startJson.run.systemId, "zmachine");
  assert.equal(startJson.run.cartridgeSha256, "e".repeat(64));
  assert.equal(startJson.run.verificationTier, "self_reported");
});

test("oracle (build): src/public.ts bundles cleanly with esbuild using ensureRunsPublicD1", async () => {
  const result = await build({
    entryPoints: [resolve(here, "../src/public.ts")],
    format: "esm",
    bundle: true,
    write: false,
    external: ["cloudflare:*", "node:*"],
  });
  assert.equal(result.errors.length, 0);
  assert.equal(result.outputFiles.length, 1);
  assert.match(result.outputFiles[0].text, /ensureRunsPublicD1/);
});

test("oracle (M2 iter2 F1/F2/F3/F4/F5): record_match cryptographic attestation, watermarks, match-board gate, offline isolation & migration, and cohort/board caps", async () => {
  const storage = makeStorage();
  const d1 = makeD1();
  const { sign, verify } = await makeSigner();
  const issuer = "https://developing.today";
  const env = { GRAPH: d1, RUN_ISSUER: issuer, verifyRunReceipt: verify };
  const attacker = actor(40);
  const legit = actor(41);
  const cartSha = "b".repeat(64);

  const seedRun = async ({
    runId,
    player,
    appId = "vector-tank",
    boardId = "match:kda",
    settingsHash = "default",
    score = 10,
    startedAt = 1000,
    endedAt = 2000,
    updatedAt = 2000,
    combat = undefined,
    outcome = undefined,
    opponentElo = undefined,
    omitBoardId = false,
    omitVerificationTier = false,
  }) => {
    const proof = await makeSignedVmProof({
      sign,
      issuer,
      playerId: player.id,
      runId,
      appId,
      score,
      boardId,
      omitBoardId,
      verificationTier: "verified_replay",
      omitVerificationTier,
      systemId: "wasm4",
      cartridgeSha256: cartSha,
      abi: "id.vm-replay/v1",
      combat,
      outcome,
      opponentElo,
      settingsHash,
    });
    d1.db.prepare(`
      INSERT INTO runs_public(
        run_id, owner, app_id, app_version, build_sha256, mode_root, seed, settings_hash,
        started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
        offline, next_tick_assisted, settings_changed, restarted, trust, replayed,
        score, metric, final_state_hash, header_json, updated_at,
        board_id, sort_direction, metrics_json, verification_tier, system_id, cartridge_sha256
      ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
    `).run(
      runId, player.id, appId, "1", cartSha, "system", "0", settingsHash,
      startedAt, endedAt, "ended", 10, 512, 600, 1,
      0, 0, 0, 0, "verified", 1,
      score, "kda", "f".repeat(64), JSON.stringify({ format: "id.run/v1", runId, appId, scoreProof: proof }), updatedAt,
      boardId, "desc", null, "verified_replay", "wasm4", cartSha,
    );
  };

  // F1a: Cross-board verified `main` run attached to `match:kda` -> 400.
  await seedRun({ runId: "run_atk_main_01", player: attacker, boardId: "main", combat: { outcome: "win", kills: 5, deaths: 1, assists: 0 } });
  const crossBoard = await callLeague(storage, env, attacker, "scope=vector-tank&boardId=match:kda", {
    op: "record_match",
    boardId: "match:kda",
    outcome: "win",
    kills: 5,
    deaths: 1,
    runId: "run_atk_main_01",
  });
  assert.equal(crossBoard.status, 400);

  // F1b: Cross-cohort verified run (`easy`) attached to `default` -> 400.
  await seedRun({ runId: "run_atk_easy_01", player: attacker, boardId: "match:kda", settingsHash: "easy", combat: { outcome: "win", kills: 5, deaths: 1, assists: 0 } });
  const crossCohort = await callLeague(storage, env, attacker, "scope=vector-tank&boardId=match:kda", {
    op: "record_match",
    boardId: "match:kda",
    cohort: "default",
    outcome: "win",
    kills: 5,
    deaths: 1,
    runId: "run_atk_easy_01",
  });
  assert.equal(crossCohort.status, 400);

  // F1c: Score-only receipt (zero signed combat/outcome) fails closed to `self_reported` (never enters verified board).
  await seedRun({ runId: "run_atk_scoreonly_01", player: attacker, boardId: "match:kda", score: 1 });
  const scoreOnly = await callLeague(storage, env, attacker, "scope=vector-tank&boardId=match:kda", {
    op: "record_match",
    boardId: "match:kda",
    outcome: "win",
    kills: 999999,
    deaths: 0,
    assists: 999999,
    runId: "run_atk_scoreonly_01",
  });
  assert.equal(scoreOnly.status, 200);
  assert.equal(scoreOnly.body.matchStats.verificationTier, "self_reported");
  const verBoardEmpty = await callLeague(storage, env, null, "scope=vector-tank&boardId=match:kda");
  assert.deepEqual(verBoardEmpty.body.rows, []);

  // F1d: Tampered kills or outcome vs signed combat -> 400.
  await seedRun({ runId: "run_atk_tamper_01", player: attacker, boardId: "match:kda", combat: { outcome: "win", kills: 10, deaths: 1, assists: 2 } });
  const badKills = await callLeague(storage, env, attacker, "scope=vector-tank&boardId=match:kda", {
    op: "record_match",
    boardId: "match:kda",
    outcome: "win",
    kills: 999999,
    deaths: 1,
    assists: 2,
    runId: "run_atk_tamper_01",
  });
  assert.equal(badKills.status, 400);
  const badOutcome = await callLeague(storage, env, attacker, "scope=vector-tank&boardId=match:kda", {
    op: "record_match",
    boardId: "match:kda",
    outcome: "loss",
    kills: 10,
    deaths: 1,
    assists: 2,
    runId: "run_atk_tamper_01",
  });
  assert.equal(badOutcome.status, 400);

  // F1e: Unattested client `opponentElo: 4000` on verified match -> 400.
  await seedRun({ runId: "run_atk_oppelo_01", player: attacker, boardId: "match:elo", combat: { outcome: "win" } });
  const badOppElo = await callLeague(storage, env, attacker, "scope=vector-tank&boardId=match:elo", {
    op: "record_match",
    boardId: "match:elo",
    outcome: "win",
    opponentElo: 4000,
    runId: "run_atk_oppelo_01",
  });
  assert.equal(badOppElo.status, 400);

  // F2: Pre-withdrawal runId resurrection after withdraw + profile rejoin -> 403!
  await seedRun({ runId: "run_legit_wm_01", player: legit, boardId: "match:kda", startedAt: 1000, endedAt: 2000, updatedAt: 2000, combat: { outcome: "win", kills: 4, deaths: 1, assists: 0 } });
  const okBeforeWd = await callLeague(storage, env, legit, "scope=vector-tank&boardId=match:kda", {
    op: "record_match",
    boardId: "match:kda",
    outcome: "win",
    kills: 4,
    deaths: 1,
    runId: "run_legit_wm_01",
  });
  assert.equal(okBeforeWd.status, 200);
  assert.equal(okBeforeWd.body.matchStats.verificationTier, "verified_replay");
  const wdRes = await callLeague(storage, env, legit, "scope=vector-tank", { action: "withdraw" });
  assert.equal(wdRes.status, 200);
  const rejoinRes = await callLeague(storage, env, legit, "scope=vector-tank", { action: "profile", name: "Legit2", avatar: "fox" });
  assert.equal(rejoinRes.status, 200);
  const resurrect = await callLeague(storage, env, legit, "scope=vector-tank&boardId=match:kda", {
    op: "record_match",
    boardId: "match:kda",
    outcome: "win",
    kills: 4,
    deaths: 1,
    runId: "run_legit_wm_01",
  });
  assert.equal(resurrect.status, 403);

  // F3: Non-match boards rejected with 400 in record_match.
  assert.equal((await callLeague(storage, env, attacker, "scope=stunt-bike-trials&boardId=main", { op: "record_match", boardId: "main", outcome: "win" })).status, 400);
  assert.equal((await callLeague(storage, env, attacker, "scope=bricks&boardId=main", { op: "record_match", boardId: "main", outcome: "win" })).status, 400);

  // F4: offline: true isolated from online self_reported and routed to offlineMap on includeOffline=1.
  const offMatch = await callLeague(storage, env, legit, "scope=chess&boardId=match:elo", {
    op: "record_match",
    boardId: "match:elo",
    outcome: "win",
    offline: true,
  });
  assert.equal(offMatch.status, 200);
  assert.equal(offMatch.body.matchStats.offline, true);
  const onlineSelf = await callLeague(storage, env, null, "scope=chess&boardId=match:elo&trust=self_reported&includeOffline=0");
  assert.deepEqual(onlineSelf.body.rows, []);
  const withOff = await callLeague(storage, env, null, "scope=chess&boardId=match:elo&trust=offline&includeOffline=1");
  assert.equal(withOff.body.rows.length, 1);
  assert.equal(withOff.body.rows[0].playerId, legit.id);
  assert.equal(withOff.body.rows[0].offline, true);
  assert.equal(withOff.body.rows[0].trust, "offline");
  assert.equal(withOff.body.rows[0].badge, "offline *");
  assert.equal(withOff.body.rows[0].offlineMarker, "*");

  // F4 migration: pre-remediation league_match_stats (missing offline column) migrates cleanly & preserves rows.
  const preStorage = makeStorage();
  preStorage.db.exec(`CREATE TABLE league_match_stats(
    player_id TEXT NOT NULL, scope TEXT NOT NULL, board_id TEXT NOT NULL DEFAULT 'match:elo',
    cohort TEXT NOT NULL DEFAULT 'default', verification_tier TEXT NOT NULL DEFAULT 'self_reported',
    wins INTEGER NOT NULL DEFAULT 0, losses INTEGER NOT NULL DEFAULT 0, draws INTEGER NOT NULL DEFAULT 0,
    kills INTEGER NOT NULL DEFAULT 0, deaths INTEGER NOT NULL DEFAULT 0, assists INTEGER NOT NULL DEFAULT 0,
    elo REAL NOT NULL DEFAULT 1200, matches INTEGER NOT NULL DEFAULT 0, streak INTEGER NOT NULL DEFAULT 0,
    best_streak INTEGER NOT NULL DEFAULT 0, updated_at INTEGER NOT NULL,
    PRIMARY KEY(player_id, scope, board_id, cohort, verification_tier)
  )`);
  preStorage.db.prepare(
    "INSERT INTO league_match_stats VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
  ).run(legit.id, "chess", "match:elo", "default", "self_reported", 3, 1, 0, 0, 0, 0, 1240, 4, 2, 2, 1000);
  const migRead = await callLeague(preStorage, env, null, "scope=chess&boardId=match:elo&trust=self_reported");
  assert.equal(migRead.status, 200);
  assert.equal(migRead.body.rows.length, 1);
  assert.equal(migRead.body.rows[0].score, 1240);
  assert.equal(migRead.body.rows[0].offline, false);
  const migCols = preStorage.db.prepare("PRAGMA table_info(league_match_stats)").all().map((c) => c.name);
  assert.equal(migCols.includes("offline"), true);

  // F5: record_match cohort cap (32 -> 33rd returns 409) & ad-hoc board cap (64 -> 65th returns 409).
  const capStorage = makeStorage();
  const capUser = actor(42);
  for (let i = 0; i < 32; i++) {
    const r = await callLeague(capStorage, env, capUser, "scope=chess&boardId=match:elo", {
      op: "record_match",
      boardId: "match:elo",
      cohort: `c${i}`,
      outcome: "win",
    });
    assert.equal(r.status, 200, `cohort c${i} should succeed`);
  }
  const overCohort = await callLeague(capStorage, env, capUser, "scope=chess&boardId=match:elo", {
    op: "record_match",
    boardId: "match:elo",
    cohort: "c32",
    outcome: "win",
  });
  assert.equal(overCohort.status, 409);

  for (let i = 0; i < 64; i++) {
    const r = await callLeague(capStorage, env, capUser, `scope=bricks&boardId=custom-b${i}`, {
      op: "submit_self_reported",
      boardId: `custom-b${i}`,
      score: 100 + i,
    });
    assert.equal(r.status, 200, `custom-b${i} should succeed`);
  }
  const overBoard = await callLeague(capStorage, env, capUser, "scope=bricks&boardId=custom-b64", {
    op: "submit_self_reported",
    boardId: "custom-b64",
    score: 999,
  });
  assert.equal(overBoard.status, 409);
});

test("oracle (M2 iter2 F6/F7/F8/F9): trust=all+verificationTier filtering, officialProof cross-board & VM fallback, submit_self_reported bounds & custom direction lock", async () => {
  const storage = makeStorage();
  const d1 = makeD1();
  const { sign, verify } = await makeSigner();
  const issuer = "https://developing.today";
  const env = { GRAPH: d1, RUN_ISSUER: issuer, verifyRunReceipt: verify };
  const p1 = actor(50);
  const p2 = actor(51);
  const p3 = actor(52);
  const cartSha = "9".repeat(64);

  // Seed verified_replay run + self_reported entry on falling-nes.
  const replayProof = await makeSignedVmProof({
    sign,
    issuer,
    playerId: p1.id,
    runId: "run_f6_replay_01",
    appId: "falling-nes",
    score: 1500,
    boardId: "main",
    verificationTier: "verified_replay",
    systemId: "nes",
    cartridgeSha256: cartSha,
  });
  d1.db.prepare(`
    INSERT INTO runs_public(
      run_id, owner, app_id, app_version, build_sha256, mode_root, seed, settings_hash,
      started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
      offline, next_tick_assisted, settings_changed, restarted, trust, replayed,
      score, metric, final_state_hash, header_json, updated_at,
      board_id, sort_direction, metrics_json, verification_tier, system_id, cartridge_sha256
    ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
  `).run(
    "run_f6_replay_01", p1.id, "falling-nes", "1", cartSha, "system", "0", "default",
    1000, 2000, "ended", 10, 512, 600, 1,
    0, 0, 0, 0, "verified", 1,
    1500, "points", "f".repeat(64), JSON.stringify({ format: "id.run/v1", runId: "run_f6_replay_01", appId: "falling-nes", scoreProof: replayProof }), 2000,
    "main", "desc", null, "verified_replay", "nes", cartSha,
  );
  await callLeague(storage, env, p2, "scope=falling-nes", { op: "submit_self_reported", score: 9999 });

  // F6: trust=all + verificationTier=verified_tier / verified_replay / self_reported.
  const allVerTier = await callLeague(storage, env, null, "scope=falling-nes&trust=all&verificationTier=verified_tier");
  assert.equal(allVerTier.status, 200);
  assert.deepEqual(allVerTier.body.rows.map((r) => [r.playerId, r.verificationTier]), [[p1.id, "verified_replay"]]);
  assert.deepEqual(allVerTier.body.selfReportedRows, []);

  const allReplay = await callLeague(storage, env, null, "scope=falling-nes&trust=all&verificationTier=verified_replay");
  assert.equal(allReplay.status, 200);
  assert.deepEqual(allReplay.body.rows.map((r) => [r.playerId, r.verificationTier]), [[p1.id, "verified_replay"]]);
  assert.deepEqual(allReplay.body.selfReportedRows, []);

  const allSelf = await callLeague(storage, env, null, "scope=falling-nes&trust=all&verificationTier=self_reported");
  assert.equal(allSelf.status, 200);
  assert.deepEqual(allSelf.body.rows.map((r) => [r.playerId, r.verificationTier]), [[p2.id, "self_reported"]]);
  assert.equal(allSelf.body.selfReportedRows.length, 1);

  // F7a: officialProof rejects claims.boardId="level:1" with NULL/empty row.board_id.
  const lvlProof = await makeSignedVmProof({
    sign,
    issuer,
    playerId: p3.id,
    runId: "run_f7_nullboard_01",
    appId: "echo-spire",
    score: 5000,
    boardId: "level:1",
    systemId: "nes",
    cartridgeSha256: cartSha,
  });
  d1.db.prepare(`
    INSERT INTO runs_public(
      run_id, owner, app_id, app_version, build_sha256, mode_root, seed, settings_hash,
      started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
      offline, next_tick_assisted, settings_changed, restarted, trust, replayed,
      score, metric, final_state_hash, header_json, updated_at,
      board_id, sort_direction, metrics_json, verification_tier, system_id, cartridge_sha256
    ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
  `).run(
    "run_f7_nullboard_01", p3.id, "echo-spire", "1", cartSha, "system", "0", "default",
    1000, 2000, "ended", 10, 512, 600, 1,
    0, 0, 0, 0, "verified", 1,
    5000, "points", "f".repeat(64), JSON.stringify({ format: "id.run/v1", runId: "run_f7_nullboard_01", appId: "echo-spire", scoreProof: lvlProof }), 2000,
    null, "desc", null, "verified_replay", "nes", cartSha,
  );
  const echoMain = await callLeague(storage, env, null, "scope=echo-spire&boardId=main");
  assert.deepEqual(echoMain.body.rows, []);

  // F7b: officialProof rejects omitted claims.boardId ("main") projected onto D1 row.board_id="track:course-1:race".
  const omittedBoardProof = await makeSignedVmProof({
    sign,
    issuer,
    playerId: p3.id,
    runId: "run_f7_omitboard_01",
    appId: "stunt-bike-trials",
    score: 1,
    omitBoardId: true,
    systemId: "nes",
    cartridgeSha256: cartSha,
  });
  d1.db.prepare(`
    INSERT INTO runs_public(
      run_id, owner, app_id, app_version, build_sha256, mode_root, seed, settings_hash,
      started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
      offline, next_tick_assisted, settings_changed, restarted, trust, replayed,
      score, metric, final_state_hash, header_json, updated_at,
      board_id, sort_direction, metrics_json, verification_tier, system_id, cartridge_sha256
    ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
  `).run(
    "run_f7_omitboard_01", p3.id, "stunt-bike-trials", "1", cartSha, "system", "0", "default",
    1000, 2000, "ended", 10, 512, 600, 1,
    0, 0, 0, 0, "verified", 1,
    1, "timeMs", "f".repeat(64), JSON.stringify({ format: "id.run/v1", runId: "run_f7_omitboard_01", appId: "stunt-bike-trials", scoreProof: omittedBoardProof }), 2000,
    "track:course-1:race", "asc", null, "verified_replay", "nes", cartSha,
  );
  const trialsRace = await callLeague(storage, env, null, "scope=stunt-bike-trials&boardId=track:course-1:race");
  assert.deepEqual(trialsRace.body.rows, []);

  // F7c: VM receipt omitting verificationTier classifies as verified_replay (not verified_roc).
  const vmDefaultTierProof = await makeSignedVmProof({
    sign,
    issuer,
    playerId: p3.id,
    runId: "run_f7_vmtier_01",
    appId: "zmachine/zork1",
    score: 350,
    boardId: "main",
    omitVerificationTier: true,
    systemId: "zmachine",
    cartridgeSha256: cartSha,
  });
  d1.db.prepare(`
    INSERT INTO runs_public(
      run_id, owner, app_id, app_version, build_sha256, mode_root, seed, settings_hash,
      started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
      offline, next_tick_assisted, settings_changed, restarted, trust, replayed,
      score, metric, final_state_hash, header_json, updated_at,
      board_id, sort_direction, metrics_json, verification_tier, system_id, cartridge_sha256
    ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
  `).run(
    "run_f7_vmtier_01", p3.id, "zmachine/zork1", "1", cartSha, "system", "0", "default",
    1000, 2000, "ended", 10, 512, 600, 1,
    0, 0, 0, 0, "verified", 1,
    350, "points", "f".repeat(64), JSON.stringify({ format: "id.run/v1", runId: "run_f7_vmtier_01", appId: "zmachine/zork1", scoreProof: vmDefaultTierProof }), 2000,
    "main", "desc", null, null, "zmachine", cartSha,
  );
  const zorkBoard = await callLeague(storage, env, null, "scope=zmachine%2Fzork1&boardId=main");
  assert.equal(zorkBoard.status, 200);
  assert.deepEqual(zorkBoard.body.rows.map((r) => [r.playerId, r.score, r.verificationTier]), [[p3.id, 350, "verified_replay"]]);

  // F8a: submit_self_reported enforces primaryMetric min/max on direct score.
  assert.equal((await callLeague(storage, env, p1, "scope=lantern-karts&boardId=track:circuit-1:lap", {
    op: "submit_self_reported",
    boardId: "track:circuit-1:lap",
    score: 0,
  })).status, 400);
  assert.equal((await callLeague(storage, env, p1, "scope=marble-roll&boardId=completion", {
    op: "submit_self_reported",
    boardId: "completion",
    score: 999999,
  })).status, 400);

  // F8b: established custom board sortDirection cannot be flipped by subsequent writes.
  const firstCustom = await callLeague(storage, env, p1, "scope=bricks&boardId=custom-speed", {
    op: "submit_self_reported",
    boardId: "custom-speed",
    sortDirection: "asc",
    score: 1200,
  });
  assert.equal(firstCustom.status, 200);
  const flipCustom = await callLeague(storage, env, p2, "scope=bricks&boardId=custom-speed", {
    op: "submit_self_reported",
    boardId: "custom-speed",
    sortDirection: "desc",
    score: 5000,
  });
  assert.equal(flipCustom.status, 400);

  // F9 + M6 T5-B1 HTTP integration: negative/string canonical combat/count extra metrics fail closed with HTTP 400 (never 503).
  const negExtra = await callLeague(storage, env, p1, "scope=bricks", {
    op: "submit_self_reported",
    score: 10,
    metrics: { wins: -1, losses: 1 },
  });
  assert.equal(negExtra.status, 400);
  const strExtra = await callLeague(storage, env, p1, "scope=stunt-bike-trials", {
    op: "submit_self_reported",
    score: 40000,
    metrics: { kills: "ten", deaths: 1 },
  });
  assert.equal(strExtra.status, 400);
});

test("oracle (M2 iter2 C3/C4/H1/H4): runs.mjs mark_verified proof/Pool guards, summarizeRow fail-closed tier, slash VM scopes E2E, and slash Pool exclusion", async () => {
  const storage = makeStorage();
  const d1 = makeD1();
  const owner = actor(60);
  const doStorage = makeStorage();
  const doInstances = new Map();
  const fakeStore = {
    idFromName: (name) => ({ toString: () => name }),
    get: (id) => ({
      fetch: async (url, init) => {
        const key = id.toString();
        if (!doInstances.has(key)) doInstances.set(key, { id, storage: makeStorage() });
        const st = doInstances.get(key);
        return serveRuns(st, { STORE: fakeStore, GRAPH: d1 }, new Request(url, init));
      },
    }),
  };
  const env = { STORE: fakeStore, GRAPH: d1 };

  // Helper to start & end a run directly in DO.
  const startAndEndDo = async (state, runId, appId) => {
    const postDo = (body) =>
      serveRuns(state, env, new Request("https://runs.internal" + runsInternal, {
        method: "POST",
        headers: { "x-runs-owner": owner.id, "content-type": "application/json" },
        body: JSON.stringify(body),
      }));
    const sRes = await postDo({ op: "start", headerBytes: 180, body: { format: "id.run/v1", runId, appId, modeRoot: "system", startedAt: 1000 } });
    assert.equal(sRes.status, 200);
    const eRes = await postDo({
      op: "frames",
      runId,
      body: {
        frames: [
          { seq: 1, kind: "start", dtMs: 0, nowMs: 1000 },
          { seq: 2, kind: "end", dtMs: 1000, nowMs: 2000 },
        ],
      },
    });
    assert.equal(eRes.status, 200);
    const attRow = state.storage.db.prepare("SELECT generation FROM run_attestations WHERE run_id=?").get(runId);
    return { postDo, state, generation: attRow?.generation ?? null };
  };

  // C3a: mark_verified with empty proof: {} -> fails closed to self_reported, null score/metrics/proof_json.
  const st1 = { id: fakeStore.idFromName("player-runs-v1-" + owner.id), storage: doStorage };
  const { postDo, generation: genEmpty } = await startAndEndDo(st1, "run_c3_empty_01", "falling-nes");
  const mvEmpty = await postDo({
    op: "mark_verified",
    runId: "run_c3_empty_01",
    generation: genEmpty,
    proof: {},
    trust: "verified",
    replayed: true,
    verificationTier: "verified_replay",
    score: 5000,
    metric: "points",
    metrics: { score: 5000 },
  });
  assert.equal(mvEmpty.status, 200);
  const mvEmptyJson = await mvEmpty.json();
  assert.equal(mvEmptyJson.run.verificationTier, "self_reported");
  assert.equal(mvEmptyJson.run.score, null);
  assert.equal(mvEmptyJson.run.metrics, undefined);
  assert.equal(mvEmptyJson.row.proof_json, null);

  // C3b: mark_verified on Pool AND slash-scoped Pool (`nes/pool`) blocks verified tier, trust, score, and proof_json.
  for (const [runId, poolId] of [["run_c3_pool_01", "pool"], ["run_c3_nespool_01", "nes/pool"]]) {
    const { generation: genPool } = await startAndEndDo(st1, runId, poolId);
    const mvPool = await postDo({
      op: "mark_verified",
      runId,
      generation: genPool,
      proof: { receipt: { resultId: "abc", signature: { algorithm: "Ed25519", keyId: "k1", signature: "sig" } } },
      trust: "verified",
      replayed: true,
      verificationTier: "verified_replay",
      score: 500,
      metric: "points",
    });
    assert.equal(mvPool.status, 200);
    const mvPoolJson = await mvPool.json();
    assert.equal(mvPoolJson.run.verificationTier, "self_reported", `${poolId} tier`);
    assert.equal(mvPoolJson.run.trust, "self_reported", `${poolId} trust`);
    assert.equal(mvPoolJson.run.score, null, `${poolId} score`);
    assert.equal(mvPoolJson.row.proof_json, null, `${poolId} proof_json`);
  }

  // C4: tampered unsigned D1 runs_public row (proof_json = null, verification_tier = "verified_replay") fails closed in GET /try/runs.
  d1.db.prepare(`
    INSERT INTO runs_public(
      run_id, owner, app_id, app_version, build_sha256, mode_root, seed, settings_hash,
      started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
      offline, next_tick_assisted, settings_changed, restarted, trust, replayed,
      score, metric, final_state_hash, header_json, updated_at,
      board_id, sort_direction, metrics_json, verification_tier
    ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
  `).run(
    "run_c4_unsigned_01", owner.id, "vector-tank", "1", "a".repeat(64), "system", "0", "default",
    1000, 2000, "ended", 10, 200, 60, 1,
    0, 0, 0, 0, "verified", 1,
    9999, "points", "f".repeat(64), JSON.stringify({ format: "id.run/v1", runId: "run_c4_unsigned_01", appId: "vector-tank" }), 2000,
    "main", "desc", JSON.stringify({ score: 9999 }), "verified_replay",
  );
  const runsListRes = await routeRuns(new Request(origin + "/try/runs?appId=vector-tank"), env, null);
  assert.equal(runsListRes.status, 200);
  const runsListJson = await runsListRes.json();
  assert.equal(runsListJson.items.length, 1);
  assert.equal(runsListJson.items[0].verificationTier, "self_reported");
  assert.equal(runsListJson.items[0].score, null);
  assert.equal(runsListJson.items[0].metrics, undefined);

  // H1: Real slash-scoped VM cartridge (`zmachine/zork1`) works E2E across league & runs; invalid slash scopes -> 400.
  const zorkGet = await callLeague(storage, env, null, "scope=zmachine%2Fzork1");
  assert.equal(zorkGet.status, 200);
  assert.ok(zorkGet.body.boards.some((b) => b.boardId === "min-moves"));
  const zorkPost = await callLeague(storage, env, owner, "scope=zmachine%2Fzork1&boardId=min-moves", {
    op: "submit_self_reported",
    boardId: "min-moves",
    metrics: { moves: 185, score: 350 },
  });
  assert.equal(zorkPost.status, 200);
  assert.deepEqual(zorkPost.body.selfReportedRows, []);
  const zorkOptIn = await callLeague(storage, env, null, "scope=zmachine%2Fzork1&boardId=min-moves&includeSelfReported=1");
  assert.equal(zorkOptIn.body.selfReportedRows.length, 1);
  assert.equal(zorkOptIn.body.selfReportedRows[0].score, 185);

  const zorkStartRes = await routeRuns(
    new Request(origin + "/try/runs/start", {
      method: "POST",
      headers: { origin, "content-type": "application/json", "content-length": "120" },
      body: JSON.stringify({ format: "id.run/v1", runId: "run_h1_zork_01", appId: "zmachine/zork1", modeRoot: "system" }),
    }),
    env,
    owner,
    () => true,
  );
  assert.equal(zorkStartRes.status, 200);
  const zorkRunsRes = await routeRuns(new Request(origin + "/try/runs?appId=zmachine%2Fzork1"), env, null);
  assert.equal(zorkRunsRes.status, 200);

  for (const badScope of ["foo/bar", "../etc"]) {
    assert.equal((await callLeague(storage, env, null, "scope=" + encodeURIComponent(badScope))).status, 400);
    const badRunsGet = await routeRuns(new Request(origin + "/try/runs?appId=" + encodeURIComponent(badScope)), env, null);
    assert.equal(badRunsGet.status, 400);
  }

  // H4: Slash-scoped Pool (`nes/pool`, `zmachine/super-backroom-pool`) disabled everywhere.
  const nesPoolGet = await callLeague(storage, env, null, "scope=nes%2Fpool");
  assert.equal(nesPoolGet.status, 200);
  assert.equal(nesPoolGet.body.disabled, true);
  assert.equal(nesPoolGet.body.reason, "pool_has_no_score");
  assert.deepEqual(nesPoolGet.body.rows, []);

  const zmPoolPost = await callLeague(storage, env, owner, "scope=zmachine%2Fsuper-backroom-pool", {
    op: "submit_self_reported",
    score: 10,
  });
  assert.equal(zmPoolPost.status, 403);
  assert.equal(zmPoolPost.body.disabled, true);

  const nesPoolStart = await routeRuns(
    new Request(origin + "/try/runs/start", {
      method: "POST",
      headers: { origin, "content-type": "application/json", "content-length": "110" },
      body: JSON.stringify({ format: "id.run/v1", runId: "run_h4_nespool_01", appId: "nes/pool", modeRoot: "system" }),
    }),
    env,
    owner,
    () => true,
  );
  assert.equal(nesPoolStart.status, 200);
  const nesPoolStartJson = await nesPoolStart.json();
  assert.equal(nesPoolStartJson.leaderboard?.disabled, true);
  assert.equal(nesPoolStartJson.leaderboard?.reason, "pool_has_no_score");
  assert.equal(nesPoolStartJson.run?.leaderboard?.disabled, true);
  assert.equal(d1.db.prepare("SELECT count(*) AS n FROM runs_public WHERE run_id=?").get("run_h4_nespool_01").n, 0);

  d1.db.prepare(`
    INSERT INTO runs_public(
      run_id, owner, app_id, app_version, build_sha256, mode_root, seed, settings_hash,
      started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
      offline, next_tick_assisted, settings_changed, restarted, trust, replayed,
      score, metric, header_json, updated_at, board_id, sort_direction
    ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
  `).run(
    "run_h4_d1pool_01", owner.id, "nes/pool", "1", "a".repeat(64), "system", "0", "default",
    100, 200, "ended", 5, 100, 10, 1, 0, 0, 0, 0, "verified", 1,
    100, "points", "{}", 200, "main", "desc",
  );
  assert.deepEqual(
    await queryRunsPublicRank(d1, { appId: "nes/pool", boardId: "main", score: 100, direction: "desc" }),
    { rank: null, totalPlayers: 0 },
  );
  const counts = await publicReplayCounts(d1);
  assert.equal(counts.has("nes/pool"), false);
});

test("oracle (M2 iter3): verified record_match rejects unattested opponentId, accepts attested opponentId, action:score enforces primaryMetric bounds on non-legacy writes, and checkBoardCap ignores static boards", async () => {
  const storage = makeStorage();
  const d1 = makeD1();
  const { sign, verify } = await makeSigner();
  const issuer = "https://developing.today";
  const env = { GRAPH: d1, RUN_ISSUER: issuer, verifyRunReceipt: verify };
  const champ = actor(70);
  const attacker = actor(71);
  const bystander = actor(72);
  const honest = actor(73);
  const cartSha = "e".repeat(64);

  const seedMatchRun = async ({ runId, player, scope = "chess", boardId = "match:elo", outcome, combat, opponentId, opponentElo }) => {
    const proof = await makeSignedVmProof({
      sign,
      issuer,
      playerId: player.id,
      runId,
      appId: scope,
      score: 1,
      boardId,
      verificationTier: "verified_replay",
      systemId: "nes",
      cartridgeSha256: cartSha,
      ...(outcome !== undefined ? { outcome } : {}),
      ...(combat !== undefined ? { combat } : {}),
      ...(opponentId !== undefined ? { opponentId } : {}),
      ...(opponentElo !== undefined ? { opponentElo } : {}),
    });
    d1.db.prepare(`
      INSERT INTO runs_public(
        run_id, owner, app_id, app_version, build_sha256, mode_root, seed, settings_hash,
        started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
        offline, next_tick_assisted, settings_changed, restarted, trust, replayed,
        score, metric, final_state_hash, header_json, updated_at,
        board_id, sort_direction, metrics_json, verification_tier, system_id, cartridge_sha256
      ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
    `).run(
      runId, player.id, scope, "1", cartSha, "system", "0", "default",
      1000, 2000, "ended", 10, 256, 600, 1,
      0, 0, 0, 0, "verified", 1,
      1, "elo", "f".repeat(64), JSON.stringify({ format: "id.run/v1", runId, appId: scope, scoreProof: proof }), 2000,
      boardId, "desc", null, "verified_replay", "nes", cartSha,
    );
  };

  // Initialize tables and seed a high-Elo verified player `champ` (Elo 2400) on chess/match:elo.
  const initBoard = await callLeague(storage, env, null, "scope=chess&boardId=match:elo");
  assert.equal(initBoard.status, 200);
  storage.db.prepare("INSERT OR IGNORE INTO league_players VALUES(?,?,?)").run(champ.id, "Champ", "fox");
  storage.db.prepare(
    `INSERT INTO league_match_stats(
       player_id, scope, board_id, cohort, verification_tier, offline,
       wins, losses, draws, kills, deaths, assists, elo, matches, streak, best_streak, updated_at
     ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)`,
  ).run(champ.id, "chess", "match:elo", "default", "verified_replay", 0, 50, 0, 0, 0, 0, 0, 2400, 50, 50, 50, 2000);

  // 1a. Verified match with signed { outcome: "win" } (no opponentId/opponentElo) + client opponentId -> 400!
  await seedMatchRun({ runId: "run_iter3_unatt_win_01", player: attacker, outcome: "win" });
  const unattWin = await callLeague(storage, env, attacker, "scope=chess&boardId=match:elo", {
    op: "record_match",
    boardId: "match:elo",
    outcome: "win",
    opponentId: champ.id,
    runId: "run_iter3_unatt_win_01",
  });
  assert.equal(unattWin.status, 400);
  assert.equal(unattWin.body.error, "Verified match cannot use unattested opponentId.");

  // 1b. Verified match with signed { outcome: "loss" } (no opponentId/opponentElo) + client opponentId -> 400!
  await seedMatchRun({ runId: "run_iter3_unatt_loss_01", player: attacker, outcome: "loss" });
  const unattLoss = await callLeague(storage, env, attacker, "scope=chess&boardId=match:elo", {
    op: "record_match",
    boardId: "match:elo",
    outcome: "loss",
    opponentId: champ.id,
    runId: "run_iter3_unatt_loss_01",
  });
  assert.equal(unattLoss.status, 400);
  assert.equal(unattLoss.body.error, "Verified match cannot use unattested opponentId.");

  // 1c. Verified match with signed { outcome: "win", opponentId: champ.id }:
  //     - Conflicting client opponentId -> 400.
  await seedMatchRun({ runId: "run_iter3_att_opp_01", player: honest, outcome: "win", opponentId: champ.id });
  const mismatchOpp = await callLeague(storage, env, honest, "scope=chess&boardId=match:elo", {
    op: "record_match",
    boardId: "match:elo",
    outcome: "win",
    opponentId: bystander.id,
    runId: "run_iter3_att_opp_01",
  });
  assert.equal(mismatchOpp.status, 400);
  assert.equal(mismatchOpp.body.error, "Submitted opponentId does not match signed receipt.");

  //     - Omitting client opponentId auto-populates attested opponentId and uses champ's verified Elo (2400 -> ~+31.97).
  const autoOpp = await callLeague(storage, env, honest, "scope=chess&boardId=match:elo", {
    op: "record_match",
    boardId: "match:elo",
    outcome: "win",
    runId: "run_iter3_att_opp_01",
  });
  assert.equal(autoOpp.status, 200);
  assert.equal(autoOpp.body.matchStats.verificationTier, "verified_replay");
  assert.ok(autoOpp.body.matchStats.eloDelta > 30, `expected verified Elo gain against 2400 champ > 30, got ${autoOpp.body.matchStats.eloDelta}`);

  //     - Matching client opponentId succeeds (200) and uses champ's verified Elo.
  await seedMatchRun({ runId: "run_iter3_att_opp_02", player: attacker, outcome: "win", opponentId: champ.id });
  const matchedOpp = await callLeague(storage, env, attacker, "scope=chess&boardId=match:elo", {
    op: "record_match",
    boardId: "match:elo",
    outcome: "win",
    opponentId: champ.id,
    runId: "run_iter3_att_opp_02",
  });
  assert.equal(matchedOpp.status, 200);
  assert.equal(matchedOpp.body.matchStats.verificationTier, "verified_replay");
  assert.ok(matchedOpp.body.matchStats.eloDelta > 30);

  // 1d. Self-reported match without runId continues to support client opponentId cleanly.
  storage.db.prepare("INSERT OR IGNORE INTO league_players VALUES(?,?,?)").run(bystander.id, "SelfChamp", "fox");
  storage.db.prepare(
    `INSERT INTO league_match_stats(
       player_id, scope, board_id, cohort, verification_tier, offline,
       wins, losses, draws, kills, deaths, assists, elo, matches, streak, best_streak, updated_at
     ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)`,
  ).run(bystander.id, "chess", "match:elo", "default", "self_reported", 0, 20, 0, 0, 0, 0, 0, 2000, 20, 20, 20, 2000);
  const selfOpp = await callLeague(storage, env, attacker, "scope=chess&boardId=match:elo", {
    op: "record_match",
    boardId: "match:elo",
    outcome: "win",
    opponentId: bystander.id,
  });
  assert.equal(selfOpp.status, 200);
  assert.equal(selfOpp.body.matchStats.verificationTier, "self_reported");
  assert.ok(selfOpp.body.matchStats.eloDelta > 28);

  // 2. action: "score" enforces primaryMetric.min/max on ALL !useLegacyEntries writes (multi-board, completion, ASC).
  const prof = await callLeague(storage, env, attacker, "scope=lantern-karts", {
    action: "profile",
    name: "SpeedCheater",
    avatar: "fox",
  });
  assert.equal(prof.status, 200);
  const kartZero = await callLeague(storage, env, attacker, "scope=lantern-karts&boardId=track:circuit-1:lap", {
    action: "score",
    boardId: "track:circuit-1:lap",
    score: 0,
  });
  assert.equal(kartZero.status, 400);
  assert.equal(kartZero.body.error, "Score below board minimum.");

  const marbleOver = await callLeague(storage, env, attacker, "scope=marble-roll&boardId=completion", {
    action: "score",
    boardId: "completion",
    score: 999999,
  });
  assert.equal(marbleOver.status, 400);
  assert.equal(marbleOver.body.error, "Score exceeds board maximum.");

  const trialsZero = await callLeague(storage, env, attacker, "scope=stunt-bike-trials", {
    action: "score",
    score: 0,
  });
  assert.equal(trialsZero.status, 400);
  assert.equal(trialsZero.body.error, "Score below board minimum.");

  // Legacy action: "score" on main DESC board (useLegacyEntries === true) stays 100% compatible.
  const legacyBricks = await callLeague(storage, env, attacker, "scope=bricks", {
    action: "score",
    score: 1200,
  });
  assert.equal(legacyBricks.status, 200);

  // 3. checkBoardCap order independence: submitting built-in static boards on echo-spire first
  //    does NOT consume any of the 64 ad-hoc custom board slots; 65th custom board returns 409.
  const capStorage = makeStorage();
  const capPlayer = actor(74);
  for (const staticBoard of ["any_percent", "level:1", "level:2", "level:3", "level:4", "level:5", "level:6", "level:7", "level:8", "level:9", "level:10", "level:11", "level:12"]) {
    const r = await callLeague(capStorage, env, capPlayer, `scope=echo-spire&boardId=${encodeURIComponent(staticBoard)}`, {
      op: "submit_self_reported",
      boardId: staticBoard,
      score: 5000,
    });
    assert.equal(r.status, 200, `static board ${staticBoard} should succeed`);
  }
  for (let i = 0; i < 64; i++) {
    const r = await callLeague(capStorage, env, capPlayer, `scope=echo-spire&boardId=custom-${i}`, {
      op: "submit_self_reported",
      boardId: `custom-${i}`,
      score: 100 + i,
    });
    assert.equal(r.status, 200, `ad-hoc custom-${i} should succeed after static boards`);
  }
  const custom65 = await callLeague(capStorage, env, capPlayer, "scope=echo-spire&boardId=custom-64", {
    op: "submit_self_reported",
    boardId: "custom-64",
    score: 999,
  });
  assert.equal(custom65.status, 409);
});


