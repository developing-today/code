// Public leaderboard read cost as a board grows (#27997).
// node scripts/measure-league.mjs [rows=2000,20000] [samples=200]
// Fills one bricks cohort in an in-memory runs_public table with verified
// rows that carry fixture receipts, then times cold reads (cache cleared) and
// warm reads (board cache hit), and splits a cold read into its SQL query,
// receipt checks and JSON serialization.
import { DatabaseSync } from "node:sqlite";
import { canonicalRunJson, sha256HexSync } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { invalidateLeagueCache, leagueResponse } from "../src/league.mjs";
import { runsPublicSchemaSql } from "../src/runs.mjs";
import { catalogDb } from "../test/catalog-db.mjs";

const sizes = (process.argv[2] || "2000,20000").split(",").map(Number);
const samples = Number(process.argv[3] || 200);
const origin = "https://id.test";
const release = { buildSha256: "a".repeat(64), validatorSha256: "a".repeat(64) };
const actor = i => "u-" + i.toString(16).padStart(64, "0");
const quantile = (xs, q) => [...xs].sort((a, b) => a - b)[Math.min(xs.length - 1, Math.ceil(q * xs.length) - 1)];
const stats = xs => Object.fromEntries([["p50", 0.5], ["p95", 0.95], ["p99", 0.99]].map(([k, q]) => [k, +quantile(xs, q).toFixed(3)]));

for (const rows of sizes) {
  const db = new DatabaseSync(":memory:");
  for (const stmt of runsPublicSchemaSql) db.exec(stmt);
  let sqlMs = 0, sqlCalls = 0, verifyCalls = 0;
  const env = {
    RUN_ISSUER: origin,
    RUN_VALIDATORS: new Proxy({}, { get: () => release }),
    verifyRunReceipt: async (_, signature) => (verifyCalls++, signature === "fixture"),
    GRAPH: {
      prepare(sql) {
        const make = args => ({
          async all() {
            const start = performance.now();
            const results = db.prepare(sql).all(...args);
            sqlMs += performance.now() - start;
            sqlCalls++;
            return { results };
          },
        });
        return { bind: (...args) => make(args), all: () => make([]).all() };
      },
    },
  };
  const insert = db.prepare(`INSERT INTO runs_public(run_id, owner, app_id, app_version, build_sha256, mode_root,
    seed, settings_hash, started_at, ended_at, status, frame_count, total_bytes, ticks, rounds, offline,
    next_tick_assisted, settings_changed, restarted, trust, replayed, score, metric, final_state_hash, header_json, updated_at)
    VALUES (?, ?, 'bricks', '1.0.0', ?, 'standard', '1', ?, 1000, 2000, 'ended', 10, 512, 10, 1, 0, 0, 0, 0,
    'verified', 1, ?, 'points', ?, ?, ?)`);
  const cohort = "f".repeat(64);
  db.exec("BEGIN");
  for (let i = 1; i <= rows; i++) {
    const run = { run_id: `run_bench_${i}`, owner: actor(100 + i), score: (i * 37) % 10000 };
    const claims = {
      format: "id.run.receipt/v1", issuer: origin, mode: "replay", appId: "bricks", playerId: run.owner,
      runId: run.run_id, score: run.score, settingsHash: cohort, finalStateHash: "c".repeat(64), ...release,
    };
    const receipt = { ...claims, resultId: sha256HexSync(canonicalRunJson(claims)), signature: "fixture" };
    insert.run(run.run_id, run.owner, release.buildSha256, cohort, run.score, "c".repeat(64),
      JSON.stringify({ scoreProof: { receipt } }), 5000 + i);
  }
  db.exec("COMMIT");
  const storage = catalogDb();
  const ask = async () => {
    const res = await leagueResponse(new Request(`${origin}/try/league/api?scope=bricks&cohort=${cohort}`), storage, null, () => true, env);
    const text = await res.text();
    if (res.status !== 200) throw Error(text);
    return text;
  };
  await ask();
  const cold = [], warm = [], sql = [], verify = [];
  let bytes = 0;
  for (let k = 0; k < samples; k++) {
    invalidateLeagueCache(storage);
    sqlMs = 0; verifyCalls = 0;
    const start = performance.now();
    bytes = (await ask()).length;
    cold.push(performance.now() - start);
    sql.push(sqlMs);
    verify.push(verifyCalls);
  }
  for (let k = 0; k < samples; k++) {
    const start = performance.now();
    await ask();
    warm.push(performance.now() - start);
  }
  const plan = db.prepare(`EXPLAIN QUERY PLAN SELECT run_id FROM runs_public
    WHERE app_id='bricks' AND status='ended' AND score IS NOT NULL AND settings_hash=?
    AND (offline=0 OR (offline=1 AND trust='verified' AND replayed=1)) ORDER BY score DESC, updated_at ASC`).all(cohort);
  console.log(JSON.stringify({
    rows, samples, coldMs: stats(cold), warmMs: stats(warm), sqlMs: stats(sql),
    receiptChecksPerRead: quantile(verify, 0.5), responseBytes: bytes,
    plan: plan.map(p => p.detail),
  }));
  storage.close();
  db.close();
}
