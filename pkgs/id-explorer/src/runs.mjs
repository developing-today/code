// Universal id.run/v1 backend: per-owner Durable Object SQLite storage with
// R2 GRAPH_BLOBS offload (> 4096 B), staging-lease alarm GC, consent-gated
// D1 runs_public & public graph app.run.v1 publication, and fail-closed verification.
import apps from "./packaged.json" with { type: "json" };
import { WebWasmApp, computeWasmSha256 } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import {
  RUN_FORMAT,
  RUN_FRAME_KINDS,
  RUN_MAX_BYTES,
  RUN_MAX_FRAMES,
  RUN_MAX_FRAME_BYTES,
  canonicalRunJson,
  canonicalSeed,
  hashSettingsSync,
  sha256HexSync,
  validateRawInputPayload,
  verifyRunTranscript,
} from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { rallyGame } from "../super/rally.mjs";
import { advanceWitness, beginWitness, scoreGame, verifyScore } from "./score-verifier.mjs";
import { isVmRunHeader, verifyVmRun } from "./vm-score-verifier.mjs";
import {
  extractVerifiedRocScore,
  getRocValidatorManifestEntry,
  isManifestScoringRocApp,
} from "./roc-score-extractor.mjs";
import { instantiateWasmInterpreted } from "../platforms/wasm-interpreter.mjs";
import { isBoardReceipt, scoreHost } from "./score-host.mjs";
import { invalidateRunsPublicSchemaCache, privateBoardRank } from "./league.mjs";
import { graphResponse } from "./graph.mjs";
import { historyAvailable, ownerHistory } from "./history-routes.mjs";
import { isPoolExcluded as isPoolApp } from "./pool-id.mjs";
import {
  DEFAULT_BOARD_ID,
  DEFAULT_VERIFIED_TIERS,
  VERIFICATION_TIERS,
  getBoardSpec,
  isPoolExcludedScope,
  isValidAppScope,
  isValidBoardId,
} from "./board-specs.mjs";

export const runsPath = "/try/runs";
export const runsInternal = "/internal/player-runs";

const INLINE_BATCH_LIMIT = 4096;
const MAX_OWNER_RUNS = 200;
const MAX_OWNER_BYTES = 128 * 1024 * 1024;
const MAX_HEADER_REQUEST_BYTES = 64 * 1024;
const MAX_BATCH_REQUEST_BYTES = 1024 * 1024;
const MAX_FRAMES_PER_BATCH = 1024;
const MAX_RUN_ROM_BYTES = 16 * 1024 * 1024;
const ROC_INTERPRETER_FUEL_PER_CALL = 10_000_000;
const REQUIRED_ROC_WASM_EXPORTS = Object.freeze([
  "memory",
  "web_abi_version",
  "web_alloc",
  "web_free",
  "web_init",
  "web_update",
  "web_view",
  "web_layout",
  "web_records",
  "web_wants",
  "web_snapshot",
  "web_restore",
  "web_out_len",
]);

const utf8 = new TextEncoder();
const hashPattern = /^[0-9a-f]{64}$/;
const validOwner = (id) => typeof id === "string" && /^u-[a-f0-9]{64}$/.test(id) && id !== "u-" + "0".repeat(64);
const validRunId = (id) => typeof id === "string" && /^[a-zA-Z0-9_-]{8,128}$/.test(id);
const validAppId = (id) => isValidAppScope(id);
const validSystemId = (id) => typeof id === "string" && /^[a-z0-9][a-z0-9_-]{0,63}$/.test(id);
const isAnyPoolApp = (appId) => isPoolApp(appId) || isPoolExcludedScope(appId);
function extractRunSettings(settingsOrHeaderOrRow) {
  if (!settingsOrHeaderOrRow || typeof settingsOrHeaderOrRow !== "object") return null;
  if (typeof settingsOrHeaderOrRow.header_json === "string") {
    try {
      const parsed = JSON.parse(settingsOrHeaderOrRow.header_json);
      return parsed && typeof parsed.settings === "object" && parsed.settings && !Array.isArray(parsed.settings)
        ? parsed.settings
        : null;
    } catch {
      return null;
    }
  }
  if (
    settingsOrHeaderOrRow.settings &&
    typeof settingsOrHeaderOrRow.settings === "object" &&
    !Array.isArray(settingsOrHeaderOrRow.settings)
  ) {
    return settingsOrHeaderOrRow.settings;
  }
  return !Array.isArray(settingsOrHeaderOrRow) ? settingsOrHeaderOrRow : null;
}
function isPoolRun(appId, settingsOrHeaderOrRow = null) {
  if (isAnyPoolApp(appId)) return true;
  const settings = extractRunSettings(settingsOrHeaderOrRow);
  if (!settings) return false;
  if (typeof settings.sourceAppId === "string" && isAnyPoolApp(settings.sourceAppId)) return true;
  if (typeof settings.cartridgeId === "string" && isAnyPoolApp(settings.cartridgeId)) return true;
  if (
    typeof settings.systemId === "string" &&
    typeof settings.cartridgeId === "string" &&
    isAnyPoolApp(`${settings.systemId}/${settings.cartridgeId}`)
  ) {
    return true;
  }
  return false;
}
function sanitizeAppScopeForRunHeader(scope) {
  if (typeof scope !== "string") return "";
  return scope
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 80);
}
function appScopeSqlClause(scope) {
  const sanitized = typeof scope === "string" && scope.includes("/")
    ? sanitizeAppScopeForRunHeader(scope)
    : "";
  if (sanitized && sanitized !== scope) {
    return {
      sql: "(app_id=? OR (app_id=? AND json_extract(header_json, '$.settings.sourceAppId')=?))",
      args: [scope, sanitized, scope],
      sanitized,
    };
  }
  return { sql: "app_id=?", args: [scope], sanitized: null };
}
function resolveVerifiedSourceAppId(row, { allowPool = false } = {}) {
  if (!row || typeof row.app_id !== "string") return null;
  const settings = extractRunSettings(row);
  const raw = typeof settings?.sourceAppId === "string" ? settings.sourceAppId : null;
  if (!raw || !raw.includes("/")) return null;
  if (!isValidAppScope(raw) || (!allowPool && isAnyPoolApp(raw))) return null;
  if (sanitizeAppScopeForRunHeader(raw) !== row.app_id) return null;
  if (typeof row.settings_hash !== "string" || !hashPattern.test(row.settings_hash)) return null;
  try {
    if (hashSettingsSync(settings) !== row.settings_hash) return null;
  } catch {
    return null;
  }
  return raw;
}
function rowMatchesAppScope(row, scope, { allowOwnPoolScope = false } = {}) {
  if (!row || typeof row.app_id !== "string" || typeof scope !== "string" || !scope) return false;
  const allowPool = allowOwnPoolScope && isAnyPoolApp(scope);
  if (!allowPool && isPoolRun(row.app_id, row)) return false;
  if (row.app_id === scope) return true;
  return resolveVerifiedSourceAppId(row, { allowPool }) === scope;
}
const VERIFIED_RUN_TIERS = new Set(DEFAULT_VERIFIED_TIERS);
const ALL_RUN_TIERS = new Set(VERIFICATION_TIERS);
const RUN_ADDITIVE_COLUMNS = [
  ["board_id", "TEXT DEFAULT 'main'"],
  ["sort_direction", "TEXT DEFAULT 'desc'"],
  ["metrics_json", "TEXT"],
  ["verification_tier", "TEXT"],
  ["system_id", "TEXT"],
  ["cartridge_sha256", "TEXT"],
];
const poolGuard = (appId, settingsOrHeaderOrRow = null) =>
  isPoolRun(appId, settingsOrHeaderOrRow) ? { disabled: true, reason: "pool_has_no_score" } : null;

const tenantId = (store, owner) => store.idFromName("player-runs-v1-" + owner);
const r2BatchKey = (state, runId, startSeq, sha) =>
  `runs/v1/${state.id.toString()}/${runId}/b-${startSeq}-${sha.slice(0, 16)}.json`;

const privateHeaders = {
  "cache-control": "private, no-store",
  "x-content-type-options": "nosniff",
};
const publicHeaders = {
  "cache-control": "no-store",
  "x-content-type-options": "nosniff",
  "access-control-allow-origin": "*",
};

const jsonReply = (data, status = 200, isPublic = false) =>
  Response.json(data, { status, headers: isPublic ? publicHeaders : privateHeaders });
const fail = (status, error, extra = undefined, isPublic = false) =>
  jsonReply({ error, ...(extra ?? {}) }, status, isPublic);

const hex = (bytes) => Array.from(new Uint8Array(bytes), (b) => b.toString(16).padStart(2, "0")).join("");

const knownApps = new Map(apps.map((a) => [a.id, a]));
const normalizeNativeAppKey = (id) =>
  typeof id === "string" ? id.trim().toLowerCase().replace(/_/g, "-") : "";
const knownNativeNonCartridgeApps = new Set(
  apps
    .filter((a) => a && typeof a.id === "string" && a.id.length > 0 && a.kind !== "cartridge")
    .map((a) => normalizeNativeAppKey(a.id))
    .filter((id) => id.length > 0),
);
const JS_REDUCERS = new Map([["rally", rallyGame]]);

const d1Ready = new WeakSet();
export const runsPublicSchemaSql = [
  `CREATE TABLE IF NOT EXISTS runs_public (
    run_id TEXT PRIMARY KEY,
    owner TEXT NOT NULL,
    app_id TEXT NOT NULL,
    app_version TEXT NOT NULL,
    build_sha256 TEXT NOT NULL,
    mode_root TEXT NOT NULL,
    world_id TEXT,
    cabinet_id TEXT,
    instance_id TEXT,
    seed TEXT NOT NULL,
    settings_hash TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    ended_at INTEGER,
    status TEXT NOT NULL,
    frame_count INTEGER NOT NULL,
    total_bytes INTEGER NOT NULL,
    ticks INTEGER NOT NULL,
    rounds INTEGER NOT NULL,
    offline INTEGER NOT NULL,
    next_tick_assisted INTEGER NOT NULL,
    settings_changed INTEGER NOT NULL,
    restarted INTEGER NOT NULL,
    trust TEXT NOT NULL,
    replayed INTEGER NOT NULL,
    score REAL,
    metric TEXT,
    final_state_hash TEXT,
    graph_action_id TEXT,
    header_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    board_id TEXT DEFAULT 'main',
    sort_direction TEXT DEFAULT 'desc',
    metrics_json TEXT,
    verification_tier TEXT,
    system_id TEXT,
    cartridge_sha256 TEXT
  )`,
  "CREATE INDEX IF NOT EXISTS runs_public_board ON runs_public(app_id, settings_hash, trust, replayed, offline, score DESC)",
  // Rank finished scores for one settings cohort without sorting unrelated trust groups.
  "CREATE INDEX IF NOT EXISTS runs_public_board_rank ON runs_public(app_id, settings_hash, score DESC, updated_at ASC) WHERE status='ended' AND score IS NOT NULL",
  // Rank all/default cohort rows without a temporary SQLite sort.
  "CREATE INDEX IF NOT EXISTS runs_public_board_all_rank ON runs_public(app_id, score DESC, updated_at ASC) WHERE status='ended' AND score IS NOT NULL",
  "CREATE INDEX IF NOT EXISTS runs_public_recent ON runs_public(started_at DESC, run_id DESC)",
  "CREATE INDEX IF NOT EXISTS runs_public_app ON runs_public(app_id, started_at DESC, run_id DESC)",
  "CREATE INDEX IF NOT EXISTS runs_public_owner ON runs_public(owner, started_at DESC, run_id DESC)",
  "CREATE INDEX IF NOT EXISTS runs_public_world ON runs_public(world_id, started_at DESC, run_id DESC) WHERE world_id IS NOT NULL",
  // Multi-board covering indexes (supports both DESC and ASC range counts without TEMP B-TREE).
  "CREATE INDEX IF NOT EXISTS runs_public_board_id_rank ON runs_public(app_id, board_id, settings_hash, score DESC, updated_at ASC) WHERE status='ended' AND score IS NOT NULL",
  "CREATE INDEX IF NOT EXISTS runs_public_board_id_all_rank ON runs_public(app_id, board_id, score DESC, updated_at ASC) WHERE status='ended' AND score IS NOT NULL",
  // Discover distinct custom boards in board_id order, including runs without a score.
  "CREATE INDEX IF NOT EXISTS runs_public_custom_boards ON runs_public(app_id, board_id) WHERE board_id != 'main' AND status='ended' AND replayed=1 AND trust IN ('verified','audited') AND sort_direction IN ('asc','desc')",
];

export async function ensureRunsPublicD1(db) {
  if (!db || d1Ready.has(db)) return;
  const [tableSql, ...indexSqls] = runsPublicSchemaSql;
  if (typeof db.batch === "function") {
    try {
      await db.batch(runsPublicSchemaSql.map((sql) => db.prepare(sql)));
      d1Ready.add(db);
      return;
    } catch (err) {
      if (!/no such column/i.test(String(err?.message ?? err ?? ""))) throw err;
    }
  } else if (typeof db.prepare === "function") {
    await db.prepare(tableSql).run();
  }
  // Pre-M2 runs_public table detected: add missing columns idempotently, then create indexes.
  if (typeof db.prepare === "function") {
    const infoStmt = db.prepare("PRAGMA table_info(runs_public)");
    const boundInfo = typeof infoStmt.bind === "function" ? infoStmt.bind() : infoStmt;
    const infoRes = typeof boundInfo.all === "function" ? await boundInfo.all() : null;
    const rows = Array.isArray(infoRes?.results) ? infoRes.results : Array.isArray(infoRes) ? infoRes : [];
    const existing = new Set(rows.map((c) => c.name));
    if (existing.size > 0) {
      let altered = false;
      for (const [col, def] of RUN_ADDITIVE_COLUMNS) {
        if (!existing.has(col)) {
          try {
            const alterStmt = db.prepare(`ALTER TABLE runs_public ADD COLUMN ${col} ${def}`);
            const boundAlter = typeof alterStmt.bind === "function" ? alterStmt.bind() : alterStmt;
            await boundAlter.run();
            altered = true;
          } catch (err) {
            if (!/duplicate column name/i.test(String(err?.message ?? err ?? ""))) throw err;
          }
        }
      }
      if (altered) invalidateRunsPublicSchemaCache(db);
    }
  }
  if (typeof db.batch === "function") {
    await db.batch(indexSqls.map((sql) => db.prepare(sql)));
  } else if (typeof db.prepare === "function") {
    for (const sql of indexSqls) await db.prepare(sql).run();
  }
  d1Ready.add(db);
}

const initD1 = ensureRunsPublicD1;

/**
 * Compute run-row rank and count from D1 `runs_public` without a temporary
 * B-tree sort. Signed Bricks runs also check stored receipt fields. The
 * index-only path uses `runs_public_board_rank` / `runs_public_board_id_rank`
 * for a specific settings cohort and `runs_public_board_all_rank` /
 * `runs_public_board_id_all_rank` otherwise. Supports both `desc` (`score > ?`)
 * and `asc` (`score < ?`) sort directions.
 */
export async function queryRunsPublicRank(
  db,
  { appId, settingsHash = null, score = null, receipt, boardId = null, direction = "desc" } = {},
) {
  if (!db || typeof db.prepare !== "function" || typeof appId !== "string" || !appId || isAnyPoolApp(appId)) {
    return { rank: null, totalPlayers: 0 };
  }
  const readCount = async (sql, args) => {
    const stmt = db.prepare(sql).bind(...args);
    const row = typeof stmt.first === "function"
      ? await stmt.first()
      : (await stmt.all())?.results?.[0];
    return Number(row?.n ?? 0);
  };
  const dir = direction === "asc" ? "asc" : "desc";
  const specificBoard = typeof boardId === "string" && boardId.length > 0 && boardId !== "all";
  const specificCohort =
    typeof settingsHash === "string" &&
    settingsHash.length > 0 &&
    settingsHash !== "all" &&
    settingsHash !== "default";
  const scopeMatch = appScopeSqlClause(appId);
  let baseWhere = scopeMatch.sql;
  const baseArgs = [...scopeMatch.args];
  if (specificBoard) {
    baseWhere += " AND board_id=?";
    baseArgs.push(boardId);
  }
  if (specificCohort) {
    baseWhere += " AND settings_hash=?";
    baseArgs.push(settingsHash);
  }
  baseWhere += " AND status='ended' AND score IS NOT NULL";
  // The public verification response must use the same Bricks board as
  // the signed receipt, including the distinction from unversioned rows.
  if (appId === "bricks" && receipt) {
    baseWhere += " AND build_sha256=?";
    baseArgs.push(receipt.buildSha256);
    for (const field of ["issuer", "revision", "abi", "validatorSha256", "gameMode", "scoringPolicy"]) {
      baseWhere += " AND json_extract(header_json, '$.scoreProof.receipt." + field + "') IS ?";
      baseArgs.push(receipt[field] ?? null);
    }
  }
  if (scopeMatch.sanitized) {
    const stmt = db
      .prepare(
        `SELECT app_id, settings_hash, header_json, score FROM runs_public WHERE ${baseWhere}`,
      )
      .bind(...baseArgs);
    const res = await stmt.all();
    const rawRows = Array.isArray(res?.results) ? res.results : Array.isArray(res) ? res : [];
    const validRows = rawRows.filter(
      (r) => typeof r?.score === "number" && Number.isFinite(r.score) && rowMatchesAppScope(r, appId),
    );
    const totalPlayers = validRows.length;
    if (totalPlayers === 0 || typeof score !== "number" || !Number.isFinite(score)) {
      return { rank: null, totalPlayers };
    }
    let better = 0;
    for (let i = 0; i < validRows.length; i++) {
      const s = validRows[i].score;
      if (dir === "asc" ? s < score : s > score) better++;
    }
    return { rank: better + 1, totalPlayers };
  }
  const totalPlayers = await readCount(`SELECT COUNT(*) AS n FROM runs_public WHERE ${baseWhere}`, baseArgs);
  if (totalPlayers === 0 || typeof score !== "number" || !Number.isFinite(score)) {
    return { rank: null, totalPlayers };
  }
  const cmp = dir === "asc" ? "<" : ">";
  const better = await readCount(
    `SELECT COUNT(*) AS n FROM runs_public WHERE ${baseWhere} AND score ${cmp} ?`,
    [...baseArgs, score],
  );
  return { rank: better + 1, totalPlayers };
}

/**
 * Aggregate completed public replays per app from D1 `runs_public`.
 * Returns a Map<string, number> mapping `app_id` to ended public replay count.
 */
export async function publicReplayCounts(db) {
  const counts = new Map();
  if (!db || typeof db.prepare !== "function") return counts;
  if (typeof db.batch === "function") await ensureRunsPublicD1(db);
  const stmt = db.prepare(
    `SELECT app_id, settings_hash,
            json_extract(header_json, '$.settings') AS settings_json,
            json_extract(header_json, '$.settings.sourceAppId') AS source_app_id,
            COUNT(*) AS replays
     FROM runs_public
     WHERE status = 'ended'
     GROUP BY app_id, settings_hash, json_extract(header_json, '$.settings')`,
  );
  const res = await stmt.all();
  const rows = Array.isArray(res?.results) ? res.results : Array.isArray(res) ? res : [];
  for (const row of rows) {
    if (typeof row?.app_id !== "string" || !row.app_id || isAnyPoolApp(row.app_id)) continue;
    const n = Number(row.replays ?? 0);
    if (!Number.isSafeInteger(n) || n <= 0) continue;
    let parsedSettings = null;
    if (typeof row.settings_json === "string" && row.settings_json) {
      try {
        const obj = JSON.parse(row.settings_json);
        if (obj && typeof obj === "object" && !Array.isArray(obj)) parsedSettings = obj;
      } catch {
        parsedSettings = null;
      }
    }
    if (parsedSettings && isPoolRun(row.app_id, parsedSettings)) continue;
    let key = row.app_id;
    const rawSource = typeof row.source_app_id === "string" ? row.source_app_id : null;
    if (rawSource && isAnyPoolApp(rawSource)) continue;
    if (
      rawSource &&
      rawSource.includes("/") &&
      isValidAppScope(rawSource) &&
      sanitizeAppScopeForRunHeader(rawSource) === row.app_id &&
      typeof row.settings_hash === "string" &&
      hashPattern.test(row.settings_hash) &&
      parsedSettings &&
      parsedSettings.sourceAppId === rawSource
    ) {
      try {
        if (hashSettingsSync(parsedSettings) === row.settings_hash) {
          key = rawSource;
        }
      } catch {
        // fall back to row.app_id
      }
    }
    counts.set(key, (counts.get(key) ?? 0) + n);
  }
  return counts;
}

function createDoTables(sql) {
  sql.exec(`CREATE TABLE IF NOT EXISTS run_heads (
    run_id TEXT PRIMARY KEY,
    app_id TEXT NOT NULL,
    app_version TEXT NOT NULL,
    build_sha256 TEXT NOT NULL,
    mode_root TEXT NOT NULL,
    world_id TEXT,
    cabinet_id TEXT,
    instance_id TEXT,
    seed TEXT NOT NULL,
    settings_hash TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    ended_at INTEGER,
    status TEXT NOT NULL,
    last_mode TEXT NOT NULL,
    next_seq INTEGER NOT NULL,
    last_now_ms INTEGER,
    frame_count INTEGER NOT NULL,
    total_bytes INTEGER NOT NULL,
    updates INTEGER NOT NULL,
    ticks INTEGER NOT NULL,
    rounds INTEGER NOT NULL,
    offline INTEGER NOT NULL,
    next_tick_assisted INTEGER NOT NULL,
    settings_changed INTEGER NOT NULL,
    restarted INTEGER NOT NULL,
    pinned INTEGER NOT NULL DEFAULT 0,
    public_graph INTEGER NOT NULL DEFAULT 1,
    private_archive INTEGER NOT NULL DEFAULT 1,
    trust TEXT NOT NULL DEFAULT 'self_reported',
    replayed INTEGER NOT NULL DEFAULT 0,
    score REAL,
    metric TEXT,
    final_state_hash TEXT,
    graph_action_id TEXT,
    header_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    board_id TEXT DEFAULT 'main',
    sort_direction TEXT DEFAULT 'desc',
    metrics_json TEXT,
    verification_tier TEXT,
    system_id TEXT,
    cartridge_sha256 TEXT
  )`);
  const headCols = new Set(sql.exec("PRAGMA table_info(run_heads)").toArray().map((c) => c.name));
  for (const [col, def] of RUN_ADDITIVE_COLUMNS) {
    if (!headCols.has(col)) {
      sql.exec(`ALTER TABLE run_heads ADD COLUMN ${col} ${def}`);
    }
  }
  // Kept separate for existing SQLite deployments. This state is never accepted
  // from a client or included in an exported run header.
  sql.exec(`CREATE TABLE IF NOT EXISTS run_attestations (
    run_id TEXT PRIMARY KEY, generation TEXT NOT NULL, witness_json TEXT, proof_json TEXT
  )`);
  sql.exec("CREATE INDEX IF NOT EXISTS run_heads_recent ON run_heads(started_at DESC, run_id DESC)");
  sql.exec("CREATE INDEX IF NOT EXISTS run_heads_evict ON run_heads(status, pinned, updated_at ASC)");
  sql.exec(`CREATE TABLE IF NOT EXISTS run_batches (
    run_id TEXT NOT NULL,
    start_seq INTEGER NOT NULL,
    end_seq INTEGER NOT NULL,
    byte_length INTEGER NOT NULL,
    sha256 TEXT NOT NULL,
    r2_key TEXT,
    inline_data BLOB,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (run_id, start_seq)
  )`);
  sql.exec("CREATE TABLE IF NOT EXISTS run_usage (slot INTEGER PRIMARY KEY, runs INTEGER NOT NULL, bytes INTEGER NOT NULL)");
  sql.exec("INSERT OR IGNORE INTO run_usage VALUES(1, 0, 0)");
  sql.exec("CREATE TABLE IF NOT EXISTS run_rates (minute INTEGER PRIMARY KEY, n INTEGER NOT NULL, bytes INTEGER NOT NULL)");
  sql.exec("CREATE TABLE IF NOT EXISTS run_retired (r2_key TEXT PRIMARY KEY, size INTEGER NOT NULL, expires INTEGER NOT NULL)");
}

function admitDoRate(sql, size, maxReq = 240, maxBytes = 64 * 1024 * 1024) {
  const minute = Math.floor(Date.now() / 60000);
  sql.exec("DELETE FROM run_rates WHERE minute <> ?", minute);
  return (
    sql
      .exec(
        "INSERT INTO run_rates VALUES(?,1,?) ON CONFLICT(minute) DO UPDATE SET n=n+1, bytes=bytes+excluded.bytes WHERE n<? AND bytes+excluded.bytes<=? RETURNING n",
        minute,
        size,
        maxReq,
        maxBytes,
      )
      .toArray().length === 1
  );
}

async function scheduleRunsAlarm(storage) {
  if (storage.put) await storage.put("player-runs-tenant", true);
  if (storage.setAlarm && !(await storage.getAlarm())) {
    await storage.setAlarm(Date.now() + 60000);
  }
}

export async function sweepRuns(state, bucket, now = Date.now()) {
  const storage = state.storage;
  if (typeof storage.get === "function" && !(await storage.get("player-runs-tenant"))) return false;
  const sql = storage.sql;
  if (typeof storage.setAlarm === "function") await storage.setAlarm(now + 60000);
  for (const { r2_key: key } of sql.exec(
    `SELECT r2_key FROM run_retired
     WHERE expires <= ? AND NOT EXISTS (SELECT 1 FROM run_batches WHERE r2_key = run_retired.r2_key)
     LIMIT 64`,
    now,
  ).toArray()) {
    try {
      await bucket.delete(key);
      sql.exec("DELETE FROM run_retired WHERE r2_key = ?", key);
    } catch {
      break;
    }
  }
  sql.exec("DELETE FROM run_retired WHERE EXISTS (SELECT 1 FROM run_batches WHERE r2_key = run_retired.r2_key)");
  if (!sql.exec("SELECT 1 FROM run_retired LIMIT 1").toArray().length && typeof storage.deleteAlarm === "function") {
    await storage.deleteAlarm();
  }
  return true;
}

const isPlain = (v) =>
  v !== null && typeof v === "object" && !Array.isArray(v) && [Object.prototype, null].includes(Object.getPrototypeOf(v));
const FORBIDDEN_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const checkSafeKeys = (obj) => {
  for (const k of Object.getOwnPropertyNames(obj)) {
    if (FORBIDDEN_KEYS.has(k)) throw new Error(`Forbidden JSON key "${k}".`);
  }
};

function validateStartHeader(body) {
  if (!isPlain(body)) throw new Error("Expected JSON run header.");
  checkSafeKeys(body);
  const raw = isPlain(body.header) ? body.header : body;
  checkSafeKeys(raw);
  if (raw.format !== RUN_FORMAT) throw new Error("Expected format id.run/v1.");
  if (!validRunId(raw.runId)) throw new Error("Invalid runId.");
  if (!validAppId(raw.appId)) throw new Error("Invalid appId.");
  const buildSha256 = raw.buildSha256 ?? "unpinned";
  if (typeof buildSha256 !== "string" || !buildSha256 || buildSha256.length > 128) {
    throw new Error("Invalid buildSha256.");
  }
  const modeRoot = raw.modeRoot ?? "player";
  if (typeof modeRoot !== "string" || !/^[a-z0-9_-]{1,32}$/.test(modeRoot)) {
    throw new Error("Invalid modeRoot.");
  }
  const seed = canonicalSeed(raw.seed ?? 0n);
  const settings = JSON.parse(canonicalRunJson(raw.settings ?? {}));
  if (!isPlain(settings)) throw new Error("Settings must be a plain object.");
  const settingsJson = canonicalRunJson(settings);
  if (utf8.encode(settingsJson).length > 16384) throw new Error("Settings exceed 16 KiB limit.");
  const settingsHash = hashSettingsSync(settings);
  if (raw.settingsHash !== undefined && raw.settingsHash !== settingsHash) {
    throw new Error("settingsHash does not match settings.");
  }
  const startedAt = raw.startedAt ?? Date.now();
  if (!Number.isSafeInteger(startedAt) || startedAt < 0 || startedAt > Date.now() + 5 * 60_000) {
    throw new Error("Invalid startedAt.");
  }
  const participants = Array.isArray(raw.participants) ? raw.participants : [{ seat: 1, playerId: "local" }];
  if (participants.length < 1 || participants.length > 16) throw new Error("Invalid participants count.");
  if (raw.consent !== undefined) {
    if (!isPlain(raw.consent)) throw new Error("consent must be a plain object.");
    checkSafeKeys(raw.consent);
    if (raw.consent.publicGraph !== undefined && typeof raw.consent.publicGraph !== "boolean") {
      throw new Error("consent.publicGraph must be a boolean.");
    }
    if (raw.consent.privateArchive !== undefined && typeof raw.consent.privateArchive !== "boolean") {
      throw new Error("consent.privateArchive must be a boolean.");
    }
  }
  const isPool = isPoolRun(raw.appId, settings);
  const privateArchive = raw.consent?.privateArchive ?? true;
  const publicGraph = isPool ? false : (privateArchive && raw.consent?.publicGraph !== false);
  const consent = {
    privateArchive,
    publicGraph,
    ...(raw.consent?.replicate === true && publicGraph ? { replicate: true } : {}),
  };
  const seenSeats = new Set();
  const seenPlayerIds = new Set();
  const normParticipants = participants.map((p, idx) => {
    if (typeof p === "string") {
      const trimmed = p.trim();
      if (!trimmed || trimmed.length > 128) throw new Error("Invalid participant.");
      if (seenPlayerIds.has(trimmed)) throw new Error("Duplicate participant.");
      seenPlayerIds.add(trimmed);
      const seat = idx + 1;
      if (seat < 1 || seat > 16) throw new Error("Invalid seat.");
      if (seenSeats.has(seat)) throw new Error("Duplicate participant seat.");
      seenSeats.add(seat);
      return { seat, playerId: trimmed };
    }
    if (!isPlain(p)) throw new Error("Invalid participant.");
    checkSafeKeys(p);
    if (!Number.isInteger(p.seat) || p.seat < 1 || p.seat > 16) throw new Error("Invalid seat.");
    if (seenSeats.has(p.seat)) throw new Error("Duplicate participant seat.");
    seenSeats.add(p.seat);
    let normPlayerId;
    if (p.playerId != null) {
      const pid = String(p.playerId).slice(0, 128);
      const trimmedPid = pid.trim();
      if (trimmedPid) {
        if (seenPlayerIds.has(trimmedPid)) throw new Error("Duplicate participant.");
        seenPlayerIds.add(trimmedPid);
      }
      normPlayerId = pid;
    }
    return {
      seat: p.seat,
      ...(normPlayerId !== undefined ? { playerId: normPlayerId } : {}),
      ...(p.name != null ? { name: String(p.name).slice(0, 64) } : {}),
      ...(p.actorType != null ? { actorType: String(p.actorType).slice(0, 32) } : {}),
      ...(p.aiMode != null ? { aiMode: String(p.aiMode).slice(0, 32) } : {}),
    };
  });
  const rawBoardId = raw.boardId !== undefined ? raw.boardId : settings.boardId;
  let boardId = DEFAULT_BOARD_ID;
  if (rawBoardId !== undefined && rawBoardId !== null && rawBoardId !== "") {
    if (!isValidBoardId(rawBoardId)) throw new Error("Invalid boardId.");
    boardId = rawBoardId;
  }
  const rawSystemId = raw.systemId !== undefined ? raw.systemId : settings.systemId;
  let systemId = null;
  if (rawSystemId !== undefined && rawSystemId !== null && rawSystemId !== "") {
    if (!validSystemId(rawSystemId)) throw new Error("Invalid systemId.");
    systemId = rawSystemId;
  }
  const rawCartSha = raw.cartridgeSha256 !== undefined ? raw.cartridgeSha256 : settings.cartridgeSha256;
  let cartridgeSha256 = null;
  if (rawCartSha !== undefined && rawCartSha !== null && rawCartSha !== "") {
    if (typeof rawCartSha !== "string" || !hashPattern.test(rawCartSha)) throw new Error("Invalid cartridgeSha256.");
    cartridgeSha256 = rawCartSha;
  }
  const rawSortDir = raw.sortDirection !== undefined ? raw.sortDirection : settings.sortDirection;
  let sortDirection;
  if (rawSortDir !== undefined && rawSortDir !== null && rawSortDir !== "") {
    if (rawSortDir !== "asc" && rawSortDir !== "desc") throw new Error("Invalid sortDirection.");
    sortDirection = rawSortDir;
  } else {
    const spec = getBoardSpec(raw.appId, boardId, {
      systemId: systemId ?? undefined,
      allowDynamic: true,
      allowCustomBoardId: true,
    });
    sortDirection = spec?.direction === "asc" ? "asc" : "desc";
  }

  const header = {
    format: RUN_FORMAT,
    runId: raw.runId,
    appId: raw.appId,
    appVersion: String(raw.appVersion ?? knownApps.get(raw.appId)?.version ?? "1").slice(0, 32),
    buildSha256,
    modeRoot,
    ...(raw.worldId != null ? { worldId: String(raw.worldId).slice(0, 128) } : {}),
    ...(raw.cabinetId != null ? { cabinetId: String(raw.cabinetId).slice(0, 128) } : {}),
    ...(raw.instanceId != null ? { instanceId: String(raw.instanceId).slice(0, 128) } : {}),
    ...(raw.boardId !== undefined ? { boardId } : {}),
    ...(raw.sortDirection !== undefined ? { sortDirection } : {}),
    ...(raw.systemId !== undefined ? { systemId } : {}),
    ...(raw.cartridgeSha256 !== undefined ? { cartridgeSha256 } : {}),
    seed,
    settings,
    settingsHash,
    startedAt,
    participants: normParticipants,
    offline: Boolean(raw.offline),
    consent,
  };
  const headerJson = canonicalRunJson(header);
  return {
    header,
    headerJson,
    headerBytes: utf8.encode(headerJson).length,
    pinned: Boolean(body.pinned),
    boardId,
    sortDirection,
    systemId,
    cartridgeSha256,
  };
}

function normalizeBatchFrames(rawBody) {
  if (!isPlain(rawBody)) throw new Error("Expected JSON batch body.");
  checkSafeKeys(rawBody);
  const list = Array.isArray(rawBody.frames) ? rawBody.frames : isPlain(rawBody.frame) ? [rawBody.frame] : null;
  if (!list || list.length === 0 || list.length > MAX_FRAMES_PER_BATCH) {
    throw new Error("Batch must contain 1..1024 frames.");
  }
  const normalized = [];
  for (let i = 0; i < list.length; i++) {
    const raw = list[i];
    if (!isPlain(raw)) throw new Error("Invalid frame object.");
    checkSafeKeys(raw);
    if (!Number.isSafeInteger(raw.seq) || raw.seq < 1 || raw.seq > RUN_MAX_FRAMES) {
      throw new Error("Invalid frame seq.");
    }
    if (i > 0 && raw.seq !== normalized[i - 1].seq + 1) {
      throw new Error("Frames inside batch must have contiguous seq.");
    }
    let kind = raw.kind ?? raw.type;
    let mode = raw.mode;
    if (kind === "nextTick") {
      kind = "tick";
      mode = "next_tick";
    } else if (kind === "settings") {
      kind = "setting";
    }
    if (!RUN_FRAME_KINDS.includes(kind)) throw new Error("Unknown frame kind.");
    if (kind === "tick") {
      if (mode !== "play" && mode !== "next_tick") throw new Error("tick requires mode play or next_tick.");
    } else if (mode !== undefined) {
      throw new Error("Unexpected mode on non-tick frame.");
    }
    const dtMs = raw.dtMs ?? 0;
    if (!Number.isSafeInteger(dtMs) || dtMs < 0) throw new Error("Invalid frame dtMs.");
    const nowMs = raw.nowMs;
    if (nowMs !== undefined && (!Number.isSafeInteger(nowMs) || nowMs < 0)) throw new Error("Invalid frame nowMs.");
    const seat = raw.seat ?? 0;
    if (!Number.isInteger(seat) || seat < 0 || seat > 16) throw new Error("Invalid seat.");
    const offline = Boolean(raw.offline);
    if (raw.payload !== undefined && !isPlain(raw.payload)) {
      throw new Error("Frame payload must be a plain object.");
    }
    const payload = raw.payload ?? {};
    if (kind === "input") {
      validateRawInputPayload(payload);
    }
    const stateHash = raw.stateHash;
    if (stateHash !== undefined && (typeof stateHash !== "string" || !hashPattern.test(stateHash))) {
      throw new Error("Invalid frame stateHash.");
    }
    const frame = {
      seq: raw.seq,
      kind,
      ...(mode !== undefined ? { mode } : {}),
      dtMs,
      ...(nowMs !== undefined ? { nowMs } : {}),
      seat,
      ...(raw.playerId != null ? { playerId: String(raw.playerId).slice(0, 128) } : {}),
      offline,
      payload: JSON.parse(canonicalRunJson(payload)),
      ...(stateHash !== undefined ? { stateHash } : {}),
    };
    const fBytes = utf8.encode(canonicalRunJson(frame)).length;
    if (fBytes > RUN_MAX_FRAME_BYTES) {
      const err = new Error("Frame exceeds 1 MiB byte cap.");
      err.status = 413;
      throw err;
    }
    normalized.push(frame);
  }
  const encoded = canonicalRunJson(normalized);
  const bytes = utf8.encode(encoded);
  if (bytes.length > MAX_BATCH_REQUEST_BYTES) {
    const err = new Error("Batch exceeds 1 MiB limit.");
    err.status = 413;
    throw err;
  }
  return {
    frames: normalized,
    bytes,
    sha256: sha256HexSync(bytes),
  };
}

function advanceHeadState(head, frames) {
  let lifecycle = head.last_mode;
  let status = head.status;
  let lastNowMs = head.last_now_ms;
  let updates = head.updates;
  let ticks = head.ticks;
  let rounds = head.rounds;
  let offline = Boolean(head.offline);
  let nextTickAssisted = Boolean(head.next_tick_assisted);
  let settingsChanged = Boolean(head.settings_changed);
  let restarted = Boolean(head.restarted);
  let finalStateHash = head.final_state_hash;
  let endedAt = head.ended_at;
  let score = head.score;
  let metric = head.metric;

  let sawMissingNowMs = head.frame_count > 0 && head.last_now_ms === null;

  for (const f of frames) {
    if (f.seq === 1 && f.dtMs !== 0) {
      return { error: "Start frame must have dtMs === 0.", status: 409 };
    }
    if (f.seq === 1 && f.nowMs !== undefined && f.nowMs !== head.started_at) {
      return { error: "Start frame nowMs must match header startedAt.", status: 409 };
    }
    if (f.nowMs === undefined) {
      if (lastNowMs !== null) {
        return { error: "Frame missing nowMs timestamp.", status: 409 };
      }
      sawMissingNowMs = true;
    } else {
      if (sawMissingNowMs) {
        return { error: "Mixed frame nowMs presence.", status: 409 };
      }
      if (lastNowMs !== null) {
        if (f.nowMs < lastNowMs) {
          return { error: "Non-monotonic frame nowMs.", status: 409 };
        }
        if (f.nowMs - lastNowMs !== f.dtMs) {
          return { error: "Frame dtMs does not match nowMs delta.", status: 409 };
        }
      }
      lastNowMs = f.nowMs;
    }
    if (f.offline) offline = true;
    if (f.stateHash) finalStateHash = f.stateHash;

    if (f.seq === 1) {
      if (f.kind !== "start") return { error: "First frame must be start.", status: 400 };
      lifecycle = f.payload?.paused ? "paused" : "playing";
      status = "active";
    } else {
      if (lifecycle === "ended") return { error: "Run has already ended.", status: 409 };
      if (f.kind === "start") return { error: "Duplicate start frame.", status: 409 };
      if (f.kind === "pause") {
        if (lifecycle !== "playing") return { error: "pause requires playing state.", status: 409 };
        lifecycle = "paused";
      } else if (f.kind === "resume") {
        if (lifecycle !== "paused") return { error: "resume requires paused state.", status: 409 };
        lifecycle = "playing";
      } else if (f.kind === "tick") {
        if (f.mode === "play") {
          if (lifecycle !== "playing") {
            return { error: "Cannot accept play tick while paused; use next_tick.", status: 409 };
          }
        } else {
          if (lifecycle !== "paused") return { error: "next_tick requires paused state.", status: 409 };
          nextTickAssisted = true;
        }
        if (f.payload?.interval !== undefined && (!Number.isSafeInteger(f.payload.interval) || f.payload.interval <= 0 || f.payload.interval > 3600000)) {
          return { error: "Invalid tick interval.", status: 400 };
        }
        if (f.payload?.now !== undefined) {
          if (typeof f.payload.now !== "number" || !Number.isSafeInteger(f.payload.now) || f.payload.now < 0) {
            return { error: "Invalid tick payload.now.", status: 400 };
          }
          if (f.nowMs !== undefined && f.nowMs !== f.payload.now) {
            return { error: "Frame nowMs does not match tick payload.now.", status: 409 };
          }
        }
        updates++;
        ticks++;
      } else if (f.kind === "host_event") {
        if (f.payload?.event?.now !== undefined) {
          if (typeof f.payload.event.now !== "number" || !Number.isSafeInteger(f.payload.event.now) || f.payload.event.now < 0) {
            return { error: "Invalid host_event now.", status: 400 };
          }
          if (f.nowMs !== undefined && f.nowMs !== f.payload.event.now) {
            return { error: "Frame nowMs does not match host_event now.", status: 409 };
          }
        }
        updates++;
      } else if (f.kind === "input") {
        updates++;
      } else if (f.kind === "setting") {
        settingsChanged = true;
        if (
          !isPlain(f.payload?.settings) ||
          typeof f.payload?.settingsHash !== "string" ||
          !hashPattern.test(f.payload.settingsHash) ||
          hashSettingsSync(f.payload.settings) !== f.payload.settingsHash
        ) {
          return { error: "Settings hash mismatch.", status: 400 };
        }
      } else if (f.kind === "restart") {
        restarted = true;
        rounds++;
        lifecycle = f.payload?.paused ? "paused" : "playing";
      } else if (f.kind === "end") {
        lifecycle = "ended";
        status = "ended";
        endedAt = f.nowMs ?? Date.now();
        if (!isPoolRun(head.app_id, head) && f.payload?.app_result) {
          if (typeof f.payload.app_result.score === "number" && Number.isFinite(f.payload.app_result.score)) {
            score = f.payload.app_result.score;
          }
          if (typeof f.payload.app_result.metric === "string") {
            metric = f.payload.app_result.metric.slice(0, 64);
          }
        }
      }
    }
  }
  const trust = offline ? "offline" : "self_reported";
  const headIsPool = isPoolRun(head.app_id, head);
  return {
    lifecycle,
    status,
    lastNowMs,
    updates,
    ticks,
    rounds,
    offline,
    nextTickAssisted,
    settingsChanged,
    restarted,
    finalStateHash,
    endedAt,
    score: headIsPool ? null : score,
    metric: headIsPool ? null : metric,
    trust,
  };
}

const ALLOWED_RUN_TRUST = new Set(["audited", "verified", "self_reported", "offline"]);

const sigHexPattern = /^[0-9a-f]{128}$/;

function hasProofSignature(sig) {
  if (!isPlain(sig)) return false;
  try {
    checkSafeKeys(sig);
  } catch {
    return false;
  }
  return (
    sig.algorithm === "Ed25519" &&
    typeof sig.keyId === "string" &&
    hashPattern.test(sig.keyId) &&
    typeof sig.signature === "string" &&
    sigHexPattern.test(sig.signature)
  );
}

function hasProofReceipt(proof, row = null) {
  if (!isPlain(proof)) return false;
  try {
    checkSafeKeys(proof);
  } catch {
    return false;
  }
  const receipt = proof.receipt;
  if (!isPlain(receipt)) return false;
  try {
    checkSafeKeys(receipt);
  } catch {
    return false;
  }
  if (typeof receipt.resultId !== "string" || !hashPattern.test(receipt.resultId)) return false;
  if (!hasProofSignature(receipt.signature)) return false;
  if (row && receipt.appId !== undefined) {
    if (typeof receipt.appId !== "string" || !receipt.appId) return false;
    const sourceAppId = resolveVerifiedSourceAppId(row);
    if (receipt.appId !== row.app_id && receipt.appId !== sourceAppId) return false;
  }
  return true;
}

function parseProofJson(raw, row = null) {
  if (typeof raw !== "string" || !raw) return null;
  try {
    const parsed = JSON.parse(raw);
    return hasProofReceipt(parsed, row) ? parsed : null;
  } catch {
    return null;
  }
}

function scoreProof(row) {
  return parseProofJson(row?.proof_json, row) ?? {};
}

function safeParseMetricsJson(raw) {
  if (typeof raw !== "string" || !raw) return null;
  try {
    const parsed = JSON.parse(raw);
    if (!isPlain(parsed)) return null;
    checkSafeKeys(parsed);
    return parsed;
  } catch {
    return null;
  }
}

function summarizeRow(row, { forBundle = false, allowPoolSourceAppId = false } = {}) {
  const appId = row.app_id;
  const sourceAppId = resolveVerifiedSourceAppId(row, { allowPool: allowPoolSourceAppId });
  const guard = poolGuard(appId, row);
  const exposeScore = canExposePublicScore(row);
  const parsedMetrics = exposeScore ? safeParseMetricsJson(row.metrics_json) : null;
  const effectiveTier = !exposeScore
    ? "self_reported"
    : typeof row.verification_tier === "string" && VERIFIED_RUN_TIERS.has(row.verification_tier)
      ? row.verification_tier
      : "verified_roc";
  return {
    format: RUN_FORMAT,
    runId: row.run_id,
    owner: row.owner ?? undefined,
    appId,
    ...(sourceAppId ? { sourceAppId } : {}),
    appVersion: row.app_version,
    buildSha256: row.build_sha256,
    modeRoot: row.mode_root,
    ...(!forBundle
      ? {
          boardId: row.board_id || DEFAULT_BOARD_ID,
          sortDirection: row.sort_direction === "asc" ? "asc" : "desc",
          verificationTier: effectiveTier,
          ...(row.system_id ? { systemId: row.system_id } : {}),
          ...(row.cartridge_sha256 ? { cartridgeSha256: row.cartridge_sha256 } : {}),
        }
      : {}),
    ...(row.world_id ? { worldId: row.world_id } : {}),
    ...(row.cabinet_id ? { cabinetId: row.cabinet_id } : {}),
    ...(row.instance_id ? { instanceId: row.instance_id } : {}),
    seed: row.seed,
    settingsHash: row.settings_hash,
    startedAt: row.started_at,
    endedAt: row.ended_at ?? null,
    status: row.status,
    frameCount: row.frame_count,
    totalBytes: row.total_bytes,
    ticks: row.ticks,
    rounds: row.rounds,
    offline: Boolean(row.offline),
    nextTickAssisted: Boolean(row.next_tick_assisted),
    settingsChanged: Boolean(row.settings_changed),
    restarted: Boolean(row.restarted),
    trust: guard ? (row.offline ? "offline" : "self_reported") : row.trust,
    replayed: Boolean(row.replayed),
    score: exposeScore ? (row.score ?? null) : null,
    metric: exposeScore ? (row.metric ?? null) : null,
    ...(!forBundle && parsedMetrics ? { metrics: parsedMetrics } : {}),
    finalStateHash: row.final_state_hash ?? null,
    graphActionId: row.graph_action_id ?? null,
    ...scoreProof(row),
    ...(guard ? { leaderboard: guard } : {}),
  };
}

class QuotaExceededError extends Error {}

function resolvePinnedCartridgeShaForRow(row) {
  if (!row || typeof row !== "object") return null;
  let pinnedSha = typeof row.cartridge_sha256 === "string" ? row.cartridge_sha256.trim().toLowerCase() : "";
  if (!hashPattern.test(pinnedSha) && typeof row.header_json === "string") {
    try {
      const parsed = JSON.parse(row.header_json);
      const candidate = parsed?.settings?.cartridgeSha256 ?? parsed?.cartridgeSha256 ?? "";
      if (typeof candidate === "string") pinnedSha = candidate.trim().toLowerCase();
    } catch {
      pinnedSha = "";
    }
  }
  return hashPattern.test(pinnedSha) ? pinnedSha : null;
}

function uploadedRomKeyForRow(owner, row) {
  if (!validOwner(owner) || !row || !validRunId(row.run_id)) return null;
  const sha = resolvePinnedCartridgeShaForRow(row);
  return sha ? `runs/v1/${owner}/${row.run_id}/rom/${sha}` : null;
}

function evictOldestRunsIfNeeded(sql, neededRuns, neededBytes, owner = null) {
  let usage = sql.exec("SELECT runs, bytes FROM run_usage WHERE slot = 1").toArray()[0];
  const evictedRunIds = [];
  let retiredR2 = false;
  while (usage.runs + neededRuns > MAX_OWNER_RUNS || usage.bytes + neededBytes > MAX_OWNER_BYTES) {
    const victim = sql
      .exec("SELECT run_id, total_bytes, cartridge_sha256, header_json FROM run_heads WHERE status = 'ended' AND pinned = 0 ORDER BY updated_at ASC, run_id ASC LIMIT 1")
      .toArray()[0];
    if (!victim) throw new QuotaExceededError("Run storage quota reached.");
    const r2Rows = sql.exec("SELECT r2_key, byte_length FROM run_batches WHERE run_id = ? AND r2_key IS NOT NULL", victim.run_id).toArray();
    for (const r of r2Rows) {
      sql.exec("INSERT OR REPLACE INTO run_retired VALUES(?,?,0)", r.r2_key, r.byte_length);
      retiredR2 = true;
    }
    const romKey = uploadedRomKeyForRow(owner, victim);
    if (romKey) {
      sql.exec("INSERT OR REPLACE INTO run_retired VALUES(?,?,0)", romKey, 0);
      retiredR2 = true;
    }
    sql.exec("DELETE FROM run_batches WHERE run_id = ?", victim.run_id);
    sql.exec("DELETE FROM run_attestations WHERE run_id = ?", victim.run_id);
    sql.exec("DELETE FROM run_heads WHERE run_id = ?", victim.run_id);
    sql.exec("UPDATE run_usage SET runs = max(0, runs - 1), bytes = max(0, bytes - ?) WHERE slot = 1", victim.total_bytes);
    evictedRunIds.push(victim.run_id);
    usage = sql.exec("SELECT runs, bytes FROM run_usage WHERE slot = 1").toArray()[0];
  }
  return { evictedRunIds, retiredR2 };
}

async function deletePublicRuns(env, owner, runIds) {
  if (!Array.isArray(runIds) || !runIds.length) return;
  scoreHost(env)?.retire(owner, runIds);
  if (!env.GRAPH) return;
  await initD1(env.GRAPH);
  for (let i = 0; i < runIds.length; i += 32) {
    const chunk = runIds.slice(i, i + 32);
    const placeholders = chunk.map(() => "?").join(",");
    await env.GRAPH.prepare(`DELETE FROM runs_public WHERE owner = ? AND run_id IN (${placeholders})`)
      .bind(owner, ...chunk)
      .run();
  }
}

function parseCursor(cursorStr) {
  if (!cursorStr) return null;
  const sep = cursorStr.indexOf("_");
  if (sep <= 0) return undefined;
  const ts = Number(cursorStr.slice(0, sep));
  const id = cursorStr.slice(sep + 1);
  if (!Number.isSafeInteger(ts) || ts < 0 || !validRunId(id)) return undefined;
  return { ts, id };
}

function isBlockedNativeNonCartridgeAppId(appId) {
  if (typeof appId !== "string" || !appId) return false;
  const norm = normalizeNativeAppKey(appId);
  if (norm && knownNativeNonCartridgeApps.has(norm)) return true;
  if (getRocValidatorManifestEntry(appId)?.scoring === false) return true;
  if (norm && getRocValidatorManifestEntry(norm)?.scoring === false) return true;
  return false;
}

function hasVmSystemBinding(row) {
  if (!row || typeof row !== "object") return false;
  if (typeof row.system_id === "string" && validSystemId(row.system_id)) return true;
  if (typeof row.header_json === "string" && row.header_json.length > 0) {
    try {
      const parsed = JSON.parse(row.header_json);
      if (isPlain(parsed) && isVmRunHeader(parsed, row)) return true;
    } catch {
      return false;
    }
  }
  return false;
}

function hasVerifiedScoreAuthority(row, verificationTier = row?.verification_tier) {
  if (!row || isPoolRun(row.app_id, row)) return false;
  if (scoreGame(row.app_id)) {
    return !verificationTier || verificationTier === "verified_roc" || verificationTier === "self_reported";
  }
  if (isManifestScoringRocApp(row.app_id) && verificationTier === "verified_roc") return true;
  if (
    typeof verificationTier !== "string" ||
    !VERIFIED_RUN_TIERS.has(verificationTier) ||
    verificationTier === "verified_roc"
  ) {
    return false;
  }
  const settings = extractRunSettings(row);
  if (
    isBlockedNativeNonCartridgeAppId(row.app_id) ||
    isBlockedNativeNonCartridgeAppId(resolveVerifiedSourceAppId(row)) ||
    isBlockedNativeNonCartridgeAppId(settings?.sourceAppId) ||
    isBlockedNativeNonCartridgeAppId(settings?.cartridgeId)
  ) {
    return false;
  }
  return hasVmSystemBinding(row);
}

function canExposePublicScore(row) {
  return Boolean(row && hasVerifiedScoreAuthority(row) && parseProofJson(row.proof_json, row));
}

async function syncPublicD1(env, owner, row, graphActionId = null) {
  const validProof = parseProofJson(row.proof_json, row);
  if (privateScore(env, row) || !env.GRAPH || !row.public_graph || isPoolRun(row.app_id, row) || (scoreGame(row.app_id) && !validProof)) return;
  await ensureRunsPublicD1(env.GRAPH);
  const effectiveActionId = graphActionId ?? row.graph_action_id ?? null;
  const exposeScore = canExposePublicScore(row);
  const effectiveTier =
    exposeScore && typeof row.verification_tier === "string" && VERIFIED_RUN_TIERS.has(row.verification_tier)
      ? row.verification_tier
      : (exposeScore ? "verified_roc" : "self_reported");
  const result = await env.GRAPH.prepare(`
    INSERT INTO runs_public(
      run_id, owner, app_id, app_version, build_sha256, mode_root, world_id, cabinet_id, instance_id,
      seed, settings_hash, started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
      offline, next_tick_assisted, settings_changed, restarted, trust, replayed, score, metric,
      final_state_hash, graph_action_id, header_json, updated_at,
      board_id, sort_direction, metrics_json, verification_tier, system_id, cartridge_sha256
    ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
    ON CONFLICT(run_id) DO UPDATE SET
      ended_at=excluded.ended_at,
      status=excluded.status,
      frame_count=excluded.frame_count,
      total_bytes=excluded.total_bytes,
      ticks=excluded.ticks,
      rounds=excluded.rounds,
      offline=excluded.offline,
      next_tick_assisted=excluded.next_tick_assisted,
      settings_changed=excluded.settings_changed,
      restarted=excluded.restarted,
      trust=excluded.trust,
      replayed=excluded.replayed,
      score=excluded.score,
      metric=excluded.metric,
      final_state_hash=excluded.final_state_hash,
      graph_action_id=coalesce(excluded.graph_action_id, runs_public.graph_action_id),
      header_json=excluded.header_json,
      updated_at=excluded.updated_at,
      board_id=excluded.board_id,
      sort_direction=excluded.sort_direction,
      metrics_json=excluded.metrics_json,
      verification_tier=excluded.verification_tier,
      system_id=coalesce(excluded.system_id, runs_public.system_id),
      cartridge_sha256=coalesce(excluded.cartridge_sha256, runs_public.cartridge_sha256)
    WHERE runs_public.owner=excluded.owner
      AND runs_public.frame_count<=excluded.frame_count
      AND (runs_public.replayed=0 OR excluded.replayed=1)
      AND (json_extract(runs_public.header_json, '$.scoreProof') IS NULL OR
           json_extract(runs_public.header_json, '$.scoreProof.receipt.resultId') =
           json_extract(excluded.header_json, '$.scoreProof.receipt.resultId'))
  `)
    .bind(
      row.run_id,
      owner,
      row.app_id,
      row.app_version,
      row.build_sha256,
      row.mode_root,
      row.world_id ?? null,
      row.cabinet_id ?? null,
      row.instance_id ?? null,
      row.seed,
      row.settings_hash,
      row.started_at,
      row.ended_at ?? null,
      row.status,
      row.frame_count,
      row.total_bytes,
      row.ticks,
      row.rounds,
      row.offline,
      row.next_tick_assisted,
      row.settings_changed,
      row.restarted,
      row.trust,
      row.replayed,
      exposeScore ? row.score ?? null : null,
      exposeScore ? row.metric ?? null : null,
      row.final_state_hash ?? null,
      effectiveActionId,
      // Atomically project score and receipt together, without changing the
      // original DO header that was replayed and hashed.
      validProof ? JSON.stringify({ ...JSON.parse(row.header_json), scoreProof: validProof }) : row.header_json,
      row.updated_at,
      row.board_id || DEFAULT_BOARD_ID,
      row.sort_direction === "asc" ? "asc" : "desc",
      exposeScore ? (row.metrics_json ?? null) : null,
      effectiveTier,
      row.system_id ?? null,
      row.cartridge_sha256 ?? null,
    )
    .run();
  if ((result?.meta?.changes ?? result?.changes ?? 1) === 0) {
    const existing = await env.GRAPH.prepare("SELECT owner FROM runs_public WHERE run_id = ?").bind(row.run_id).first();
    if (existing && existing.owner !== owner) return { conflict: true };
  }
  return { conflict: false };
}

async function publishGraphRunAction(requestOrigin, env, actor, row, suffix = "") {
  if (privateScore(env, row) || !env.GRAPH || !env.GRAPH_BLOBS || !actor || actor.guest) return null;
  if (isPoolRun(row.app_id, row)) return null;
  const validProof = parseProofJson(row.proof_json, row);
  if (scoreGame(row.app_id) && !validProof) return null;
  const nonceBase = /^[a-zA-Z0-9_-]{12,68}$/.test(row.run_id)
    ? row.run_id
    : "run-" + sha256HexSync(row.run_id).slice(0, 24);
  const nonce = (nonceBase + suffix).slice(0, 80);
  const summaryPayload = {
    format: "id.run.graph/v1",
    runId: row.run_id,
    appId: row.app_id,
    appVersion: row.app_version,
    buildSha256: row.build_sha256,
    modeRoot: row.mode_root,
    ...(row.world_id ? { worldId: row.world_id } : {}),
    ...(row.cabinet_id ? { cabinetId: row.cabinet_id } : {}),
    ...(row.instance_id ? { instanceId: row.instance_id } : {}),
    seed: row.seed,
    settingsHash: row.settings_hash,
    startedAt: row.started_at,
    endedAt: row.ended_at ?? null,
    frameCount: row.frame_count,
    ticks: row.ticks,
    rounds: row.rounds,
    offline: Boolean(row.offline),
    nextTickAssisted: Boolean(row.next_tick_assisted),
    settingsChanged: Boolean(row.settings_changed),
    restarted: Boolean(row.restarted),
    trust: row.trust,
    replayed: Boolean(row.replayed),
    score: canExposePublicScore(row) ? row.score ?? null : null,
    metric: canExposePublicScore(row) ? row.metric ?? null : null,
    finalStateHash: row.final_state_hash ?? null,
    runUrl: `${runsPath}/${row.run_id}`,
    ...(validProof ? { resultId: validProof.receipt.resultId } : {}),
    ...(isAnyPoolApp(row.app_id) ? { leaderboard: { disabled: true, reason: "pool_has_no_score" } } : {}),
  };
  const bodyText = JSON.stringify({
    room: "runs",
    target: "id:app/" + row.app_id,
    verb: "app.run.v1",
    nonce,
    text: canonicalRunJson(summaryPayload),
  });
  const req = new Request(requestOrigin + "/try/graph/api?details=1", {
    method: "POST",
    headers: {
      origin: requestOrigin,
      "content-type": "application/json",
      "content-length": String(utf8.encode(bodyText).length),
      "x-id-viewer": actor.id,
    },
    body: bodyText,
  });
  const res = await graphResponse(req, env, actor, () => true);
  if (!res.ok) return null;
  const data = await res.json().catch(() => null);
  return data?.action ?? data?.id ?? null;
}

async function readRunBundleFromSqlAndBucket(state, bucket, runId) {
  const { sql } = state.storage;
  const row = sql.exec("SELECT * FROM run_heads WHERE run_id = ?", runId).toArray()[0];
  if (!row) return null;
  const att = sql.exec("SELECT * FROM run_attestations WHERE run_id=?", runId).toArray()[0];
  row.generation = att?.generation ?? null;
  row.proof_json = att?.proof_json ?? null;
  row.witness = att?.witness_json ? JSON.parse(att.witness_json) : null;
  const batches = sql.exec("SELECT * FROM run_batches WHERE run_id = ? ORDER BY start_seq ASC", runId).toArray();
  const frames = [];
  for (const b of batches) {
    let rawBytes;
    if (b.r2_key) {
      const obj = await bucket.get(b.r2_key);
      if (!obj?.body || obj.size !== b.byte_length || hex(obj.checksums?.sha256) !== b.sha256) {
        throw new Error("Run batch storage verification failed.");
      }
      rawBytes = new Uint8Array(await obj.arrayBuffer());
    } else {
      const raw = b.inline_data;
      rawBytes = raw instanceof ArrayBuffer
        ? new Uint8Array(raw)
        : ArrayBuffer.isView(raw)
          ? new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength)
          : new Uint8Array(raw);
      if (rawBytes.byteLength !== b.byte_length || sha256HexSync(rawBytes) !== b.sha256) {
        throw new Error("Run batch inline verification failed.");
      }
    }
    const parsed = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(rawBytes));
    frames.push(...parsed);
  }
  row.received_at = batches.at(-1)?.created_at;
  const header = JSON.parse(row.header_json);
  header.offline = Boolean(row.offline);
  return {
    row,
    bundle: {
      format: RUN_FORMAT,
      header,
      frames,
      summary: summarizeRow(row, { forBundle: true }),
    },
  };
}

function createInterpretedRocGuest(wasmBytes, seed, { buildSha256, maxFuel = ROC_INTERPRETER_FUEL_PER_CALL } = {}) {
  const { instance } = instantiateWasmInterpreted(wasmBytes, {}, {
    fuel: maxFuel,
    maxMemoryPages: 1024,
  });
  const ex = instance.exports;
  for (const name of REQUIRED_ROC_WASM_EXPORTS) {
    if (ex[name] === undefined) {
      throw new Error(`roc-web-wasm module is missing required export "${name}"`);
    }
  }
  const version = ex.web_abi_version();
  if (version !== 1) {
    throw new Error(`unsupported roc-web-wasm ABI version: ${version} (expected 1)`);
  }
  const u64Seed = BigInt.asUintN(64, BigInt(seed));
  const model = ex.web_init(u64Seed);
  return new WebWasmApp(ex, model, {
    buildSha256: typeof buildSha256 === "string" ? buildSha256 : null,
    byteLength: wasmBytes.byteLength,
    seed: u64Seed,
  });
}

function resolveRunPlayerId(owner, header) {
  if (typeof owner === "string" && owner.trim().length > 0) return owner.trim();
  const first = Array.isArray(header?.participants) ? header.participants[0] : null;
  if (typeof first === "string" && first.trim().length > 0) return first.trim();
  if (first && typeof first === "object" && typeof first.playerId === "string" && first.playerId.trim().length > 0) {
    return first.playerId.trim();
  }
  return "local";
}

async function mintVerifiedRocReceipt({
  env,
  header,
  frames,
  appId,
  buildSha256,
  finalStateHash,
  extracted,
  owner,
  receivedAt,
  boardId,
}) {
  if (!env?.RUN_ISSUER || typeof env?.signRunReceipt !== "function") {
    return { ok: false, status: "issuer_unavailable", statusCode: 200 };
  }
  if (!hashPattern.test(buildSha256 ?? "") || !hashPattern.test(finalStateHash ?? "")) {
    return { ok: false, status: "missing_evidence", statusCode: 422 };
  }
  const playerId = resolveRunPlayerId(owner, header);
  const effectiveReceivedAt = Number.isSafeInteger(receivedAt) ? receivedAt : Date.now();
  const rawBoardId = boardId ?? header?.boardId ?? header?.settings?.boardId ?? DEFAULT_BOARD_ID;
  const effectiveBoardId = typeof rawBoardId === "string" && isValidBoardId(rawBoardId)
    ? rawBoardId
    : DEFAULT_BOARD_ID;
  const lastNowMs = frames.at(-1)?.nowMs;
  const elapsedMs =
    Number.isSafeInteger(lastNowMs) && Number.isSafeInteger(header?.startedAt)
      ? Math.max(0, lastNowMs - header.startedAt)
      : 0;
  const initialHash = frames[0]?.stateHash;
  const details = {
    format: "id.run.receipt/v1",
    issuer: env.RUN_ISSUER,
    mode: "replay",
    verificationTier: "verified_roc",
    runId: header.runId,
    appId,
    playerId,
    receivedAt: effectiveReceivedAt,
    startedAt: header.startedAt,
    buildSha256,
    validatorSha256: buildSha256,
    validatorId: `roc-manifest:${appId}`,
    abi: "id.roc-web-wasm/v1",
    ...(typeof env.VERSION === "string" && /^[0-9a-f]{40}$/.test(env.VERSION) ? { revision: env.VERSION } : {}),
    boardId: effectiveBoardId,
    sortDirection: extracted.sortDirection,
    settings: header.settings,
    settingsHash: header.settingsHash,
    elapsedMs,
    score: extracted.score,
    metric: extracted.metric,
    ...(extracted.metrics && Object.keys(extracted.metrics).length > 0 ? { metrics: extracted.metrics } : {}),
    seed: header.seed,
    ...(hashPattern.test(initialHash ?? "") ? { initialStateHash: initialHash } : {}),
    finalStateHash,
    evidenceSha256: sha256HexSync(canonicalRunJson({ header, frames })),
    replayUrl: "/try/runs/" + header.runId + "?format=html",
  };
  const resultId = sha256HexSync(canonicalRunJson(details));
  const signed = { ...details, resultId };
  try {
    const signature = await env.signRunReceipt(canonicalRunJson(signed));
    if (
      signature?.algorithm !== "Ed25519" ||
      !hashPattern.test(signature?.keyId ?? "") ||
      !/^[0-9a-f]{128}$/.test(signature?.signature ?? "")
    ) {
      return { ok: false, status: "signature_failed", statusCode: 503 };
    }
    return {
      ok: true,
      boardId: effectiveBoardId,
      receipt: { ...signed, signature },
    };
  } catch {
    return { ok: false, status: "signature_failed", statusCode: 503 };
  }
}

async function delegateRocContainerReplay(env, { appId, buildSha256, header, frames, owner }) {
  const cv = env?.CONTAINER_VERIFIER;
  if (!cv) return { kind: "unavailable" };
  try {
    if (typeof cv.verifyRocRun === "function") {
      const result = await cv.verifyRocRun({ appId, buildSha256, header, frames, owner });
      if (result === null || result === undefined) return { kind: "unavailable" };
      return { kind: "response", payload: result };
    }
    if (typeof cv.fetch === "function") {
      const resp = await cv.fetch("https://container-verifier.internal/verify-roc", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ appId, buildSha256, header, frames, owner }),
      });
      if (resp.status >= 500 || resp.status === 404) return { kind: "unavailable" };
      let parsed;
      try {
        parsed = await resp.json();
      } catch {
        return resp.ok ? { kind: "response", payload: null, malformed: true } : { kind: "unavailable" };
      }
      if (!resp.ok) {
        return {
          kind: "response",
          payload: isPlain(parsed) ? { ...parsed, ok: false } : { ok: false, status: "container_verifier_rejected" },
        };
      }
      if (parsed === null || parsed === undefined) return { kind: "unavailable" };
      return { kind: "response", payload: parsed };
    }
  } catch {
    return { kind: "unavailable" };
  }
  return { kind: "unavailable" };
}

function validateDelegatedRocReplay(delegated, { appId, runId, expectedBuildSha256 }) {
  if (!isPlain(delegated)) {
    return { ok: false, status: "invalid_container_response", error: "CONTAINER_VERIFIER returned non-object payload" };
  }
  try {
    checkSafeKeys(delegated);
  } catch {
    return { ok: false, status: "invalid_container_response", error: "CONTAINER_VERIFIER returned forbidden keys" };
  }
  if (delegated.ok === false) {
    const safeStatus =
      typeof delegated.status === "string" && /^[a-z0-9_-]{1,64}$/.test(delegated.status)
        ? delegated.status
        : "container_verifier_rejected";
    const safeError =
      typeof delegated.error === "string" && delegated.error.trim().length > 0
        ? delegated.error.slice(0, 256)
        : "CONTAINER_VERIFIER rejected Roc run replay";
    return { ok: false, status: safeStatus, error: safeError };
  }
  if (delegated.ok !== true || delegated.verified !== true) {
    return { ok: false, status: "container_verifier_rejected", error: "CONTAINER_VERIFIER did not verify Roc run replay" };
  }
  if (delegated.ended !== true) {
    return { ok: false, status: "container_replay_not_ended", error: "CONTAINER_VERIFIER replay did not reach ended state" };
  }
  if (
    typeof expectedBuildSha256 !== "string" ||
    !hashPattern.test(expectedBuildSha256) ||
    delegated.buildSha256 !== expectedBuildSha256
  ) {
    return { ok: false, status: "build_mismatch", error: "CONTAINER_VERIFIER buildSha256 missing or mismatched" };
  }
  if (delegated.appId !== undefined && delegated.appId !== appId) {
    return { ok: false, status: "app_id_mismatch", error: "CONTAINER_VERIFIER appId mismatch" };
  }
  if (delegated.runId !== undefined && delegated.runId !== runId) {
    return { ok: false, status: "run_id_mismatch", error: "CONTAINER_VERIFIER runId mismatch" };
  }
  if (typeof delegated.finalStateHash !== "string" || !hashPattern.test(delegated.finalStateHash)) {
    return { ok: false, status: "invalid_container_response", error: "CONTAINER_VERIFIER returned invalid finalStateHash" };
  }
  return { ok: true, replay: delegated };
}

export async function verifyServerRun(bundle, env, verifyContext = {}) {
  const header = bundle.header;
  const appId = header.appId;
  if (scoreGame(appId)) return verifyScore(bundle, env);
  const guard = poolGuard(appId, header);
  if (isVmRunHeader(header, bundle.row)) {
    if (isPoolRun(appId, header) || isPoolRun(bundle.row?.app_id, bundle.row)) {
      return {
        statusCode: 200,
        result: {
          ok: false,
          verified: false,
          replayed: false,
          status: "pool_excluded",
          trust: header.offline ? "offline" : "self_reported",
          verificationTier: "self_reported",
          score: null,
          metric: null,
          receipt: null,
          leaderboard: guard ?? { disabled: true, reason: "pool_has_no_score" },
        },
      };
    }
    const nativeCandidate = [appId, header?.settings?.sourceAppId, header?.settings?.cartridgeId].find((id) => {
      const norm = normalizeNativeAppKey(id);
      return norm.length > 0 && knownNativeNonCartridgeApps.has(norm);
    });
    if (nativeCandidate) {
      return {
        statusCode: 422,
        result: {
          ok: false,
          verified: false,
          replayed: false,
          status: "unsupported_system",
          trust: header.offline ? "offline" : "self_reported",
          verificationTier: "self_reported",
          score: null,
          metric: null,
          receipt: null,
          reason: `App '${nativeCandidate}' is a native non-cartridge app and cannot be verified via VM replay.`,
        },
      };
    }
    const vmRes = await verifyVmRun({
      env,
      header,
      frames: bundle.frames,
      romBytes: verifyContext.romBytes ?? null,
      untrustedRomSource: Boolean(verifyContext.untrustedRomSource),
      watchDescriptor: verifyContext.watchDescriptor ?? null,
      boardId: verifyContext.boardId ?? bundle.row?.board_id ?? null,
      maxFrames: verifyContext.maxFrames,
      verifyCheckpoints: verifyContext.verifyCheckpoints,
      hostBackend: verifyContext.hostBackend,
      allowDynamicWasm: verifyContext.allowDynamicWasm,
      allowInterpreterFallback: verifyContext.allowInterpreterFallback,
      ...(typeof verifyContext.enableTelemetry === "boolean" ? { enableTelemetry: verifyContext.enableTelemetry } : {}),
      vmCoreModules: verifyContext.vmCoreModules ?? env?.VM_CORE_MODULES ?? null,
      owner: verifyContext.owner ?? null,
      receivedAt: verifyContext.receivedAt ?? bundle.row?.received_at ?? null,
    });
    // Map core_mismatch, build_mismatch, board_mismatch, invalid_container_receipt, etc. to HTTP 422.
    const statusCode = vmRes.ok
      ? 200
      : vmRes.status === "issuer_unavailable" || vmRes.status === "signature_failed"
        ? 503
        : ["missing_rom_bytes", "requires_container_verifier", "pool_excluded", "core_module_unavailable"].includes(vmRes.status)
          ? 200
          : 422;
    return {
      statusCode,
      result: {
        ...vmRes,
        ...(vmRes.receipt ? { scoreProof: vmRes.receipt } : {}),
        ...(guard ? { leaderboard: guard } : {}),
      },
    };
  }
  const offlineOrAdjustedTrust = (res) => {
    if (res.offline || header.offline) return "offline";
    if (res.nextTickAssisted || res.settingsChanged || res.restarted) return "self_reported";
    return "verified";
  };

  const manifestEntry = getRocValidatorManifestEntry(appId);
  const isManifestScorer = Boolean(manifestEntry && manifestEntry.scoring === true && !isPoolRun(appId, header));

  let expectedBuildSha256 =
    typeof verifyContext.expectedBuildSha256 === "string" && hashPattern.test(verifyContext.expectedBuildSha256)
      ? verifyContext.expectedBuildSha256
      : (typeof env?.ROC_CATALOG_SHA256?.[appId] === "string" && hashPattern.test(env.ROC_CATALOG_SHA256[appId])
          ? env.ROC_CATALOG_SHA256[appId]
          : null);
  let wasmBytes =
    verifyContext.wasmBytes instanceof Uint8Array
      ? verifyContext.wasmBytes
      : verifyContext.wasmBytes instanceof ArrayBuffer
        ? new Uint8Array(verifyContext.wasmBytes)
        : null;
  let wasmModule = null;

  if (appId === "driftline" && verifyContext.liveModule) wasmModule = verifyContext.liveModule;
  else if (appId === "loomdeep" && verifyContext.realmModule) wasmModule = verifyContext.realmModule;
  else if (appId === "garden" && verifyContext.gardenModule) wasmModule = verifyContext.gardenModule;

  if (wasmBytes && !expectedBuildSha256) {
    expectedBuildSha256 = await computeWasmSha256(wasmBytes);
  }

  if (env?.STARTER && !verifyContext.verifyEngine && !JS_REDUCERS.has(appId)) {
    if (!expectedBuildSha256) {
      try {
        const catRes = await env.STARTER.fetch(new Request("https://starter.internal/try/player/catalog.json"));
        if (catRes.ok) {
          const list = await catRes.json().catch(() => null);
          const entry = Array.isArray(list) ? list.find((e) => e.id === appId) : null;
          if (entry?.wasmSha256 && hashPattern.test(entry.wasmSha256)) expectedBuildSha256 = entry.wasmSha256;
        }
      } catch { /* fallback to direct wasm fetch */ }
    }

    const candidateUrls = appId.includes("/")
      ? []
      : wasmModule
        ? appId === "driftline"
          ? ["/try/live/driftline.wasm", `/try/live/${appId}.wasm`, `/try/player/apps/${appId}-web.wasm`]
          : appId === "garden"
            ? ["/try/garden/rules.wasm", `/try/player/apps/${appId}-web.wasm`]
            : appId === "loomdeep"
              ? ["/try/realms/realm.wasm", `/try/realms/${appId}.wasm`, `/try/player/apps/${appId}-web.wasm`]
              : [`/try/player/apps/${appId}-web.wasm`]
        : [`/try/player/apps/${appId}-web.wasm`];

    if (!wasmBytes) {
      for (const candidatePath of candidateUrls) {
        try {
          const wasmRes = await env.STARTER.fetch(new Request("https://starter.internal" + candidatePath));
          if (wasmRes.ok) {
            const bytes = new Uint8Array(await wasmRes.arrayBuffer());
            const fetchedSha = await computeWasmSha256(bytes);
            if (expectedBuildSha256 && fetchedSha && fetchedSha !== expectedBuildSha256) {
              return {
                statusCode: 422,
                result: {
                  ok: false,
                  verified: false,
                  replayed: false,
                  status: "build_mismatch",
                  error: "Starter WASM asset digest does not match pinned catalog buildSha256",
                  expectedBuildSha256,
                  actualBuildSha256: fetchedSha,
                  ...(guard ? { leaderboard: guard } : {}),
                },
              };
            }
            if (!expectedBuildSha256 && fetchedSha) expectedBuildSha256 = fetchedSha;
            if (!wasmModule) wasmBytes = bytes;
            break;
          }
        } catch { /* optional starter wasm */ }
      }
    }
  }

  if (wasmBytes && expectedBuildSha256) {
    const actualBytesSha = await computeWasmSha256(wasmBytes);
    if (actualBytesSha && actualBytesSha !== expectedBuildSha256) {
      return {
        statusCode: 422,
        result: {
          ok: false,
          verified: false,
          replayed: false,
          status: "build_mismatch",
          error: "WASM binary SHA-256 mismatch",
          expectedBuildSha256,
          actualBuildSha256: actualBytesSha,
          ...(guard ? { leaderboard: guard } : {}),
        },
      };
    }
  }

  const jsReducer = JS_REDUCERS.get(appId);
  const expectedJsBuild = !verifyContext.verifyEngine && jsReducer?.build !== undefined
    ? `${appId}-${jsReducer.build}`
    : null;
  const effectiveExpectedBuild = expectedBuildSha256 ?? expectedJsBuild;
  const buildConfirmed = Boolean(effectiveExpectedBuild || typeof verifyContext.verifyEngine === "function");

  if (
    (effectiveExpectedBuild && header.buildSha256 !== effectiveExpectedBuild) ||
    ((wasmModule || wasmBytes) && !hashPattern.test(header.buildSha256))
  ) {
    return {
      statusCode: 422,
      result: {
        ok: false,
        verified: false,
        replayed: false,
        status: "build_mismatch",
        error: "Build SHA-256 mismatch",
        ...(effectiveExpectedBuild ? { expectedBuildSha256: effectiveExpectedBuild } : {}),
        actualBuildSha256: header.buildSha256,
        ...(guard ? { leaderboard: guard } : {}),
      },
    };
  }

  let createGuest = null;
  let maxSteps = 4096;
  let executionBackend = "native_wasm";
  let delegatedReplay = null;

  if (typeof verifyContext.verifyEngine === "function") {
    const engine = await verifyContext.verifyEngine(header, bundle);
    if (engine) {
      createGuest = engine.createGuest;
      maxSteps = engine.maxSteps ?? 4096;
    }
  } else if (JS_REDUCERS.has(appId)) {
    const reducer = JS_REDUCERS.get(appId);
    createGuest = () => reducer;
    maxSteps = 32768;
    executionBackend = "js_reducer";
  } else if (wasmModule) {
    createGuest = (seed) => WebWasmApp.fromModule(wasmModule, seed, { buildSha256: expectedBuildSha256 ?? header.buildSha256 });
  } else if (wasmBytes) {
    const dynamicAllowed =
      verifyContext.allowDynamicWasm !== false &&
      verifyContext.hostBackend !== "workerd" &&
      verifyContext.hostBackend !== "workerd-container-only";
    let compileErr = null;
    if (dynamicAllowed) {
      try {
        const compiled = await WebAssembly.compile(wasmBytes);
        if (WebAssembly.Module.imports(compiled).length !== 0) {
          return {
            statusCode: 422,
            result: {
              ok: false,
              verified: false,
              replayed: false,
              status: "unsafe_guest_module",
              error: "Roc guest WASM module must declare 0 imports",
              ...(guard ? { leaderboard: guard } : {}),
            },
          };
        }
        createGuest = (seed) => WebWasmApp.fromModule(compiled, seed, { buildSha256: expectedBuildSha256, byteLength: wasmBytes.byteLength });
      } catch (err) {
        compileErr = err;
      }
    } else {
      compileErr = Object.assign(new Error("Dynamic WebAssembly compilation disabled in workerd"), { name: "CompileError" });
    }

    if (!createGuest && isManifestScorer) {
      // In workerd when dynamic WebAssembly.compile is unavailable:
      // 1) Try env.CONTAINER_VERIFIER.verifyRocRun(...) first if bound.
      if (env?.CONTAINER_VERIFIER) {
        const delegatedOutcome = await delegateRocContainerReplay(env, {
          appId,
          buildSha256: expectedBuildSha256,
          header,
          frames: bundle.frames,
          owner: verifyContext.owner ?? null,
        });
        if (delegatedOutcome.kind === "response") {
          const checked = delegatedOutcome.malformed
            ? { ok: false, status: "invalid_container_response", error: "Malformed CONTAINER_VERIFIER response" }
            : validateDelegatedRocReplay(delegatedOutcome.payload, {
                appId,
                runId: header.runId,
                expectedBuildSha256,
              });
          if (!checked.ok) {
            return {
              statusCode: 422,
              result: {
                ok: false,
                verified: false,
                replayed: false,
                status: checked.status,
                error: checked.error,
                trust: header.offline ? "offline" : "self_reported",
                verificationTier: "self_reported",
                score: null,
                metric: null,
                receipt: null,
                executionBackend: "container_verifier",
                ...(guard ? { leaderboard: guard } : {}),
              },
            };
          }
          delegatedReplay = checked.replay;
          executionBackend = "container_verifier";
        }
      }
      // 2) Automatically fall back to pure-ESM platforms/wasm-interpreter.mjs inside workerd
      //    only when CONTAINER_VERIFIER is unbound/unavailable and caller did not opt out
      //    (allowInterpreterFallback: false / workerd-container-only).
      if (
        !delegatedReplay &&
        verifyContext.allowInterpreterFallback !== false &&
        verifyContext.hostBackend !== "workerd-container-only"
      ) {
        const bytesSnapshot = wasmBytes;
        const shaSnapshot = expectedBuildSha256;
        createGuest = (seed) => createInterpretedRocGuest(bytesSnapshot, seed, { buildSha256: shaSnapshot });
        executionBackend = "wasm_interpreter";
      }
    }

    if (!createGuest && !delegatedReplay) {
      const structural = await verifyRunTranscript(bundle, {
        expectedBuildSha256: expectedBuildSha256 ?? undefined,
        yieldAsync: false,
      });
      if (!structural.ok) {
        return {
          statusCode: 422,
          result: { ...structural, ...(guard ? { leaderboard: guard } : {}) },
        };
      }
      const trust = structural.offline ? "offline" : "self_reported";
      return {
        statusCode: 200,
        result: {
          ok: true,
          verified: false,
          replayed: false,
          structureOk: true,
          buildMatched: true,
          status: "unverified_wasm_worker_limit",
          reason: compileErr?.name === "CompileError" ? "wasm_not_precompiled_in_worker" : "wasm_compile_unavailable",
          trust,
          nextTickAssisted: structural.nextTickAssisted,
          adjusted: structural.settingsChanged || structural.restarted,
          offline: structural.offline,
          ...(guard ? { leaderboard: guard } : {}),
        },
      };
    }
  }

  if (!createGuest && !delegatedReplay) {
    const structural = await verifyRunTranscript(bundle, {
      expectedBuildSha256: expectedBuildSha256 ?? undefined,
      yieldAsync: false,
    });
    if (!structural.ok) {
      return { statusCode: 422, result: { ...structural, ...(guard ? { leaderboard: guard } : {}) } };
    }
    return {
      statusCode: 200,
      result: {
        ok: true,
        verified: false,
        replayed: false,
        structureOk: true,
        status: "unverified_no_server_engine",
        trust: structural.offline ? "offline" : "self_reported",
        nextTickAssisted: structural.nextTickAssisted,
        adjusted: structural.settingsChanged || structural.restarted,
        offline: structural.offline,
        ...(guard ? { leaderboard: guard } : {}),
      },
    };
  }

  const res = delegatedReplay
    ? delegatedReplay
    : await verifyRunTranscript(bundle, {
        expectedBuildSha256: expectedBuildSha256 ?? undefined,
        createGuest,
        maxSteps,
        // No wall-clock budget: the verdict must depend on the transcript alone.
        // workerd freezes performance.now() during synchronous work, so a CPU
        // budget never trips there, and under Node it tripped only when the host
        // was busy, turning the same run unverified (#27951 item 8). maxSteps
        // bounds the work deterministically; the platform's own CPU limit is the
        // backstop for a guest that stalls inside one step.
        yieldAsync: false,
      });

  if (!res.ok) {
    return {
      statusCode: 422,
      result: {
        ...res,
        ...(guard ? { leaderboard: guard } : {}),
      },
    };
  }
  if (
    res.status === "partial_budget" ||
    res.status === "restored_snapshot_continuation" ||
    res.status === "incomplete"
  ) {
    return {
      statusCode: 200,
      result: {
        ok: true,
        verified: false,
        replayed: false,
        status: res.status,
        ...(res.verifiedUpToSeq !== undefined ? { verifiedUpToSeq: res.verifiedUpToSeq } : {}),
        trust: res.offline ? "offline" : "self_reported",
        ...(res.reason ? { reason: res.reason } : {}),
        ...(guard ? { leaderboard: guard } : {}),
      },
    };
  }

  if (isManifestScorer) {
    if (res.verified !== true || res.ended !== true) {
      return {
        statusCode: 200,
        result: {
          ok: true,
          verified: false,
          replayed: Boolean(res.replayed),
          buildMatched: Boolean(buildConfirmed),
          status: res.ended !== true ? "incomplete" : (res.status || "unverified"),
          reason: res.ended !== true ? "replay_not_ended" : "replay_unverified",
          trust: res.offline || header.offline ? "offline" : "self_reported",
          verificationTier: "self_reported",
          score: null,
          metric: null,
          receipt: null,
          updates: res.updates,
          ticks: res.ticks,
          rounds: res.rounds,
          nextTickAssisted: Boolean(res.nextTickAssisted),
          adjusted: Boolean(res.settingsChanged || res.restarted),
          offline: Boolean(res.offline || header.offline),
          finalStateHash: res.finalStateHash ?? null,
          executionBackend,
          ...(guard ? { leaderboard: guard } : {}),
        },
      };
    }

    if (!buildConfirmed || !hashPattern.test(expectedBuildSha256 ?? header.buildSha256 ?? "")) {
      return {
        statusCode: 200,
        result: {
          ok: true,
          verified: false,
          replayed: true,
          buildMatched: false,
          status: "unverified_build_hash",
          trust: res.offline || header.offline ? "offline" : "self_reported",
          verificationTier: "self_reported",
          score: null,
          metric: null,
          receipt: null,
          updates: res.updates,
          ticks: res.ticks,
          rounds: res.rounds,
          nextTickAssisted: Boolean(res.nextTickAssisted),
          adjusted: Boolean(res.settingsChanged || res.restarted),
          offline: Boolean(res.offline || header.offline),
          finalStateHash: res.finalStateHash,
          ...(guard ? { leaderboard: guard } : {}),
        },
      };
    }

    const extracted = extractVerifiedRocScore(appId, res.records, res, header, manifestEntry);
    if (!extracted.ok) {
      return {
        statusCode: 200,
        result: {
          ok: true,
          verified: false,
          replayed: true,
          buildMatched: true,
          status: "ineligible_practice",
          reason: extracted.reason,
          trust: res.offline || header.offline ? "offline" : "self_reported",
          verificationTier: "self_reported",
          score: null,
          metric: null,
          receipt: null,
          updates: res.updates,
          ticks: res.ticks,
          rounds: res.rounds,
          nextTickAssisted: Boolean(res.nextTickAssisted),
          adjusted: Boolean(res.settingsChanged || res.restarted),
          offline: Boolean(res.offline || header.offline),
          finalStateHash: res.finalStateHash,
          executionBackend,
          ...(guard ? { leaderboard: guard } : {}),
        },
      };
    }

    const pinnedSha = expectedBuildSha256 ?? header.buildSha256;
    const minted = await mintVerifiedRocReceipt({
      env,
      header,
      frames: bundle.frames,
      appId,
      buildSha256: pinnedSha,
      finalStateHash: res.finalStateHash,
      extracted,
      owner: verifyContext.owner ?? null,
      receivedAt: verifyContext.receivedAt ?? bundle.row?.received_at ?? null,
      boardId: verifyContext.boardId ?? bundle.row?.board_id ?? null,
    });
    if (!minted.ok) {
      return {
        statusCode: minted.statusCode,
        result: {
          ok: minted.statusCode === 200,
          verified: false,
          replayed: true,
          buildMatched: true,
          status: minted.status,
          trust: res.offline || header.offline ? "offline" : "self_reported",
          verificationTier: "self_reported",
          score: null,
          metric: null,
          receipt: null,
          updates: res.updates,
          ticks: res.ticks,
          rounds: res.rounds,
          nextTickAssisted: false,
          adjusted: false,
          offline: Boolean(res.offline || header.offline),
          finalStateHash: res.finalStateHash,
          executionBackend,
          ...(guard ? { leaderboard: guard } : {}),
        },
      };
    }

    return {
      statusCode: 200,
      result: {
        ok: true,
        verified: true,
        replayed: true,
        buildMatched: true,
        status: "verified",
        trust: "verified",
        verificationTier: "verified_roc",
        boardId: minted.boardId,
        sortDirection: extracted.sortDirection,
        updates: res.updates,
        ticks: res.ticks,
        rounds: res.rounds,
        nextTickAssisted: false,
        adjusted: false,
        offline: Boolean(res.offline || header.offline),
        finalStateHash: res.finalStateHash,
        score: extracted.score,
        metric: extracted.metric,
        metrics: extracted.metrics,
        receipt: minted.receipt,
        scoreProof: minted.receipt,
        executionBackend,
        ...(guard ? { leaderboard: guard } : {}),
      },
    };
  }

  const trust = offlineOrAdjustedTrust(res);
  const isVerified = buildConfirmed && trust === "verified";
  const effectiveTrust = isVerified ? "verified" : (res.offline || header.offline ? "offline" : "self_reported");
  const status = isVerified
    ? "verified"
    : !buildConfirmed
      ? "unverified_build_hash"
      : effectiveTrust === "offline"
        ? "offline_replayed"
        : "self_reported";
  // Legacy replay success is a transcript check only. No unregistered
  // adapter may turn an arbitrary records.score field into a ranked result.
  const score = null;
  const metric = null;
  return {
    statusCode: 200,
    result: {
      ok: true,
      verified: isVerified,
      replayed: true,
      buildMatched: buildConfirmed,
      status,
      trust: effectiveTrust,
      updates: res.updates,
      ticks: res.ticks,
      rounds: res.rounds,
      nextTickAssisted: res.nextTickAssisted,
      adjusted: res.settingsChanged || res.restarted,
      offline: res.offline,
      finalStateHash: res.finalStateHash,
      score,
      metric,
      ...(guard ? { leaderboard: guard } : {}),
    },
  };
}

export async function serveRuns(state, env, request) {
  const owner = request.headers.get("x-runs-owner");
  if (!validOwner(owner) || !env.STORE || state.id.toString() !== tenantId(env.STORE, owner).toString()) {
    return fail(404, "Unknown run owner.");
  }
  const bucket = env.GRAPH_BLOBS;
  const { storage } = state;
  const { sql } = storage;
  createDoTables(sql);

  const payload = await request.json().catch(() => null);
  if (!isPlain(payload)) return fail(400, "Invalid internal run command.");
  const op = payload.op;

  if (op === "start") {
    if (!admitDoRate(sql, payload.headerBytes ?? 0)) return fail(429, "Rate limit exceeded.");
    let parsed;
    try { parsed = validateStartHeader(payload.body); } catch (e) { return fail(400, e.message); }
    const { header, headerJson, headerBytes, pinned, boardId, sortDirection, systemId, cartridgeSha256 } = parsed;
    let txResult;
    try {
      txResult = storage.transactionSync(() => {
        const existing = sql
          .exec("SELECT h.*, a.proof_json FROM run_heads h LEFT JOIN run_attestations a ON a.run_id = h.run_id WHERE h.run_id = ?", header.runId)
          .toArray()[0];
        if (existing) {
          // A fresh export marks the run offline as soon as any recorded
          // frame goes offline. Allow an explicit resume of the original
          // online header, without rewriting it or the recorded trust tier.
          // Offline frames still set the sticky bit in advanceHeadState.
          const resumingOnlineStart = payload.body.resumeOffline === true && header.offline &&
            existing.header_json === canonicalRunJson({ ...header, offline: false });
          if ((existing.header_json === headerJson || resumingOnlineStart) &&
              Boolean(existing.pinned) === Boolean(pinned)) {
            return { ok: true, duplicate: true, run: summarizeRow(existing), row: existing, evictedRunIds: [], retiredR2: false };
          }
          return { conflict: true };
        }
        const ev = evictOldestRunsIfNeeded(sql, 1, headerBytes, owner);
        const now = Date.now();
        sql.exec(
          `INSERT INTO run_heads(
            run_id, app_id, app_version, build_sha256, mode_root, world_id, cabinet_id, instance_id,
            seed, settings_hash, started_at, ended_at, status, last_mode, next_seq, last_now_ms,
            frame_count, total_bytes, updates, ticks, rounds, offline, next_tick_assisted,
            settings_changed, restarted, pinned, public_graph, private_archive, trust, replayed,
            score, metric, final_state_hash, graph_action_id, header_json, updated_at,
            board_id, sort_direction, metrics_json, verification_tier, system_id, cartridge_sha256
          ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)`,
          header.runId,
          header.appId,
          header.appVersion,
          header.buildSha256,
          header.modeRoot,
          header.worldId ?? null,
          header.cabinetId ?? null,
          header.instanceId ?? null,
          header.seed,
          header.settingsHash,
          header.startedAt,
          null,
          "active",
          "awaiting_start",
          1,
          null,
          0,
          headerBytes,
          0,
          0,
          1,
          Number(header.offline),
          0,
          0,
          0,
          Number(pinned),
          Number(header.consent.publicGraph),
          Number(header.consent.privateArchive),
          header.offline ? "offline" : "self_reported",
          0,
          null,
          null,
          null,
          null,
          headerJson,
          now,
          boardId,
          sortDirection,
          null,
          "self_reported",
          systemId,
          cartridgeSha256,
        );
        sql.exec("UPDATE run_usage SET runs = runs + 1, bytes = bytes + ? WHERE slot = 1", headerBytes);
        const witness = payload.body.liveWitness === true && !header.offline && scoreGame(header.appId)
          ? beginWitness(now) : null;
        sql.exec("INSERT INTO run_attestations VALUES (?, ?, ?, NULL)",
          header.runId, crypto.randomUUID(), witness ? JSON.stringify(witness) : null);
        const inserted = sql.exec("SELECT * FROM run_heads WHERE run_id = ?", header.runId).toArray()[0];
        return {
          ok: true,
          ...(witness ? { witnessToken: witness.token } : {}),
          run: summarizeRow(inserted),
          row: inserted,
          evictedRunIds: ev.evictedRunIds,
          retiredR2: ev.retiredR2,
        };
      });
    } catch (e) {
      if (e instanceof QuotaExceededError) return fail(413, e.message);
      throw e;
    }
    if (txResult.conflict) return fail(409, "Run ID already exists with a different header.");
    if (txResult.retiredR2) await scheduleRunsAlarm(storage);
    return jsonReply({
      ok: true,
      ...(txResult.duplicate ? { duplicate: true } : {}),
      ...(txResult.witnessToken ? { witnessToken: txResult.witnessToken } : {}),
      run: txResult.run,
      ...(txResult.row ? { row: txResult.row } : {}),
      ...(txResult.evictedRunIds?.length ? { evictedRunIds: txResult.evictedRunIds } : {}),
    });
  }

  if (op === "frames") {
    const runId = payload.runId;
    if (!validRunId(runId)) return fail(400, "Invalid runId.");
    let batch;
    try { batch = normalizeBatchFrames(payload.body); } catch (e) { return fail(e.status || 400, e.message); }
    if (!admitDoRate(sql, batch.bytes.length)) return fail(429, "Rate limit exceeded.");

    const existingHead = sql
      .exec("SELECT h.*, a.proof_json FROM run_heads h LEFT JOIN run_attestations a ON a.run_id = h.run_id WHERE h.run_id = ?", runId)
      .toArray()[0];
    if (!existingHead) return fail(404, "Run not found.");
    const startSeq = batch.frames[0].seq;
    const endSeq = batch.frames.at(-1).seq;

    if (startSeq < existingHead.next_seq) {
      const prior = sql
        .exec("SELECT end_seq, sha256 FROM run_batches WHERE run_id = ? AND start_seq = ?", runId, startSeq)
        .toArray()[0];
      if (prior && prior.end_seq === endSeq && prior.sha256 === batch.sha256) {
        return jsonReply({ ok: true, duplicate: true, nextSeq: existingHead.next_seq, run: summarizeRow(existingHead), row: existingHead });
      }
      return fail(409, "Conflicting frames for already-committed sequence.", { expectedSeq: existingHead.next_seq });
    }
    if (startSeq > existingHead.next_seq) {
      return fail(409, "Sequence gap in run frames.", { expectedSeq: existingHead.next_seq, receivedSeq: startSeq });
    }
    if (existingHead.status === "ended") return fail(409, "Run has already ended.");
    if (existingHead.frame_count + batch.frames.length > RUN_MAX_FRAMES || existingHead.total_bytes + batch.bytes.length > RUN_MAX_BYTES) {
      return fail(413, "Run exceeds 32,768 frames or 16 MiB limit.");
    }

    const useR2 = batch.bytes.length > INLINE_BATCH_LIMIT;
    let r2Key = null;
    if (useR2) {
      if (!bucket) return fail(503, "Blob storage unavailable.");
      await scheduleRunsAlarm(storage);
      const { n, bytes: stagedBytes } = sql
        .exec("SELECT count(*) n, coalesce(sum(size),0) bytes FROM run_retired")
        .toArray()[0];
      if (n >= 256 || stagedBytes + batch.bytes.length > 128 * 1024 * 1024) {
        return fail(429, "Finishing previous batch uploads. Retry shortly.");
      }
      r2Key = r2BatchKey(state, runId, startSeq, batch.sha256);
      sql.exec("INSERT OR REPLACE INTO run_retired VALUES(?,?,?)", r2Key, batch.bytes.length, Date.now() + 1800000);
      const shaBuf = Uint8Array.from(batch.sha256.match(/../g), (h) => parseInt(h, 16)).buffer;
      try {
        const obj = await bucket.put(r2Key, batch.bytes, { sha256: shaBuf });
        if (!obj || obj.size !== batch.bytes.length || hex(obj.checksums?.sha256) !== batch.sha256) {
          return fail(503, "Failed to verify staged batch upload.");
        }
      } catch {
        sql.exec("UPDATE run_retired SET expires = 0 WHERE r2_key = ?", r2Key);
        return fail(503, "Blob storage write failed.");
      }
    }

    let txOut;
    try {
      txOut = storage.transactionSync(() => {
        const head = sql
          .exec("SELECT h.*, a.proof_json FROM run_heads h LEFT JOIN run_attestations a ON a.run_id = h.run_id WHERE h.run_id = ?", runId)
          .toArray()[0];
        if (!head) return { failStatus: 404, failMsg: "Run not found." };
        if (startSeq < head.next_seq) {
          const prior = sql
            .exec("SELECT end_seq, sha256 FROM run_batches WHERE run_id = ? AND start_seq = ?", runId, startSeq)
            .toArray()[0];
          if (prior && prior.end_seq === endSeq && prior.sha256 === batch.sha256) {
            if (useR2 && r2Key) sql.exec("DELETE FROM run_retired WHERE r2_key = ?", r2Key);
            return { ok: true, duplicate: true, nextSeq: head.next_seq, run: summarizeRow(head), row: head };
          }
          return { failStatus: 409, failMsg: "Concurrent frames conflict.", failExtra: { expectedSeq: head.next_seq } };
        }
        if (startSeq !== head.next_seq) return { failStatus: 409, failMsg: "Sequence mismatch.", failExtra: { expectedSeq: head.next_seq } };
        if (head.status === "ended") return { failStatus: 409, failMsg: "Run has already ended." };
        if (head.frame_count + batch.frames.length > RUN_MAX_FRAMES || head.total_bytes + batch.bytes.length > RUN_MAX_BYTES) {
          return { failStatus: 413, failMsg: "Run exceeds frame or byte limit." };
        }

        const nextState = advanceHeadState(head, batch.frames);
        if (nextState.error) return { failStatus: nextState.status, failMsg: nextState.error };

        if (useR2) {
          const lease = sql
            .exec("DELETE FROM run_retired WHERE r2_key = ? AND expires > ? RETURNING r2_key", r2Key, Date.now())
            .toArray();
          if (!lease.length) return { failStatus: 503, failMsg: "Batch lease expired." };
        }

        const ev = evictOldestRunsIfNeeded(sql, 0, batch.bytes.length, owner);

        const now = Date.now();
        sql.exec(
          "INSERT INTO run_batches VALUES(?,?,?,?,?,?,?,?)",
          runId,
          startSeq,
          endSeq,
          batch.bytes.length,
          batch.sha256,
          useR2 ? r2Key : null,
          useR2 ? null : batch.bytes.slice().buffer,
          now,
        );
        sql.exec(
          `UPDATE run_heads SET
            ended_at=?, status=?, last_mode=?, next_seq=?, last_now_ms=?,
            frame_count=frame_count+?, total_bytes=total_bytes+?, updates=?, ticks=?, rounds=?,
            offline=?, next_tick_assisted=?, settings_changed=?, restarted=?, trust=?,
            score=?, metric=?, final_state_hash=?, updated_at=?
          WHERE run_id=?`,
          nextState.endedAt ?? null,
          nextState.status,
          nextState.lifecycle,
          endSeq + 1,
          nextState.lastNowMs ?? null,
          batch.frames.length,
          batch.bytes.length,
          nextState.updates,
          nextState.ticks,
          nextState.rounds,
          Number(nextState.offline),
          Number(nextState.nextTickAssisted),
          Number(nextState.settingsChanged),
          Number(nextState.restarted),
          nextState.trust,
          nextState.score ?? null,
          nextState.metric ?? null,
          nextState.finalStateHash ?? null,
          now,
          runId,
        );
        sql.exec("UPDATE run_usage SET bytes = bytes + ? WHERE slot = 1", batch.bytes.length);
        const observed = sql.exec("SELECT witness_json FROM run_attestations WHERE run_id=?", runId).toArray()[0];
        const witness = observed?.witness_json ? advanceWitness(JSON.parse(observed.witness_json),
          payload.body.witnessToken, batch.frames, now, head.started_at) : null;
        if (observed?.witness_json) sql.exec("UPDATE run_attestations SET witness_json=? WHERE run_id=?",
          witness ? JSON.stringify(witness) : null, runId);
        const updated = sql
          .exec("SELECT h.*, a.proof_json FROM run_heads h LEFT JOIN run_attestations a ON a.run_id = h.run_id WHERE h.run_id = ?", runId)
          .toArray()[0];
        return {
          ok: true,
          ...(witness && updated.status !== "ended" ? { witnessToken: witness.token } : {}),
          nextSeq: updated.next_seq,
          run: summarizeRow(updated),
          row: updated,
          justEnded: head.status !== "ended" && updated.status === "ended",
          evictedRunIds: ev.evictedRunIds,
          retiredR2: ev.retiredR2,
        };
      });
    } catch (e) {
      if (r2Key) sql.exec("UPDATE run_retired SET expires = 0 WHERE r2_key = ?", r2Key);
      if (e instanceof QuotaExceededError) return fail(413, e.message);
      throw e;
    } finally {
      if (r2Key && (!txOut || txOut.failStatus)) {
        sql.exec("UPDATE run_retired SET expires = 0 WHERE r2_key = ?", r2Key);
      }
    }
    if (txOut.failStatus) return fail(txOut.failStatus, txOut.failMsg, txOut.failExtra);
    if (txOut.retiredR2) await scheduleRunsAlarm(storage);
    return jsonReply({
      ok: true,
      ...(txOut.duplicate ? { duplicate: true } : {}),
      ...(txOut.witnessToken ? { witnessToken: txOut.witnessToken } : {}),
      nextSeq: txOut.nextSeq,
      run: txOut.run,
      row: txOut.row,
      ...(txOut.justEnded !== undefined ? { justEnded: txOut.justEnded } : {}),
      ...(txOut.evictedRunIds?.length ? { evictedRunIds: txOut.evictedRunIds } : {}),
    });
  }

  if (op === "list_mine") {
    const limit = Math.min(Math.max(1, Number(payload.limit) || 25), 50);
    const cursor = parseCursor(payload.before);
    if (cursor === undefined) return fail(400, "Invalid pagination cursor.");
    const args = [];
    let where = "1=1";
    if (payload.appId) {
      const scopeMatch = appScopeSqlClause(payload.appId);
      where += ` AND ${scopeMatch.sql}`;
      args.push(...scopeMatch.args);
    }
    if (payload.worldId) {
      where += " AND world_id = ?";
      args.push(payload.worldId);
    }
    if (payload.boardId) {
      where += " AND board_id = ?";
      args.push(payload.boardId);
    }
    if (payload.systemId) {
      where += " AND system_id = ?";
      args.push(payload.systemId);
    }
    if (cursor) {
      where += " AND (started_at < ? OR (started_at = ? AND run_id < ?))";
      args.push(cursor.ts, cursor.ts, cursor.id);
    }
    const rows = sql
      .exec(`SELECT run_heads.*, proof_json, generation FROM run_heads LEFT JOIN run_attestations USING(run_id) WHERE ${where} ORDER BY started_at DESC, run_id DESC LIMIT ?`, ...args, limit + 1)
      .toArray();
    const hasMore = rows.length > limit;
    const pageRows = rows
      .slice(0, limit)
      .filter((r) => !payload.appId || rowMatchesAppScope(r, payload.appId, { allowOwnPoolScope: true }));
    const last = pageRows.at(-1);
    return jsonReply({
      items: pageRows.map(r => ({
        ...summarizeRow({ ...r, owner }, { allowPoolSourceAppId: true }),
        ...(payload.history && r.private_archive && r.status === "ended" && r.generation
          ? { historyGeneration: r.generation } : {}),
      })),
      nextCursor: hasMore && last ? `${last.started_at}_${last.run_id}` : null,
      ...(payload.appId && poolGuard(payload.appId) ? { leaderboard: poolGuard(payload.appId) } : {}),
    });
  }

  if (op === "history_binding" || (op === "read_bundle" && payload.historyGeneration !== undefined)) {
    if (!validRunId(payload.runId)) return fail(400, "Invalid runId.");
    const row = sql.exec(`SELECT generation, app_id AS appId, app_version AS appVersion,
      build_sha256 AS buildSha256, frame_count AS frameCount, total_bytes AS totalBytes
      FROM run_heads JOIN run_attestations USING(run_id)
      WHERE run_id=? AND private_archive=1 AND status='ended'`, payload.runId).toArray()[0];
    if (!row?.generation) return fail(404, "Run not found.");
    if (op === "history_binding") return jsonReply(row);
    if (payload.historyGeneration !== row.generation) return fail(409, "Run changed.");
  }

  if (op === "read_rom_binding") {
    if (!validRunId(payload.runId)) return fail(400, "Invalid runId.");
    const row = sql
      .exec("SELECT run_id, app_id, cartridge_sha256, header_json FROM run_heads WHERE run_id = ?", payload.runId)
      .toArray()[0];
    if (!row) return fail(404, "Run not found.");
    let pinnedSha = typeof row.cartridge_sha256 === "string" ? row.cartridge_sha256.trim().toLowerCase() : "";
    if (!hashPattern.test(pinnedSha) && typeof row.header_json === "string") {
      try {
        const parsed = JSON.parse(row.header_json);
        const candidate = parsed?.settings?.cartridgeSha256 ?? parsed?.cartridgeSha256 ?? "";
        if (typeof candidate === "string") pinnedSha = candidate.trim().toLowerCase();
      } catch {
        pinnedSha = "";
      }
    }
    return jsonReply({
      ok: true,
      runId: row.run_id,
      appId: row.app_id,
      cartridgeSha256: hashPattern.test(pinnedSha) ? pinnedSha : null,
    });
  }

  if (op === "read_bundle") {
    if (!validRunId(payload.runId)) return fail(400, "Invalid runId.");
    let data;
    try {
      data = await readRunBundleFromSqlAndBucket(state, bucket, payload.runId);
    } catch (e) {
      return fail(503, e.message);
    }
    if (!data) return fail(404, "Run not found.");
    // Public consent is necessary but disclosure can only be checked on
    // the complete transcript. Never expose a partially uploaded solo run.
    if (payload.publicOnly && (privateScore(env, data.row) || !data.row.public_graph ||
        (scoreGame(data.row.app_id) && !parseProofJson(data.row.proof_json, data.row)))) return fail(404, "Run not found.");
    return jsonReply({
      ...data.bundle,
      row: data.row,
    });
  }

  if (op === "mark_verified") {
    if (!validRunId(payload.runId)) return fail(400, "Invalid runId.");
    const row = sql.exec("SELECT * FROM run_heads WHERE run_id = ?", payload.runId).toArray()[0];
    if (!row) return fail(404, "Run not found.");
    const att = sql.exec("SELECT * FROM run_attestations WHERE run_id=?", payload.runId).toArray()[0];
    if (row.status !== "ended" || (att?.generation ?? null) !== payload.generation)
      return fail(409, "Run changed during verification.");
    const isPool = isPoolRun(row.app_id, row);
    if (!isPool && parseProofJson(att?.proof_json, row)) {
      row.proof_json = att.proof_json;
      return jsonReply({ ok: true, run: summarizeRow(row), row });
    }
    const now = Date.now();
    const isReplayed = Boolean(payload.replayed);
    const validProof = !isPool && hasProofReceipt(payload.proof, row);
    const nextSystemId = validSystemId(payload.systemId) ? payload.systemId : null;
    const rowWithSystem = nextSystemId && !row.system_id ? { ...row, system_id: nextSystemId } : row;
    let candidateTier = "self_reported";
    if (!isPool && isReplayed && validProof) {
      if (typeof payload.verificationTier === "string" && VERIFIED_RUN_TIERS.has(payload.verificationTier)) {
        candidateTier = payload.verificationTier;
      } else if (scoreGame(row.app_id) || isManifestScoringRocApp(row.app_id)) {
        candidateTier = "verified_roc";
      }
    }
    const rawTrust =
      typeof payload.trust === "string" && ALLOWED_RUN_TRUST.has(payload.trust)
        ? payload.trust
        : (row.offline ? "offline" : "self_reported");
    const nextTrust = isPool
      ? (row.offline || rawTrust === "offline" ? "offline" : "self_reported")
      : rawTrust;
    const allowScore = !isPool && hasVerifiedScoreAuthority(rowWithSystem, candidateTier) && isReplayed && validProof;
    const nextTier = allowScore ? candidateTier : "self_reported";
    const nextScore = allowScore ? (payload.score ?? null) : null;
    const nextMetric = allowScore ? (payload.metric ?? null) : null;
    let nextMetricsJson = null;
    if (allowScore && isPlain(payload.metrics)) {
      try {
        checkSafeKeys(payload.metrics);
        const serialized = canonicalRunJson(payload.metrics);
        if (utf8.encode(serialized).length <= 8192) nextMetricsJson = serialized;
      } catch {
        nextMetricsJson = null;
      }
    }
    const nextBoardId = typeof payload.boardId === "string" && isValidBoardId(payload.boardId) ? payload.boardId : null;
    const nextSortDirection = payload.sortDirection === "asc" || payload.sortDirection === "desc" ? payload.sortDirection : null;
    const nextCartSha = typeof payload.cartridgeSha256 === "string" && hashPattern.test(payload.cartridgeSha256)
      ? payload.cartridgeSha256
      : null;
    storage.transactionSync(() => {
      if (allowScore) {
        sql.exec(`INSERT INTO run_attestations(run_id, generation, proof_json) VALUES (?, ?, ?)
          ON CONFLICT(run_id) DO UPDATE SET proof_json=excluded.proof_json`,
          payload.runId, crypto.randomUUID(), JSON.stringify(payload.proof));
      }
      sql.exec(
        `UPDATE run_heads SET
          trust = ?, replayed = ?, score = ?, metric = ?,
          final_state_hash = coalesce(?, final_state_hash),
          graph_action_id = coalesce(?, graph_action_id),
          board_id = coalesce(?, board_id),
          sort_direction = coalesce(?, sort_direction),
          metrics_json = ?,
          verification_tier = ?,
          system_id = coalesce(?, system_id),
          cartridge_sha256 = coalesce(?, cartridge_sha256),
          updated_at = ?
        WHERE run_id = ?`,
        nextTrust,
        Number(isReplayed),
        nextScore,
        nextMetric,
        payload.finalStateHash ?? null,
        payload.graphActionId ?? null,
        nextBoardId,
        nextSortDirection,
        nextMetricsJson,
        nextTier,
        nextSystemId,
        nextCartSha,
        now,
        payload.runId,
      );
    });
    const updated = sql.exec("SELECT run_heads.*, proof_json FROM run_heads LEFT JOIN run_attestations USING(run_id) WHERE run_id = ?", payload.runId).toArray()[0];
    return jsonReply({ ok: true, run: summarizeRow(updated), row: updated });
  }

  if (op === "set_graph_action") {
    if (!validRunId(payload.runId) || typeof payload.graphActionId !== "string") return fail(400, "Invalid action update.");
    sql.exec("UPDATE run_heads SET graph_action_id = ? WHERE run_id = ?", payload.graphActionId, payload.runId);
    return jsonReply({ ok: true });
  }

  if (op === "delete") {
    if (!validRunId(payload.runId)) return fail(400, "Invalid runId.");
    const row = sql.exec("SELECT * FROM run_heads WHERE run_id = ?", payload.runId).toArray()[0];
    if (!row) return fail(404, "Run not found.");
    const r2Rows = sql.exec("SELECT r2_key, byte_length FROM run_batches WHERE run_id = ? AND r2_key IS NOT NULL", payload.runId).toArray();
    const romKey = uploadedRomKeyForRow(owner, row);
    const retiredKeys = r2Rows.map((r) => [r.r2_key, r.byte_length]);
    if (romKey) retiredKeys.push([romKey, 0]);
    if (retiredKeys.length) await scheduleRunsAlarm(storage);
    storage.transactionSync(() => {
      for (const [key, size] of retiredKeys) {
        sql.exec("INSERT OR REPLACE INTO run_retired VALUES(?,?,0)", key, size);
      }
      sql.exec("DELETE FROM run_batches WHERE run_id = ?", payload.runId);
      sql.exec("DELETE FROM run_attestations WHERE run_id = ?", payload.runId);
      sql.exec("DELETE FROM run_heads WHERE run_id = ?", payload.runId);
      sql.exec("UPDATE run_usage SET runs = max(0, runs - 1), bytes = max(0, bytes - ?) WHERE slot = 1", row.total_bytes);
    });
    if (bucket && retiredKeys.length) await sweepRuns(state, bucket);
    return jsonReply({ ok: true, deleted: true, runId: payload.runId });
  }

  return fail(400, "Unknown run operation.");
}

function parseAcceptQuality(acceptHeader, targetType) {
  const items = String(acceptHeader || "").split(",");
  let bestQ = -1;
  let bestSpec = -1;
  let firstPos = Infinity;
  const wildcardType = targetType.split("/")[0] + "/*";
  for (let idx = 0; idx < items.length; idx++) {
    const parts = items[idx].trim().split(";").map((s) => s.trim());
    const media = (parts[0] || "").toLowerCase();
    if (!media) continue;
    let spec = -1;
    if (media === targetType) spec = 3;
    else if (media === wildcardType) spec = 2;
    else if (media === "*/*") spec = 1;
    if (spec === -1) continue;
    let q = 1;
    for (let j = 1; j < parts.length; j++) {
      if (/^q\s*=/i.test(parts[j])) {
        const m = /^q\s*=\s*((?:0(?:\.\d{0,3})?|1(?:\.0{0,3})?))$/i.exec(parts[j]);
        q = m ? Number(m[1]) : 0;
      }
    }
    if (spec > bestSpec || (spec === bestSpec && q > bestQ)) {
      bestSpec = spec;
      bestQ = q;
      firstPos = idx;
    }
  }
  return { q: bestQ, spec: bestSpec, pos: firstPos };
}

function prefersHtml(request, url) {
  const fmt = url.searchParams.get("format");
  if (fmt === "html") return true;
  if (fmt === "json") return false;
  const accept = request.headers.get("accept") || "";
  if (!accept.trim()) return false;
  const html = parseAcceptQuality(accept, "text/html");
  if (html.q <= 0 || html.spec < 2) return false;
  const json = parseAcceptQuality(accept, "application/json");
  if (json.q <= 0) return html.q > 0;
  if (html.q !== json.q) return html.q > json.q;
  if (html.spec !== json.spec) return html.spec > json.spec;
  return html.pos < json.pos;
}

function viewerHtmlPage(runId) {
  const escaped = runId.replaceAll("&", "&amp;").replaceAll('"', "&quot;").replaceAll("<", "&lt;");
  return new Response(
    `<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <meta name="referrer" content="no-referrer" />
    <title>Run Replay · ${escaped}</title>
    <link rel="stylesheet" href="/try/player/styles.css" />
    <link rel="stylesheet" href="/try/player/player.css" />
    <link rel="stylesheet" href="/try/player/replay.css" />
    <script type="module" src="/try/player/replay-viewer.mjs"></script>
  </head>
  <body>
    <main data-run-viewer data-run-id="${escaped}"></main>
  </body>
</html>`,
    {
      status: 200,
      headers: {
        "content-type": "text/html; charset=utf-8",
        "cache-control": "private, no-store",
        "referrer-policy": "no-referrer",
        "x-content-type-options": "nosniff",
        "content-security-policy":
          "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; connect-src 'self'; img-src 'self'; form-action 'none'; base-uri 'none'; frame-src 'none'",
      },
    },
  );
}

async function readBoundedText(request, maxBytes, tooLargeMsg) {
  const clHeader = request.headers.get("content-length");
  if (clHeader !== null) {
    if (!/^\d+$/.test(clHeader.trim())) return { error: fail(400, "Invalid Content-Length.") };
    if (Number(clHeader.trim()) > maxBytes) return { error: fail(413, tooLargeMsg) };
  }
  if (!request.body || typeof request.body.getReader !== "function") {
    const text = await request.text();
    const len = utf8.encode(text).length;
    if (len > maxBytes) return { error: fail(413, tooLargeMsg) };
    return { text, bytes: len };
  }
  const reader = request.body.getReader();
  const chunks = [];
  let total = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      total += value.byteLength;
      if (total > maxBytes) {
        try { await reader.cancel(); } catch { /* ignore */ }
        return { error: fail(413, tooLargeMsg) };
      }
      chunks.push(value);
    }
  } catch {
    return { error: fail(400, "Unable to read request body.") };
  }
  const merged = new Uint8Array(total);
  let off = 0;
  for (const ch of chunks) { merged.set(ch, off); off += ch.byteLength; }
  return { text: new TextDecoder("utf-8").decode(merged), bytes: total };
}

async function readBoundedBytes(request, maxBytes, tooLargeMsg) {
  const clHeader = request.headers.get("content-length");
  if (clHeader !== null) {
    if (!/^\d+$/.test(clHeader.trim())) return { error: fail(400, "Invalid Content-Length.") };
    const declared = Number(clHeader.trim());
    if (declared > maxBytes) return { error: fail(413, tooLargeMsg) };
    if (declared === 0) return { error: fail(400, "ROM payload cannot be empty.") };
  }
  if (!request.body || typeof request.body.getReader !== "function") {
    let ab;
    try {
      ab = await request.arrayBuffer();
    } catch {
      return { error: fail(400, "Unable to read binary ROM body.") };
    }
    if (ab.byteLength === 0) return { error: fail(400, "ROM payload cannot be empty.") };
    if (ab.byteLength > maxBytes) return { error: fail(413, tooLargeMsg) };
    return { bytes: new Uint8Array(ab) };
  }
  const reader = request.body.getReader();
  const chunks = [];
  let total = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      if (!value) continue;
      const chunk = value instanceof Uint8Array ? value : new Uint8Array(value);
      total += chunk.byteLength;
      if (total > maxBytes) {
        try { await reader.cancel(); } catch { /* ignore */ }
        return { error: fail(413, tooLargeMsg) };
      }
      chunks.push(chunk);
    }
  } catch {
    return { error: fail(400, "Unable to read binary ROM body.") };
  } finally {
    try { reader.releaseLock(); } catch { /* ignore */ }
  }
  if (total === 0) return { error: fail(400, "ROM payload cannot be empty.") };
  const merged = new Uint8Array(total);
  let off = 0;
  for (const ch of chunks) { merged.set(ch, off); off += ch.byteLength; }
  return { bytes: merged };
}

async function sha256HexBytes(bytes) {
  if (globalThis.crypto?.subtle?.digest) {
    try {
      const digest = await globalThis.crypto.subtle.digest("SHA-256", bytes);
      return hex(digest);
    } catch {
      // fall back to sync
    }
  }
  return sha256HexSync(bytes);
}

async function safeQueryRunsRank(env, row) {
  if (
    !env.GRAPH ||
    !row?.public_graph ||
    isPoolRun(row.app_id, row) ||
    typeof row.score !== "number" ||
    !Number.isFinite(row.score)
  ) {
    return { rank: null, totalPlayers: null };
  }
  try {
    return await queryRunsPublicRank(env.GRAPH, {
      appId: resolveVerifiedSourceAppId(row) ?? row.app_id,
      settingsHash: row.settings_hash,
      score: row.score,
      receipt: scoreProof(row).receipt,
      boardId: row.board_id || DEFAULT_BOARD_ID,
      direction: row.sort_direction === "asc" ? "asc" : "desc",
    });
  } catch {
    return { rank: null, totalPlayers: null };
  }
}

function privateScore(env, row) {
  return isBoardReceipt(scoreProof(row).receipt) || Boolean(scoreHost(env, row.app_id));
}

async function competitionResponse(env, host, epoch, owner, row, run) {
  const { receipt } = scoreProof(row);
  const denied = status => ({ statusCode: 200, result: { ok: true, runId: row.run_id, verified: false,
    status, score: null, rank: null, totalPlayers: null, syncState: "withheld" } });
  try {
    if (!host || !await host.project(env, epoch, owner, row, receipt)) return denied("ineligible_or_withdrawn");
    const { eligible, rank, totalPlayers } = await privateBoardRank(env, host, owner, receipt);
    if (!eligible || epoch !== host.epoch()) return denied("ineligible_or_withdrawn");
    return {
      statusCode: 200, result: {
        ok: true, verified: true, replayed: true, status: "verified", trust: row.trust, score: row.score,
        metric: row.metric, finalStateHash: row.final_state_hash, offline: Boolean(row.offline),
        runId: row.run_id, rank, totalPlayers, syncState: "synced", receipt, run,
      },
    };
  } catch { return denied("board_unavailable"); }
}

async function verifyAndPersistRun(
  url,
  env,
  viewer,
  runId,
  verifyContext = {},
  { includeRank = true, bestEffortSync = false } = {},
) {
  const epoch = scoreHost(env)?.epoch();
  const readRes = await env.STORE.get(tenantId(env.STORE, viewer)).fetch("https://runs.internal" + runsInternal, {
    method: "POST",
    headers: { "x-runs-owner": viewer },
    body: JSON.stringify({ op: "read_bundle", runId }),
  });
  if (!readRes.ok) {
    const err = await readRes.json().catch(() => ({ error: "Run not found." }));
    return { statusCode: readRes.status, result: err };
  }
  const stored = await readRes.json();
  if (stored.row.status !== "ended") {
    return { statusCode: 409, result: { error: "Only ended runs can be verified." } };
  }

  const storedIsPool = isPoolRun(stored.row.app_id, stored.row) || isPoolRun(stored.header?.appId, stored.header);
  const host = scoreHost(env, stored.row.app_id);
  if (!storedIsPool && parseProofJson(stored.row.proof_json, stored.row)) {
    if (privateScore(env, stored.row))
      return competitionResponse(env, host, epoch, viewer, stored.row, stored.summary);
    let syncState = "synced";
    if (stored.row.public_graph) {
      if (bestEffortSync) {
        try {
          const synced = await syncPublicD1(env, viewer, stored.row);
          if (synced?.conflict) syncState = "pending";
        } catch {
          syncState = "pending";
        }
      } else {
        const synced = await syncPublicD1(env, viewer, stored.row);
        if (synced?.conflict) syncState = "pending";
      }
    }
    const { rank, totalPlayers } = syncState === "synced" && includeRank
      ? await safeQueryRunsRank(env, stored.row)
      : { rank: null, totalPlayers: null };
    return {
      statusCode: 200,
      result: {
        ok: true,
        verified: true,
        replayed: true,
        status: "verified",
        trust: stored.row.trust,
        verificationTier: canExposePublicScore(stored.row) && VERIFIED_RUN_TIERS.has(stored.row.verification_tier)
          ? stored.row.verification_tier
          : (canExposePublicScore(stored.row) ? "verified_roc" : "self_reported"),
        boardId: stored.row.board_id || DEFAULT_BOARD_ID,
        sortDirection: stored.row.sort_direction === "asc" ? "asc" : "desc",
        score: stored.row.score,
        metric: stored.row.metric,
        ...(canExposePublicScore(stored.row) && stored.row.metrics_json ? { metrics: safeParseMetricsJson(stored.row.metrics_json) } : {}),
        finalStateHash: stored.row.final_state_hash,
        offline: Boolean(stored.row.offline),
        runId,
        rank,
        totalPlayers,
        syncState,
        ...scoreProof(stored.row),
        run: stored.summary,
        ...(stored.row.graph_action_id ? { graphActionId: stored.row.graph_action_id } : {}),
      },
    };
  }

  let setup;
  if (host) {
    try {
      setup = host.inputSetup({ owner: viewer, runId, appId: stored.row.app_id, buildSha256: stored.row.build_sha256 });
    } catch { setup = null; }
  }
  const outcome = scoreGame(stored.header.appId)
    ? await verifyScore(stored, env, {
        owner: viewer, witness: stored.row.witness, receivedAt: stored.row.received_at,
        ...(host ? { competition: host.competition, inputSetup: setup } : {}),
      })
    : await verifyServerRun(stored, env, {
        ...verifyContext,
        owner: viewer,
        receivedAt: stored.row.received_at ?? Date.now(),
        witness: stored.row.witness,
      });
  const candidateProof = outcome.result.receipt
    ? {
        receipt: outcome.result.receipt,
        ...(outcome.result.receiptObjectId ? { receiptObjectId: outcome.result.receiptObjectId } : {}),
      }
    : null;
  const validOutcomeProof = !storedIsPool && hasProofReceipt(candidateProof, stored.row) ? candidateProof : null;
  const proof = validOutcomeProof;
  if (outcome.statusCode === 200) {
    let actionId = stored.row.graph_action_id ?? null;
    const isReplayed = Boolean(outcome.result.replayed);
    const previewTier =
      typeof outcome.result.verificationTier === "string" && VERIFIED_RUN_TIERS.has(outcome.result.verificationTier) && isReplayed && Boolean(validOutcomeProof)
        ? outcome.result.verificationTier
        : (scoreGame(stored.row.app_id) && isReplayed && Boolean(validOutcomeProof) ? "verified_roc" : "self_reported");
    const previewRow = validSystemId(outcome.result.systemId) && !stored.row.system_id
      ? { ...stored.row, system_id: outcome.result.systemId }
      : stored.row;
    const previewCanScore =
      !storedIsPool && hasVerifiedScoreAuthority(previewRow, previewTier) && isReplayed && Boolean(validOutcomeProof);
    const nextRowPreview = {
      ...stored.row,
      proof_json: validOutcomeProof ? JSON.stringify(validOutcomeProof) : null,
      trust: outcome.result.trust,
      verification_tier: previewTier,
      replayed: Number(isReplayed),
      score: previewCanScore ? (outcome.result.score ?? null) : null,
      metric: previewCanScore ? (outcome.result.metric ?? null) : null,
      final_state_hash: outcome.result.finalStateHash ?? stored.row.final_state_hash,
    };
    if (stored.row.public_graph && outcome.result.replayed && (!actionId || !stored.row.replayed)) {
      try {
        const verifiedActionId = await publishGraphRunAction(url.origin, env, { id: viewer, guest: false }, nextRowPreview, "-v");
        if (verifiedActionId) actionId = verifiedActionId;
      } catch {
        // Optional graph publication must not abort verification or skip mark_verified.
        actionId = stored.row.graph_action_id ?? null;
      }
    }
    const updRes = await env.STORE.get(tenantId(env.STORE, viewer)).fetch("https://runs.internal" + runsInternal, {
      method: "POST",
      headers: { "x-runs-owner": viewer },
      body: JSON.stringify({
        op: "mark_verified",
        generation: stored.row.generation,
        proof,
        runId,
        trust: outcome.result.trust,
        replayed: outcome.result.replayed,
        score: outcome.result.score,
        metric: outcome.result.metric,
        metrics: outcome.result.metrics,
        boardId: outcome.result.boardId,
        sortDirection: outcome.result.sortDirection,
        verificationTier: outcome.result.verificationTier,
        systemId: outcome.result.systemId,
        cartridgeSha256: outcome.result.cartridgeSha256,
        finalStateHash: outcome.result.finalStateHash,
        graphActionId: actionId,
      }),
    });
    const updData = await updRes.json().catch(() => null);
    if (!updRes.ok || !updData?.row) {
      return { statusCode: updRes.ok ? 503 : updRes.status, result: { error: "Could not save verification." } };
    }
    if (parseProofJson(updData.row.proof_json, updData.row) && privateScore(env, updData.row))
      return competitionResponse(env, host, epoch, viewer, updData.row, updData.run);
    let syncState = stored.row.public_graph && scoreGame(stored.row.app_id) && !parseProofJson(updData.row.proof_json, updData.row) ? "pending" : "synced";
    if (stored.row.public_graph) {
      if (bestEffortSync) {
        try {
          const synced = await syncPublicD1(env, viewer, updData.row, actionId);
          if (synced?.conflict) syncState = "pending";
        } catch {
          syncState = "pending";
        }
      } else {
        const synced = await syncPublicD1(env, viewer, updData.row, actionId);
        if (synced?.conflict) syncState = "pending";
      }
    }
    const { rank, totalPlayers } = syncState === "synced" && includeRank
      ? await safeQueryRunsRank(env, updData.row)
      : { rank: null, totalPlayers: null };
    return {
      statusCode: 200,
      result: {
        ...outcome.result,
        boardId: updData.row.board_id || DEFAULT_BOARD_ID,
        sortDirection: updData.row.sort_direction === "asc" ? "asc" : "desc",
        verificationTier: canExposePublicScore(updData.row) && VERIFIED_RUN_TIERS.has(updData.row.verification_tier)
          ? updData.row.verification_tier
          : (canExposePublicScore(updData.row) ? "verified_roc" : "self_reported"),
        ...(canExposePublicScore(updData.row) && updData.row.metrics_json ? { metrics: safeParseMetricsJson(updData.row.metrics_json) } : {}),
        ...scoreProof(updData.row),
        runId,
        rank,
        totalPlayers,
        syncState,
        run: updData.run,
        ...(actionId ? { graphActionId: actionId } : {}),
      },
    };
  }
  return outcome;
}

export async function routeRuns(request, env, actor = null, admit = null, verifyContext = {}) {
  const url = new URL(request.url);
  const path = url.pathname;
  const viewer = actor && !actor.guest && validOwner(actor.id) ? actor.id : null;
  if (env.PRIVATE_SCORE_HOST !== undefined) {
    try {
      if (scoreHost(env).issuer !== url.origin) return fail(403, "Board host mismatch.");
    } catch { return fail(503, "Private board host unavailable."); }
  }

  if (request.method === "POST") {
    if (!viewer) return fail(401, "Sign in at Launchpad to record runs.");
    if (request.headers.get("origin") !== url.origin) return fail(403, "Same-origin requests required.");
    const ctype = request.headers.get("content-type")?.split(";")[0]?.trim();
    if (ctype !== "application/json") return fail(403, "Expected application/json.");
    const expectedViewer = request.headers.get("x-id-viewer");
    if (expectedViewer !== null && expectedViewer !== viewer) {
      return fail(409, "Launchpad ID changed. Refresh before recording.");
    }
    if (admit && !admit("runs:" + viewer, 180)) {
      return fail(429, "Too many run requests. Retry in a minute.");
    }

    if (path === `${runsPath}/start`) {
      const read = await readBoundedText(request, MAX_HEADER_REQUEST_BYTES, "Run header exceeds 64 KiB limit.");
      if (read.error) return read.error;
      let body;
      try { body = JSON.parse(read.text); } catch { return fail(400, "Invalid JSON."); }
      const raw = isPlain(body?.header) ? body.header : body;
      if (raw?.appId && scoreHost(env, raw.appId) &&
          (typeof raw.consent?.publicGraph !== "boolean" || typeof raw.consent?.privateArchive !== "boolean" ||
           raw.consent.replicate !== undefined && typeof raw.consent.replicate !== "boolean"))
        return fail(400, "Explicit competition consent required.");

      const res = await env.STORE.get(tenantId(env.STORE, viewer)).fetch("https://runs.internal" + runsInternal, {
        method: "POST",
        headers: { "x-runs-owner": viewer },
        body: JSON.stringify({ op: "start", headerBytes: read.bytes, body }),
      });
      const data = await res.json();
      if (!res.ok) return jsonReply(data, res.status);
      if (data.evictedRunIds?.length) {
        await deletePublicRuns(env, viewer, data.evictedRunIds);
      }
      let syncState = data.row?.public_graph && scoreGame(data.row.app_id) && !data.row?.proof_json ? "pending" : "synced";
      const startIsPool = isPoolRun(data.row?.app_id ?? data.run.appId, data.row);
      if (data.row?.public_graph && !startIsPool && (!scoreGame(data.row.app_id) || Boolean(data.row?.proof_json))) {
        try {
          const synced = await syncPublicD1(env, viewer, data.row.proof_json ? data.row : { ...data.row, score: null, metric: null });
          if (synced?.conflict) return fail(409, "Run ID is already published by another account.");
        } catch {
          syncState = "pending";
        }
      }
      const startGuard = poolGuard(data.run.appId, data.row);
      return jsonReply({
        ok: true,
        ...(data.duplicate ? { duplicate: true } : {}),
        ...(data.witnessToken ? { witnessToken: data.witnessToken } : {}),
        syncState,
        run: data.run,
        ...(startGuard ? { leaderboard: startGuard } : {}),
      });
    }

    const framesMatch = path.match(/^\/try\/runs\/([a-zA-Z0-9_-]{8,128})\/frames$/);
    if (framesMatch) {
      const runId = framesMatch[1];
      const read = await readBoundedText(request, MAX_BATCH_REQUEST_BYTES, "Batch exceeds 1 MiB limit.");
      if (read.error) return read.error;
      let body;
      try { body = JSON.parse(read.text); } catch { return fail(400, "Invalid JSON."); }

      const res = await env.STORE.get(tenantId(env.STORE, viewer)).fetch("https://runs.internal" + runsInternal, {
        method: "POST",
        headers: { "x-runs-owner": viewer },
        body: JSON.stringify({ op: "frames", runId, body }),
      });
      const data = await res.json();
      if (!res.ok) return jsonReply(data, res.status);
      if (data.evictedRunIds?.length) {
        await deletePublicRuns(env, viewer, data.evictedRunIds);
      }
      let actionId = data.row?.graph_action_id ?? null;
      const isPool = isPoolRun(data.run.appId, data.row);
      if (data.justEnded === true && !isPool) {
        if (admit && !admit("runs-verify:" + viewer, 30)) {
          const isScored = scoreGame(data.row?.app_id ?? data.run.appId);
          let syncState = data.row?.public_graph && isScored ? "pending" : "synced";
          if (data.row?.public_graph && !isScored) {
            try {
              const synced = await syncPublicD1(env, viewer, { ...data.row, score: null, metric: null }, actionId);
              if (synced?.conflict) syncState = "pending";
            } catch {
              syncState = "pending";
            }
          }
          return jsonReply({
            ok: true,
            ...(data.duplicate ? { duplicate: true } : {}),
            ...(data.witnessToken ? { witnessToken: data.witnessToken } : {}),
            nextSeq: data.nextSeq,
            runId,
            ended: true,
            status: data.row?.status ?? data.run.status,
            verified: false,
            verificationStatus: "rate_limited",
            score: null,
            rank: null,
            totalPlayers: null,
            syncState,
            run: { ...data.run, graphActionId: actionId ?? data.run.graphActionId },
          });
        }
        let outcome = null;
        try {
          outcome = await verifyAndPersistRun(url, env, viewer, runId, verifyContext, {
            includeRank: true,
            bestEffortSync: true,
          });
        } catch {
          outcome = null;
        }
        if (outcome && outcome.statusCode === 200) {
          const vr = outcome.result;
          let syncState = vr.syncState ?? "synced";
          if (vr.graphActionId) actionId = vr.graphActionId;
          // Preserve unverified public graph actions for scoreless apps when not replayed.
          if (data.row?.public_graph && !scoreGame(data.row.app_id) && !vr.replayed && !actionId) {
            try {
              const updatedRow = {
                ...data.row,
                trust: vr.trust ?? data.row.trust,
                replayed: 0,
                score: null,
                metric: null,
                updated_at: Math.max(data.row.updated_at ?? 0, Date.now()),
              };
              const unvActionId = await publishGraphRunAction(url.origin, env, { id: viewer, guest: false }, updatedRow);
              if (unvActionId) {
                actionId = unvActionId;
                await env.STORE.get(tenantId(env.STORE, viewer)).fetch("https://runs.internal" + runsInternal, {
                  method: "POST",
                  headers: { "x-runs-owner": viewer },
                  body: JSON.stringify({ op: "set_graph_action", runId, graphActionId: actionId }),
                });
                try {
                  const synced = await syncPublicD1(env, viewer, { ...updatedRow, graph_action_id: actionId }, actionId);
                  if (synced?.conflict) syncState = "pending";
                } catch {
                  syncState = "pending";
                }
              }
            } catch { /* keep frame ingestion 200 even if optional graph action fails */ }
          }
          return jsonReply({
            ok: true,
            ...(data.duplicate ? { duplicate: true } : {}),
            ...(data.witnessToken ? { witnessToken: data.witnessToken } : {}),
            nextSeq: data.nextSeq,
            runId,
            ended: true,
            status: vr.run?.status ?? data.run.status,
            verified: Boolean(vr.verified),
            ...(!vr.verified && vr.status ? { verificationStatus: vr.status } : {}),
            ...(vr.verificationTier ? { verificationTier: vr.verificationTier } : {}),
            ...(vr.boardId ? { boardId: vr.boardId } : {}),
            ...(vr.sortDirection ? { sortDirection: vr.sortDirection } : {}),
            ...(vr.metrics ? { metrics: vr.metrics } : {}),
            score: vr.score ?? null,
            rank: vr.rank ?? null,
            totalPlayers: vr.totalPlayers ?? null,
            syncState,
            run: { ...(vr.run ?? data.run), graphActionId: actionId ?? (vr.run?.graphActionId ?? data.run.graphActionId) },
            ...(actionId ? { graphActionId: actionId } : {}),
            ...(vr.receipt ? { receipt: vr.receipt } : {}),
          });
        }
        let syncState = data.row?.public_graph && scoreGame(data.row.app_id) && !data.row?.proof_json ? "pending" : "synced";
        if (data.row?.public_graph && !scoreGame(data.row.app_id)) {
          try {
            const synced = await syncPublicD1(env, viewer, { ...data.row, score: null, metric: null }, actionId);
            if (synced?.conflict) syncState = "pending";
          } catch {
            syncState = "pending";
          }
        }
        return jsonReply({
          ok: true,
          ...(data.duplicate ? { duplicate: true } : {}),
          ...(data.witnessToken ? { witnessToken: data.witnessToken } : {}),
          nextSeq: data.nextSeq,
          runId,
          ended: true,
          status: data.run.status,
          verified: false,
          verificationStatus: outcome?.result?.status ?? "error",
          score: null,
          syncState,
          run: { ...data.run, graphActionId: actionId ?? data.run.graphActionId },
        });
      }
      let syncState = data.row?.public_graph && scoreGame(data.row.app_id) && !data.row?.proof_json ? "pending" : "synced";
      if (data.row?.public_graph && !isPool && (!scoreGame(data.row.app_id) || Boolean(data.row?.proof_json))) {
        try {
          const synced = await syncPublicD1(env, viewer, data.row.proof_json ? data.row : { ...data.row, score: null, metric: null }, actionId);
          if (synced?.conflict) syncState = "pending";
        } catch {
          syncState = "pending";
        }
      }
      const framesGuard = poolGuard(data.run.appId, data.row);
      return jsonReply({
        ok: true,
        ...(data.duplicate ? { duplicate: true } : {}),
        ...(data.witnessToken ? { witnessToken: data.witnessToken } : {}),
        nextSeq: data.nextSeq,
        syncState,
        run: { ...data.run, graphActionId: actionId ?? data.run.graphActionId },
        ...(framesGuard ? { leaderboard: framesGuard } : {}),
      });
    }

    const history = path.match(/^\/try\/runs\/([a-zA-Z0-9_-]{8,128})\/history$/);
    if (history) {
      if (!env.PRIVATE_HISTORY) return fail(404, "Unknown runs endpoint.");
      if (expectedViewer !== viewer || url.search) return fail(400, "Select the signed-in ID.");
      if (admit && !admit("runs-history:" + viewer, 60)) return fail(429, "Too many history requests.");
      const read = await readBoundedText(request, 16384, "History command exceeds 16 KiB.");
      if (read.error) return read.error;
      let command;
      try { command = JSON.parse(read.text); } catch { return fail(400, "Invalid JSON."); }
      const runId = history[1];
      return ownerHistory(request, env, viewer, runId, command, async (op, historyGeneration) => {
        const response = await env.STORE.get(tenantId(env.STORE, viewer)).fetch("https://runs.internal" + runsInternal, {
          method: "POST", headers: { "x-runs-owner": viewer },
          body: JSON.stringify({ op, runId, historyGeneration }),
        });
        if (!response.ok) throw Object.assign(Error("History unavailable"), {
          reason: response.status === 404 ? "missing-source" : "source-changed",
        });
        return response.json();
      });
    }

    const verifyMatch = path.match(/^\/try\/runs\/([a-zA-Z0-9_-]{8,128})\/verify$/);
    if (verifyMatch) {
      if (admit && !admit("runs-verify:" + viewer, 30)) {
        return fail(429, "Too many verification requests. Retry in a minute.");
      }
      const runId = verifyMatch[1];
      let effectiveContext = verifyContext;
      const read = await readBoundedText(request, 6 * 1024 * 1024, "Verify request exceeds 6 MiB limit.");
      if (read.error) return read.error;
      if (read.text.trim().length > 0) {
        let body;
        try { body = JSON.parse(read.text); } catch { return fail(400, "Invalid JSON."); }
        if (!isPlain(body)) return fail(400, "Expected JSON object.");
        try { checkSafeKeys(body); } catch (e) { return fail(400, e.message); }
        // Untrusted client fields (score, mode, issuer, scoringPolicy, watchDescriptor, etc.)
        // are intentionally ignored; only pinned-digest ROM bytes and boardId are accepted.
        let bodyRomBytes;
        if (body.romBase64 !== undefined) {
          if (typeof body.romBase64 !== "string" || body.romBase64.length === 0 || !/^[A-Za-z0-9+/]+={0,2}$/.test(body.romBase64) || body.romBase64.length % 4 !== 0) {
            return fail(400, "Invalid romBase64.");
          }
          try {
            const bin = atob(body.romBase64);
            if (bin.length === 0 || bin.length > 4 * 1024 * 1024) {
              return fail(400, "romBase64 exceeds 4 MiB ROM limit.");
            }
            bodyRomBytes = new Uint8Array(bin.length);
            for (let i = 0; i < bin.length; i++) bodyRomBytes[i] = bin.charCodeAt(i);
          } catch {
            return fail(400, "Invalid romBase64.");
          }
        }
        let bodyBoardId;
        if (body.boardId !== undefined) {
          if (typeof body.boardId !== "string" || !isValidBoardId(body.boardId)) {
            return fail(400, "Invalid boardId.");
          }
          bodyBoardId = body.boardId;
        }
        if (bodyRomBytes || bodyBoardId) {
          effectiveContext = {
            ...verifyContext,
            ...(bodyRomBytes && !verifyContext?.romBytes ? { romBytes: bodyRomBytes, untrustedRomSource: true } : {}),
            ...(bodyBoardId && !verifyContext?.boardId ? { boardId: bodyBoardId } : {}),
          };
        }
      }
      // Manual /verify intentionally keeps bestEffortSync: false so D1 sync failures surface directly.
      const outcome = await verifyAndPersistRun(url, env, viewer, runId, effectiveContext, { includeRank: true });
      return jsonReply(outcome.result, outcome.statusCode);
    }

    return fail(404, "Unknown runs endpoint.");
  }

  if (request.method === "PUT") {
    if (!viewer) return fail(401, "Sign in at Launchpad to upload run ROMs.");
    if (request.headers.get("origin") !== url.origin) return fail(403, "Same-origin requests required.");
    const expectedViewer = request.headers.get("x-id-viewer");
    if (expectedViewer !== null && expectedViewer !== viewer) {
      return fail(409, "Launchpad ID changed. Refresh before uploading.");
    }
    const romMatch = path.match(/^\/try\/runs\/([a-zA-Z0-9_-]{8,128})\/rom$/);
    if (!romMatch) return fail(404, "Unknown runs endpoint.");
    if (admit && !admit("runs-rom:" + viewer, 30)) {
      return fail(429, "Too many ROM upload requests. Retry in a minute.");
    }
    if (!env.GRAPH_BLOBS || typeof env.GRAPH_BLOBS.put !== "function") {
      return fail(503, "Run ROM blob storage unavailable.");
    }
    const clHeader = request.headers.get("content-length");
    if (clHeader !== null) {
      if (!/^\d+$/.test(clHeader.trim())) return fail(400, "Invalid Content-Length.");
      const declared = Number(clHeader.trim());
      if (declared > MAX_RUN_ROM_BYTES) return fail(413, "ROM upload exceeds 16 MiB limit.");
      if (declared === 0) return fail(400, "ROM payload cannot be empty.");
    }
    const runId = romMatch[1];
    const bindRes = await env.STORE.get(tenantId(env.STORE, viewer)).fetch("https://runs.internal" + runsInternal, {
      method: "POST",
      headers: { "x-runs-owner": viewer },
      body: JSON.stringify({ op: "read_rom_binding", runId }),
    });
    const bindData = await bindRes.json().catch(() => null);
    if (!bindRes.ok || !bindData?.ok) {
      return jsonReply(bindData ?? { error: "Run not found." }, bindRes.status);
    }
    const expectedSha = typeof bindData.cartridgeSha256 === "string" ? bindData.cartridgeSha256 : "";
    if (!hashPattern.test(expectedSha)) {
      return fail(400, "Run header does not pin a valid cartridgeSha256.");
    }
    const read = await readBoundedBytes(request, MAX_RUN_ROM_BYTES, "ROM upload exceeds 16 MiB limit.");
    if (read.error) return read.error;
    const actualSha = await sha256HexBytes(read.bytes);
    if (actualSha !== expectedSha) {
      return fail(422, "Uploaded ROM SHA-256 does not match run header cartridgeSha256.", {
        expectedSha256: expectedSha,
        actualSha256: actualSha,
      });
    }
    const blobKey = `runs/v1/${viewer}/${runId}/rom/${actualSha}`;
    try {
      await env.GRAPH_BLOBS.put(blobKey, read.bytes, {
        httpMetadata: { contentType: "application/octet-stream" },
        customMetadata: { owner: viewer, runId, sha256: actualSha },
      });
    } catch {
      return fail(503, "Failed to persist verified ROM to blob storage.");
    }
    return jsonReply({
      ok: true,
      runId,
      cartridgeSha256: actualSha,
      sha256: actualSha,
      bytes: read.bytes.byteLength,
      blobKey,
    });
  }

  if (request.method === "DELETE") {
    if (!viewer) return fail(401, "Sign in at Launchpad to delete runs.");
    if (request.headers.get("origin") !== url.origin) return fail(403, "Same-origin requests required.");
    const expectedViewer = request.headers.get("x-id-viewer");
    if (expectedViewer !== null && expectedViewer !== viewer) {
      return fail(409, "Launchpad ID changed. Refresh before deleting.");
    }
    const delMatch = path.match(/^\/try\/runs\/([a-zA-Z0-9_-]{8,128})$/);
    if (!delMatch) return fail(404, "Run not found.");
    const runId = delMatch[1];
    const delRes = await env.STORE.get(tenantId(env.STORE, viewer)).fetch("https://runs.internal" + runsInternal, {
      method: "POST",
      headers: { "x-runs-owner": viewer },
      body: JSON.stringify({ op: "delete", runId }),
    });
    const delData = await delRes.json();
    if (!delRes.ok) return jsonReply(delData, delRes.status);
    scoreHost(env)?.retire(viewer, [runId]);
    if (env.GRAPH) {
      await initD1(env.GRAPH);
      await env.GRAPH.prepare("DELETE FROM runs_public WHERE run_id = ? AND owner = ?").bind(runId, viewer).run();
    }
    return jsonReply(delData);
  }

  if (request.method !== "GET") return fail(405, "Use GET, POST, PUT, or DELETE.");

  if (path === runsPath) {
    const allowedKeys = new Set(["appId", "actor", "mine", "worldId", "boardId", "systemId", "limit", "before"]);
    for (const k of url.searchParams.keys()) {
      if (!allowedKeys.has(k) || url.searchParams.getAll(k).length > 1) {
        return fail(400, "Invalid or duplicate query parameter.", undefined, !viewer);
      }
    }
    const mine = url.searchParams.get("mine");
    if (mine !== null && mine !== "1") return fail(400, "Invalid mine filter.", undefined, !viewer);
    const appId = url.searchParams.get("appId");
    if (appId !== null && !validAppId(appId)) return fail(400, "Invalid appId filter.", undefined, !viewer);
    const actorFilter = url.searchParams.get("actor");
    if (actorFilter !== null && !validOwner(actorFilter)) return fail(400, "Invalid actor filter.", undefined, !viewer);
    const worldId = url.searchParams.get("worldId");
    const boardId = url.searchParams.get("boardId");
    if (boardId !== null && !isValidBoardId(boardId)) return fail(400, "Invalid boardId filter.", undefined, !viewer);
    const systemId = url.searchParams.get("systemId");
    if (systemId !== null && !validSystemId(systemId)) return fail(400, "Invalid systemId filter.", undefined, !viewer);
    const limitRaw = url.searchParams.get("limit");
    const limit = limitRaw === null ? 25 : Number(limitRaw);
    if (!Number.isSafeInteger(limit) || limit < 1 || limit > 50 || (limitRaw !== null && !/^[1-9]\d*$/.test(limitRaw))) {
      return fail(400, "Invalid limit.", undefined, !viewer);
    }
    const before = url.searchParams.get("before");
    const cursor = parseCursor(before);
    if (cursor === undefined) return fail(400, "Invalid cursor.", undefined, !viewer);

    if (mine === "1") {
      if (!viewer) return fail(401, "Sign in to view your private runs.");
      const res = await env.STORE.get(tenantId(env.STORE, viewer)).fetch("https://runs.internal" + runsInternal, {
        method: "POST",
        headers: { "x-runs-owner": viewer },
        body: JSON.stringify({ op: "list_mine", appId, worldId, boardId, systemId, limit, before, history: Boolean(env.PRIVATE_HISTORY) }),
      });
      const page = await res.json();
      for (const item of page.items ?? []) {
        if (item.historyGeneration && !historyAvailable(env, viewer, item)) delete item.historyGeneration;
      }
      return jsonReply(page, res.status);
    }

    if (!env.GRAPH) return fail(503, "Public graph unavailable.", undefined, !viewer);
    await ensureRunsPublicD1(env.GRAPH);
    const clauses = [];
    const args = [];
    if (appId) {
      const scopeMatch = appScopeSqlClause(appId);
      clauses.push(scopeMatch.sql);
      args.push(...scopeMatch.args);
    }
    if (actorFilter) { clauses.push("owner = ?"); args.push(actorFilter); }
    if (worldId) { clauses.push("world_id = ?"); args.push(worldId); }
    if (boardId) { clauses.push("board_id = ?"); args.push(boardId); }
    if (systemId) { clauses.push("system_id = ?"); args.push(systemId); }
    if (cursor) {
      clauses.push("(started_at < ? OR (started_at = ? AND run_id < ?))");
      args.push(cursor.ts, cursor.ts, cursor.id);
    }
    const whereSql = clauses.length ? "WHERE " + clauses.join(" AND ") : "";
    const queryStart = performance.now();
    const { results } = await env.GRAPH.prepare(
      `SELECT *, json_extract(header_json, '$.scoreProof') AS proof_json FROM runs_public ${whereSql} ORDER BY started_at DESC, run_id DESC LIMIT ?`,
    )
      .bind(...args, limit + 1)
      .all();
    const queryMs = Math.max(0, performance.now() - queryStart);
    const hasMore = results.length > limit;
    const pageRows = results
      .slice(0, limit)
      .filter((row) => !privateScore(env, row) && !isPoolRun(row.app_id, row) && (!appId || rowMatchesAppScope(row, appId)));
    const last = pageRows.at(-1);
    const reply = jsonReply(
      {
        items: pageRows.map((row) => summarizeRow(row)),
        nextCursor: hasMore && last ? `${last.started_at}_${last.run_id}` : null,
        ...(appId && poolGuard(appId) ? { leaderboard: poolGuard(appId) } : {}),
      },
      200,
      !viewer,
    );
    // Wall time around the D1 call includes transport and binding overhead.
    reply.headers.append("server-timing", `id-d1;dur=${queryMs.toFixed(2)}`);
    return reply;
  }

  const getMatch = path.match(/^\/try\/runs\/([a-zA-Z0-9_-]{8,128})$/);
  if (getMatch) {
    const allowedGet = new Set(["format"]);
    for (const k of url.searchParams.keys()) {
      if (!allowedGet.has(k) || url.searchParams.getAll(k).length > 1) {
        return fail(400, "Invalid query parameter.", undefined, !viewer);
      }
    }
    const fmt = url.searchParams.get("format");
    if (fmt !== null && fmt !== "json" && fmt !== "html") {
      return fail(400, "Unsupported format parameter.", undefined, !viewer);
    }
    const runId = getMatch[1];

    let storedBundle = null;
    let ownerFound = null;

    if (viewer) {
      const ownRes = await env.STORE.get(tenantId(env.STORE, viewer)).fetch("https://runs.internal" + runsInternal, {
        method: "POST",
        headers: { "x-runs-owner": viewer },
        body: JSON.stringify({ op: "read_bundle", runId }),
      });
      if (ownRes.ok) {
        storedBundle = await ownRes.json();
        ownerFound = viewer;
      } else if (ownRes.status === 503) {
        return fail(503, (await ownRes.json()).error);
      }
    }

    if (!storedBundle && env.GRAPH) {
      await initD1(env.GRAPH);
      const pubRow = await env.GRAPH.prepare("SELECT owner FROM runs_public WHERE run_id = ?").bind(runId).first();
      if (pubRow && validOwner(pubRow.owner)) {
        const pubRes = await env.STORE.get(tenantId(env.STORE, pubRow.owner)).fetch("https://runs.internal" + runsInternal, {
          method: "POST",
          headers: { "x-runs-owner": pubRow.owner },
          body: JSON.stringify({ op: "read_bundle", runId, publicOnly: true }),
        });
        if (pubRes.ok) {
          storedBundle = await pubRes.json();
          ownerFound = pubRow.owner;
        } else if (pubRes.status === 503) {
          return fail(503, (await pubRes.json()).error, undefined, !viewer);
        }
      }
    }

    if (!storedBundle || (viewer !== ownerFound && privateScore(env, storedBundle.row)))
      return fail(404, "Run not found.", undefined, !viewer);
    if (prefersHtml(request, url)) return viewerHtmlPage(runId);

    const guard = poolGuard(storedBundle.header.appId, storedBundle.header);
    const isAnonPublic = !viewer && Boolean(storedBundle.row?.public_graph);
    return jsonReply(
      {
        format: RUN_FORMAT,
        owner: ownerFound,
        header: storedBundle.header,
        frames: storedBundle.frames,
        summary: storedBundle.summary,
        ...(guard ? { leaderboard: guard } : {}),
      },
      200,
      isAnonPublic,
    );
  }

  return fail(404, "Run not found.", undefined, !viewer);
}
