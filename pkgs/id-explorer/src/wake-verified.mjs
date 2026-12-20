// Wake Rush replays are local to the issuer. Only a reference from a current
// best, fastest or recent result retains a file. No graph or R2 publication.
import { canonicalRunJson, sha256HexSync } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { verifyReplay, maxReplayBytes } from "../reach/surf-replay.mjs";
import { controls, orders, better } from "./wake-league.mjs";

export const replayBodyLimit = maxReplayBytes + 1024;
const hash = data => sha256HexSync(canonicalRunJson(data));
const abi = "wake-rush/60hz-wr1/v1";
const digest = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);

export function initializeVerifiedWake(query) {
  query(`CREATE TABLE IF NOT EXISTS wake_proofs(
    artifact TEXT PRIMARY KEY, id TEXT NOT NULL, evidence TEXT NOT NULL, issuer TEXT NOT NULL,
    receipt TEXT NOT NULL, file TEXT NOT NULL, bytes INTEGER NOT NULL)`);
  query("CREATE INDEX IF NOT EXISTS wake_proofs_owner ON wake_proofs(id)");
  query(`CREATE TABLE IF NOT EXISTS wake_verified(
    id TEXT NOT NULL, rules TEXT NOT NULL, build TEXT NOT NULL, difficulty INTEGER NOT NULL,
    stage INTEGER NOT NULL, lap INTEGER NOT NULL, category TEXT NOT NULL, bucket TEXT NOT NULL,
    control TEXT NOT NULL, score INTEGER NOT NULL, frames INTEGER NOT NULL, posted INTEGER NOT NULL,
    artifact TEXT NOT NULL,
    PRIMARY KEY(id,rules,build,difficulty,stage,lap,category,bucket))`);
  for (const [key, order] of Object.entries(orders)) {
    query(`CREATE INDEX IF NOT EXISTS wake_checked_${key} ON wake_verified(
      rules,build,difficulty,stage,lap,category,bucket,${order},id)`);
  }
  query("CREATE TABLE IF NOT EXISTS wake_budget(id TEXT PRIMARY KEY, minute INTEGER NOT NULL, attempts INTEGER NOT NULL)");
}

function budget(query, viewer, now, check) {
  // Charge failed simulations too. The shared Launchpad limit still applies.
  const minute = Math.floor(now / 60000);
  query("DELETE FROM wake_budget WHERE minute<?", minute);
  const [{ total, used }] = query(`SELECT SUM(attempts) AS total,
    SUM(CASE WHEN id=? THEN attempts ELSE 0 END) AS used FROM wake_budget`, viewer);
  check(total < 60 && used < 6, "Replay limit reached. Try again in a minute.", 429);
  query("INSERT INTO wake_budget VALUES(?,?,1) ON CONFLICT(id) DO UPDATE SET attempts=attempts+1", viewer, minute);
}

function releaseFor(env, origin, check) {
  const release = env?.WAKE_VALIDATOR;
  check(env?.RUN_ISSUER === origin && release?.module && digest(release.buildSha256) &&
    /^[a-f0-9]{40}$/.test(release.revision), "Wake Rush verification unavailable.", 503);
  return release;
}

function eligible(query, viewer, blocked, check, runId, artifact) {
  check(query("SELECT 1 FROM league_players WHERE id=?", viewer).length,
    "Publish a League name before posting a result.", 409);
  check(!blocked(viewer, runId) && !blocked(viewer, artifact), "Replay unavailable.", 403);
  return query("SELECT withdrawn_at FROM league_optout_watermarks WHERE id=?", viewer)[0]?.withdrawn_at;
}

export async function submitVerifiedWake(storage, query, viewer, board, message, env, origin, moderation, check) {
  const { file, control, consent } = message;
  check(consent === true && Object.keys(message).every(k => ["action","file","control","consent"].includes(k)) &&
    controls.includes(control) && (board.control === "all" || board.control === control),
    "Share only a Wake Rush replay and control with explicit consent.");
  const release = releaseFor(env, origin, check);
  check(typeof env.signRunReceipt === "function", "Wake Rush issuer unavailable.", 503);
  check(file?.build === release.buildSha256 && file.rules === abi, "Unsupported Wake Rush build or rules.", 422);
  const { difficulty, stage, lap } = board;
  check(file.level === difficulty && Array.isArray(file.bays) && file.bays.length === lap * 3 + (stage || 3),
    "Replay does not match this board.", 422);
  const watermark = eligible(query, viewer, moderation(), check);
  const receivedAt = Date.now();
  budget(query, viewer, receivedAt, check);
  // Only installed code, initialized from scratch. verifyReplay bounds the
  // expansion to at most 12 x 3240 ticks before the first physics step.
  const game = await WebWasmApp.fromModule(release.module, 0n, release);
  let result;
  try { result = verifyReplay(game, file); }
  catch { check(false, "Invalid or divergent Wake Rush replay.", 422); }
  check(result.level === difficulty && result.lap === lap &&
    (stage ? result.stage === stage && ["upgrade","won"].includes(result.status) : result.status === "won"),
    "Finish this bay or voyage before sharing.", 422);
  const score = stage ? result.stageScore : result.score;
  const frames = stage ? result.stageFrames : result.frames;
  const settings = { difficulty, stage, lap, control };
  const text = JSON.stringify(file);
  const bytes = new TextEncoder().encode(text).byteLength;
  check(bytes <= maxReplayBytes, "Replay too large.", 413);
  const runId = hash(file);
  const claims = {
    format: "id.run.receipt/v1", appId: "wake-rush", mode: "replay", issuer: origin, playerId: viewer,
    runId, receivedAt, revision: release.revision, abi, buildSha256: release.buildSha256,
    validatorSha256: release.buildSha256, seed: file.seed, settings, settingsHash: hash(settings),
    metric: "points", score, frames, elapsedMs: Math.round(frames * 1000 / 60),
    evidenceSha256: runId, finalStateHash: sha256HexSync(file.end),
  };
  const artifact = hash(claims);
  const signed = { ...claims, resultId: artifact };
  const signature = await env.signRunReceipt(canonicalRunJson(signed));
  check(signature?.algorithm === "Ed25519" && digest(signature.keyId) && /^[a-f0-9]{128}$/.test(signature.signature),
    "Wake Rush issuer unavailable.", 503);
  const receipt = JSON.stringify({ ...signed, signature });
  storage.transactionSync(() => {
    // Withdrawal and moderation can interleave with instantiation or signing.
    check(eligible(query, viewer, moderation(), check, runId, artifact) === watermark,
      "League profile changed. Share again.", 409);
    query("INSERT OR IGNORE INTO wake_proofs VALUES(?,?,?,?,?,?,?)",
      artifact, viewer, runId, origin, receipt, text, bytes);
    for (const bucket of ["all", control]) for (const [category, where] of Object.entries(better)) {
      query(`INSERT INTO wake_verified VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)
        ON CONFLICT DO UPDATE SET score=excluded.score, frames=excluded.frames,
        posted=excluded.posted, control=excluded.control, artifact=excluded.artifact
        WHERE ${category === "recent" ? "excluded.posted>=posted" : where}`,
        viewer, abi, release.buildSha256, difficulty, stage, lap, category, bucket,
        control, score, frames, receivedAt, artifact);
    }
    query(`DELETE FROM wake_proofs WHERE id=? AND artifact NOT IN
      (SELECT artifact FROM wake_verified WHERE id=?)`, viewer, viewer);
    const [usage] = query("SELECT SUM(bytes) AS bytes, COUNT(*) AS files FROM wake_proofs WHERE id=?", viewer);
    check(usage.bytes <= 2 * 1024 * 1024 && usage.files <= 128, "Wake Rush replay storage limit reached.", 409);
  });
}

export function verifiedWake(query, viewer, board, env, origin, blocked, check) {
  const release = releaseFor(env, origin, check);
  const visible = row => row && !blocked(row.id, row.evidence) && !blocked(row.id, row.artifact);
  if (board.receipt) {
    // Old receipts stay addressable across releases, but cannot compete with
    // another rules version or guest. Never include the file on list reads.
    const [row] = query(`SELECT id,evidence,artifact,receipt,file FROM wake_proofs
      JOIN league_players USING(id) WHERE artifact=? AND issuer=?`, board.receipt, origin);
    check(visible(row), "Replay unavailable.", 404);
    return { receipt: JSON.parse(row.receipt), file: JSON.parse(row.file) };
  }
  const { difficulty, stage, lap, control, sort } = board;
  const profile = viewer && query("SELECT id,name,avatar FROM league_players WHERE id=?", viewer)[0] || null;
  const rows = [];
  // Bound working memory even when the first page contains hidden entries.
  for (let offset = 0; rows.length < 100; offset += 100) {
    const page = query(`SELECT id,name,control,score,frames,posted,artifact,evidence,receipt
      FROM wake_verified JOIN league_players USING(id) JOIN wake_proofs USING(id,artifact)
      WHERE rules=? AND build=? AND difficulty=? AND stage=? AND lap=? AND category=? AND bucket=? AND issuer=?
      ORDER BY ${orders[sort]},id LIMIT 100 OFFSET ?`,
      abi, release.buildSha256, difficulty, stage, lap, sort, control, origin, offset);
    for (const row of page) {
      if (!visible(row)) continue;
      const { artifact, evidence, receipt, ...fields } = row;
      rows.push({ ...fields, trust: "verified", artifactId: artifact, receipt: JSON.parse(receipt) });
      if (rows.length === 100) break;
    }
    if (page.length < 100) break;
  }
  const field = sort === "fast" ? "frames" : "score";
  if (sort !== "recent") for (const [i, row] of rows.entries()) {
    row.rank = i && rows[i-1][field] === row[field] ? rows[i-1].rank : i + 1;
  }
  return { viewer, profile, rows, selfReported: false };
}
