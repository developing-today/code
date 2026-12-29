import { boardTrust, isBoardReceipt, scoreHost } from "./score-host.mjs";
import { competitionKey } from "../player/club/competition.mjs";
// Public leaderboards (`id.leaderboard/v1`) and legacy Midway / Pacifism / Wake Rush boards.
// Strict trust provenance: client score claims are ALWAYS `self_reported` (or `offline`).
// Only receipts signed by this host for a registered build can rank.
// A legacy replay flag alone does not attest to terminal eligibility.
import { canonicalRunJson, sha256HexSync } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
// Local saves, match inputs, private names, other seats and block lists stay private.
import { initializeVerifiedWake, replayBodyLimit, submitVerifiedWake, verifiedWake } from "./wake-verified.mjs";
import { initializeWake, wakeBoard, submitWake, wakeStandings } from "./wake-league.mjs";
import { hasSoloBoard, hasSuperBoard, isPacifismRuleset, pacifismLevel, validPoints } from "../player/club/app-services.mjs";
import { midway } from "../../id/examples/roc-web-wasm/web/midway.mjs";
import { defaultAlias, personID, trueColor } from "../player/club/identity.mjs";
import { encodePortrait, portraitFor, validPortrait } from "../community/portraits.mjs";
import { POOL_EXCLUDED_IDS, isPoolExcluded, normalizePoolToken } from "./pool-id.mjs";
export { POOL_EXCLUDED_IDS, isPoolExcluded };

const headers = { "cache-control": "private, no-store", "x-content-type-options": "nosniff" };
const jsonHeaders = { ...headers, "content-type": "application/json" };
const ready = new WeakSet();
const BOARD_CACHE_TTL_MS = 5000;
const BOARD_CACHE_MAX_ENTRIES = 128;
const boardCacheByStorage = new WeakMap();

export function invalidateLeagueCache(storage) {
  if (storage && typeof storage === "object") boardCacheByStorage.delete(storage);
}

function getBoardCacheBucket(storage, db, create = false) {
  let slot = boardCacheByStorage.get(storage);
  if (!slot) {
    if (!create) return null;
    slot = { byDb: new WeakMap(), noDb: null };
    boardCacheByStorage.set(storage, slot);
  }
  if (db && typeof db === "object") {
    let bucket = slot.byDb.get(db);
    if (!bucket && create) slot.byDb.set(db, bucket = new Map());
    return bucket ?? null;
  }
  if (!slot.noDb && create) slot.noDb = new Map();
  return slot.noDb;
}

function boardCacheKey(opts, env, release) {
  return [
    keyPart(opts.scope),
    keyPart(opts.cohort),
    keyPart(opts.ruleset),
    keyPart(opts.trustFilter),
    keyPart(opts.includeOffline),
    keyPart(opts.mode),
    keyPart(opts.windowed),
    keyPart(opts.build),
    keyPart(opts.revision),
    keyPart(opts.since),
    keyPart(opts.until),
    keyPart(opts.limit),
    keyPart(opts.offset),
    keyPart(opts.aroundViewer),
    keyPart(env?.RUN_ISSUER ?? null),
    keyPart(release?.buildSha256 ?? null),
    keyPart(release?.validatorSha256 ?? null),
    keyPart(Boolean(env?.verifyRunReceipt)),
  ].join("|");
}

function readBoardCache(storage, db, key, now) {
  const bucket = getBoardCacheBucket(storage, db, false);
  if (!bucket) return null;
  const entry = bucket.get(key);
  if (!entry) return null;
  if (entry.expiresAt <= now) {
    bucket.delete(key);
    return null;
  }
  return entry.body;
}

function writeBoardCache(storage, db, key, body, now) {
  const bucket = getBoardCacheBucket(storage, db, true);
  if (!bucket) return;
  if (bucket.has(key)) bucket.delete(key);
  while (bucket.size >= BOARD_CACHE_MAX_ENTRIES) {
    bucket.delete(bucket.keys().next().value);
  }
  bucket.set(key, { expiresAt: now + BOARD_CACHE_TTL_MS, body });
}
const publisher = id => personID(id);
const LEGACY_AVATARS = new Set(["fox", "owl", "cat", "frog"]);
const INVALID_TEXT_RE = /[\p{Cc}\p{Cs}\p{Cf}\p{Bidi_Control}\p{Zl}\p{Zp}\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u2800\u3164\uffa0]/u;
const HTML_ANGLE_RE = /[<>]/;
export const TRUST_LEVELS = Object.freeze(["audited", "verified", "self_reported", "offline"]);
const TRUST_SET = new Set(TRUST_LEVELS);
const TRUST_ORDER = Object.assign(Object.create(null), { audited: 0, verified: 1, self_reported: 2, offline: 3 });
const TRUST_FILTERS = new Set(["verified_tier", "verified", "audited", "self_reported", "offline", "step_assisted", "all"]);
const FILTERS = new Set(["global", "friends", "mine"]);
const MODES = new Set(["continuous", "next_tick"]);
const FORBIDDEN_SCORE_KEYS = new Set([
  "trust",
  "replayed",
  "verified",
  "audited",
  "rank",
  "eligible",
  "playerId",
  "id",
  "owner",
  "badge",
  "offlineMarker",
]);
const PROTO_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const SCOPE_RE = /^[a-z0-9][a-z0-9_-]{0,79}$/;
const PAGE_SCOPE_RE = /^page:([0-9a-f]{32})$/;
const COHORT_RE = /^[a-zA-Z0-9_.:-]{1,64}$/;
const WAKE_COHORT_RE = /^([0-2]):([0-3]):(0|[1-9]\d{0,4})$/;
const RUN_ID_RE = /^[a-zA-Z0-9_-]{8,128}$/;
const READ_RUN_ID_RE = /^[a-zA-Z0-9_-]{1,128}$/;
const IN_CHUNK = 80;
const GLOBAL_LIMIT = 100;
const PRIVATE_LIMIT = 250;
const MAX_PAGE_LIMIT = 250;
const VIEWER_WINDOW_RADIUS = 5;
const MAX_COHORTS_PER_SCOPE = 32;
const MAX_SCORE = 1e9;
const LEGACY_BODY_LIMIT = 1024;
const GENERALIZED_BODY_LIMIT = 2048;

export function normalizeScopeToken(value) {
  return normalizePoolToken(value);
}

function trustRankOf(trust) {
  return typeof trust === "string" && Object.hasOwn(TRUST_ORDER, trust) ? TRUST_ORDER[trust] : 99;
}

function validFiniteScore(value) {
  if (typeof value !== "number" || !Number.isFinite(value)) return null;
  if (value < 0 || value > MAX_SCORE) return null;
  return value === 0 ? 0 : value;
}

function normScore(value) {
  const score = validFiniteScore(value);
  return score === null ? -1 : score;
}

function normUpdatedAt(value) {
  return typeof value === "number" && Number.isFinite(value) && value >= 0
    ? (value === 0 ? 0 : value)
    : Number.MAX_SAFE_INTEGER;
}

function cmpStr(a, b) {
  return a < b ? -1 : a > b ? 1 : 0;
}

export function compareLeaderboardRows(a, b) {
  const ta = trustRankOf(a?.trust);
  const tb = trustRankOf(b?.trust);
  if (ta !== tb) return ta - tb;
  const na = a?.nextTickAssisted === true ? 1 : 0;
  const nb = b?.nextTickAssisted === true ? 1 : 0;
  if (na !== nb) return na - nb;
  const oa = a?.offline === true ? 1 : 0;
  const ob = b?.offline === true ? 1 : 0;
  if (oa !== ob) return oa - ob;
  const aa = a?.adjusted === true ? 1 : 0;
  const ab = b?.adjusted === true ? 1 : 0;
  if (aa !== ab) return aa - ab;
  const sa = normScore(a?.score);
  const sb = normScore(b?.score);
  if (sa !== sb) return sb - sa;
  const ua = normUpdatedAt(a?.updatedAt);
  const ub = normUpdatedAt(b?.updatedAt);
  if (ua !== ub) return ua - ub;
  let c = cmpStr(String(a?.playerId ?? ""), String(b?.playerId ?? ""));
  if (c !== 0) return c;
  c = cmpStr(String(a?.cohort ?? "default"), String(b?.cohort ?? "default"));
  if (c !== 0) return c;
  c = cmpStr(String(a?.runId ?? ""), String(b?.runId ?? ""));
  if (c !== 0) return c;
  return cmpStr(String(a?.scope ?? ""), String(b?.scope ?? ""));
}

// A combined browse page can contain multiple signed Bricks rulesets. A
// score on a different board must not consume a rank, even across shards.
function bricksBoard(row) {
  return row?.receipt?.appId === "bricks" && (row.trust === "audited" || row.trust === "verified")
    ? competitionKey(row.receipt, row.cohort) : null;
}

function assignCompetitionRanks(rows, { groupByTrust = false } = {}) {
  const boards = new Map();
  for (let i = 0; i < rows.length; i++) {
    const board = bricksBoard(rows[i]);
    if (board !== null) {
      if (!boards.has(board)) boards.set(board, []);
      boards.get(board).push(rows[i]);
    }
    const prev = i > 0 ? rows[i - 1] : null;
    const tied = prev && prev.score === rows[i].score && (
      !groupByTrust || (
        prev.trust === rows[i].trust &&
        Boolean(prev.nextTickAssisted) === Boolean(rows[i].nextTickAssisted) &&
        Boolean(prev.offline) === Boolean(rows[i].offline) &&
        Boolean(prev.adjusted) === Boolean(rows[i].adjusted)
      )
    );
    rows[i].rank = tied ? prev.rank : i + 1;
  }
  // Browse order prioritizes evidence tiers. Within a signed competition
  // the high score wins whether it was live-witnessed or replay-verified.
  for (const group of boards.values()) {
    group.sort((a,b) => b.score - a.score);
    for (let i = 0; i < group.length; ++i) {
      const previous = group[i - 1];
      group[i].rank = previous && previous.score === group[i].score ? previous.rank : i + 1;
    }
  }
  return rows;
}

// Keep each winning row and its proof together.
// A cached receipt object is reused across board reads, so remember its key.
const replayKeys = new WeakMap();
function replayKey(playerId, receipt, cohort, scope = "") {
  const memo = receipt && typeof receipt === "object" ? replayKeys.get(receipt) : undefined;
  if (memo && memo.playerId === playerId && memo.cohort === cohort && memo.scope === scope) return memo.key;
  const key = JSON.stringify([scope, playerId, competitionKey(receipt, cohort)]);
  if (receipt && typeof receipt === "object") replayKeys.set(receipt, { playerId, cohort, scope, key });
  return key;
}

function betterReplay(candidate, previous) {
  return !previous || candidate.score > previous.score ||
    (candidate.score === previous.score && compareLeaderboardRows(candidate, previous) < 0);
}

// Pure deterministic shard merge (S13.11):
// `topN(mergeShardStandings(perGameShards)) === topN(global)` with ties,
// strict weak ordering, trust/mode intersection, and hard Pool exclusion.
export function mergeShardStandings(shards, { limit = GLOBAL_LIMIT, includeOffline = false, trust = null, mode = null } = {}) {
  if (!Array.isArray(shards)) return [];
  if (mode !== undefined && mode !== null && mode !== "continuous" && mode !== "next_tick" && mode !== "all") return [];
  const cap = Number.isInteger(limit) && limit > 0 ? Math.min(limit, 1000) : GLOBAL_LIMIT;
  const bestByKey = new Map();
  for (const shard of shards) {
    if (!Array.isArray(shard)) continue;
    for (const raw of shard) {
      if (!raw || typeof raw !== "object") continue;
      if (isPoolExcluded(raw.scope) || isPoolExcluded(raw.appId) || isPoolExcluded(raw.game)) continue;
      if (!TRUST_SET.has(raw.trust)) continue;
      const score = validFiniteScore(raw.score);
      if (score === null) continue;
      if (typeof raw.playerId !== "string" || !raw.playerId) continue;
      const normIds = [raw.scope, raw.appId, raw.game]
        .filter(v => typeof v === "string")
        .map(v => normalizeScopeToken(v))
        .filter(Boolean);
      const normScope = normIds[0] ?? "";
      // Reject conflicting non-empty board identifiers so scope precedence cannot bypass super-board validation.
      if (normIds.some(id => id !== normScope)) continue;
      if (hasSuperBoard(normScope) && (!validPoints(normScope, score) || (raw.metric !== undefined && raw.metric !== "points"))) continue;
      const cohort = typeof raw.cohort === "string" && raw.cohort ? raw.cohort : "default";
      // Non-boolean truthy/null/corrupt flag values fail closed so claims never launder into `verified`.
      const asFlag = v => v !== undefined && v !== false && v !== 0;
      const offline = asFlag(raw.offline) || raw.trust === "offline";
      const nextTickAssisted = asFlag(raw.nextTickAssisted);
      const adjusted = asFlag(raw.adjusted);
      // Prevent laundering assisted/adjusted claims into verified/audited tiers.
      let effTrust = offline ? "offline" : raw.trust;
      if (!offline && (effTrust === "verified" || effTrust === "audited") && (nextTickAssisted || adjusted)) {
        effTrust = "self_reported";
      }
      if (offline && !includeOffline) continue;
      // Strict intersection (AND) of `mode` and `trust`.
      if (mode === "next_tick") {
        if (!nextTickAssisted) continue;
      } else if (mode === "continuous") {
        if (nextTickAssisted) continue;
      }
      if (trust && trust !== "all") {
        if (trust === "verified_tier") {
          if ((effTrust !== "audited" && effTrust !== "verified") || nextTickAssisted || offline || adjusted) continue;
        } else if (trust === "verified" || trust === "audited") {
          if (effTrust !== trust || nextTickAssisted || offline || adjusted) continue;
        } else if (trust === "self_reported") {
          if (effTrust !== "self_reported" || offline) continue;
          if (mode !== "next_tick" && nextTickAssisted) continue;
        } else if (trust === "step_assisted") {
          if (!nextTickAssisted || offline) continue;
        } else if (trust === "offline") {
          if (!offline) continue;
        } else {
          continue;
        }
      }
      // Merge already classified rows. A receipt never upgrades a trust tier.
      const replay = (effTrust === "verified" || effTrust === "audited") &&
        typeof raw.receipt?.buildSha256 === "string" && /^[a-f0-9]{64}$/.test(raw.receipt.buildSha256) &&
        (raw.receipt.gameMode == null || typeof raw.receipt.gameMode === "string");
      const key = replay
        ? replayKey(raw.playerId, raw.receipt, cohort, normScope)
        : JSON.stringify([raw.playerId, effTrust, nextTickAssisted, offline, adjusted, normScope, cohort]);
      const cand = {
        ...raw,
        scope: normScope,
        cohort,
        score,
        trust: effTrust,
        offline,
        nextTickAssisted,
        adjusted,
        updatedAt: normUpdatedAt(raw.updatedAt),
      };
      const existing = bestByKey.get(key);
      if (replay ? betterReplay(cand, existing) : !existing || compareLeaderboardRows(cand, existing) < 0) {
        bestByKey.set(key, cand);
      }
    }
  }
  const merged = [...bestByKey.values()].sort(compareLeaderboardRows).slice(0, cap);
  return assignCompetitionRanks(merged, { groupByTrust: !trust || trust === "all" || trust === "offline" });
}

class LeagueError extends Error {
  constructor(message, status) { super(message); this.status = status; }
}
function check(value, message, status = 400) {
  if (!value) throw new LeagueError(message, status);
}

function hasProtoKeys(value) {
  if (!value || typeof value !== "object") return false;
  for (const key of Object.getOwnPropertyNames(value)) {
    if (PROTO_KEYS.has(key)) return true;
  }
  return false;
}

function validText(raw, maxLen) {
  if (typeof raw !== "string") return "";
  const text = raw.trim().normalize("NFC");
  if (!text || [...text].length > maxLen) return "";
  if (INVALID_TEXT_RE.test(text)) return "";
  if (!/\S/u.test(text)) return "";
  return text;
}

function cleanMetric(raw) {
  if (raw == null || raw === "") return "points";
  const text = validText(raw, 64);
  if (!text || HTML_ANGLE_RE.test(text)) return null;
  return text;
}

function cleanReadRunId(raw) {
  return typeof raw === "string" && READ_RUN_ID_RE.test(raw) ? raw : null;
}

function poolResponse(method, rawTarget) {
  const scope = normalizeScopeToken(rawTarget) || "pool";
  if (method === "POST") {
    return Response.json(
      { disabled: true, reason: "pool_has_no_score", error: "Pool has no score or leaderboard." },
      { status: 403, headers },
    );
  }
  return Response.json(
    {
      format: "id.leaderboard/v1",
      scope,
      disabled: true,
      reason: "pool_has_no_score",
      rows: [],
      selfReportedRows: [],
      stepAssistedRows: [],
      offlineRows: [],
    },
    { status: 200, headers },
  );
}

function database(storage) {
  const query = (sql, ...args) => storage.sql.exec(sql, ...args).toArray();
  if (!ready.has(storage)) {
    query("CREATE TABLE IF NOT EXISTS league_players(id TEXT PRIMARY KEY, name TEXT NOT NULL, avatar TEXT NOT NULL)");
    query(`CREATE TABLE IF NOT EXISTS league_scores(
      id TEXT NOT NULL, game TEXT NOT NULL, difficulty INTEGER NOT NULL, score INTEGER NOT NULL,
      PRIMARY KEY(id,game,difficulty))`);
    query("CREATE INDEX IF NOT EXISTS league_top ON league_scores(game,difficulty,score DESC,id)");
    query("CREATE TABLE IF NOT EXISTS league_follows(viewer TEXT NOT NULL, player TEXT NOT NULL, PRIMARY KEY(viewer,player))");
    query("CREATE INDEX IF NOT EXISTS league_followers ON league_follows(player)");
    query(`CREATE TABLE IF NOT EXISTS league_entries(
      id TEXT NOT NULL, scope TEXT NOT NULL, cohort TEXT NOT NULL DEFAULT 'default',
      score REAL NOT NULL, metric TEXT, trust TEXT NOT NULL DEFAULT 'self_reported',
      next_tick_assisted INTEGER NOT NULL DEFAULT 0, adjusted INTEGER NOT NULL DEFAULT 0,
      offline INTEGER NOT NULL DEFAULT 0, run_id TEXT, updated_at INTEGER NOT NULL,
      PRIMARY KEY(id,scope,cohort,trust,next_tick_assisted,adjusted,offline))`);
    query("CREATE INDEX IF NOT EXISTS league_entries_board ON league_entries(scope,cohort,trust,score DESC,updated_at ASC,id ASC)");
    query("CREATE INDEX IF NOT EXISTS league_entries_owner ON league_entries(id)");
    query("CREATE TABLE IF NOT EXISTS league_optout(id TEXT PRIMARY KEY, withdrawn_at INTEGER NOT NULL)");
    query("CREATE TABLE IF NOT EXISTS league_optout_watermarks(id TEXT PRIMARY KEY, withdrawn_at INTEGER NOT NULL)");
    query(`CREATE TABLE IF NOT EXISTS league_moderation(
      target_key TEXT PRIMARY KEY, kind TEXT NOT NULL, scope TEXT, reason TEXT, created_at INTEGER NOT NULL)`);
    initializeWake(query);
    initializeVerifiedWake(query);
    ready.add(storage);
  }
  return query;
}

function tableExists(query, name) {
  return query("SELECT 1 AS ok FROM sqlite_master WHERE type='table' AND name=?", name).length > 0;
}

async function d1All(db, sql, ...args) {
  const stmt = db.prepare(sql);
  const res = await (args.length ? stmt.bind(...args) : stmt).all();
  return Array.isArray(res) ? res : (res?.results ?? []);
}

const existingTables = new WeakMap();
async function d1TableExists(db, name) {
  if (!db || typeof db.prepare !== "function") return false;
  const known = existingTables.get(db);
  if (known?.has(name)) return true;
  try {
    const rows = await d1All(db, "SELECT 1 AS ok FROM sqlite_master WHERE type='table' AND name=?", name);
    if (rows.length > 0) {
      let set = known;
      if (!set) existingTables.set(db, set = new Set());
      set.add(name);
      return true;
    }
    return false;
  } catch (err) {
    // Only explicit missing-table errors for the queried table map to false; re-throw transient D1 failures.
    const msg = String(err?.message ?? err);
    if (/timeout|busy|unavailable|locked|network/i.test(msg)) throw err;
    const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    if (new RegExp(`no such table:\\s*${escaped}\\b`, "i").test(msg)) return false;
    throw err;
  }
}

async function command(request, maxBytes = LEGACY_BODY_LIMIT) {
  const ctParts = (request.headers.get("content-type") ?? "").split(";");
  const mediaType = ctParts[0]?.trim().toLowerCase();
  check(mediaType === "application/json", "Expected JSON.", 415);
  for (let i = 1; i < ctParts.length; i++) {
    const part = ctParts[i].trim();
    if (!part) continue;
    const eq = part.indexOf("=");
    if (eq === -1) continue;
    if (part.slice(0, eq).trim().toLowerCase() === "charset") {
      const val = part.slice(eq + 1).trim();
      const quoted = val.startsWith('"');
      check(quoted === val.endsWith('"'), "Expected UTF-8 JSON.", 415);
      const charset = (quoted ? val.slice(1, -1) : val).toLowerCase();
      check(charset === "utf-8", "Expected UTF-8 JSON.", 415);
    }
  }
  const size = Number(request.headers.get("content-length"));
  check(size > 0 && size <= maxBytes, "Use a small JSON request.", 413);
  const bytes = await request.arrayBuffer();
  check(bytes.byteLength === size, "Request length mismatch.");
  let message;
  try {
    message = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  } catch { throw new LeagueError("Invalid JSON.", 400); }
  check(
    message && typeof message === "object" && !Array.isArray(message) && Object.getPrototypeOf(message) === Object.prototype,
    "Select a league action.",
  );
  check(!hasProtoKeys(message), "Unexpected league fields.");
  check(typeof message.action === "string", "Select a league action.");
  return message;
}

function withdrawPlayer(query, viewer) {
  const now = Date.now();
  query("DELETE FROM league_follows WHERE viewer=? OR player=?", viewer, viewer);
  query("DELETE FROM wake_rankings WHERE id=?", viewer);
  query("DELETE FROM wake_verified WHERE id=?", viewer);
  query("DELETE FROM wake_proofs WHERE id=?", viewer);
  query("DELETE FROM league_scores WHERE id=?", viewer);
  query("DELETE FROM league_entries WHERE id=?", viewer);
  if (tableExists(query, "private_board_receipts"))
    query("DELETE FROM private_board_receipts WHERE owner=?", viewer);
  query("DELETE FROM league_players WHERE id=?", viewer);
  query(
    `INSERT INTO league_optout(id, withdrawn_at) VALUES(?,?)
     ON CONFLICT(id) DO UPDATE SET withdrawn_at=MAX(league_optout.withdrawn_at, excluded.withdrawn_at)`,
    viewer,
    now,
  );
  // Permanent watermark: survives profile rejoin so pre-withdrawal runs_public rows never resurrect.
  query(
    `INSERT INTO league_optout_watermarks(id, withdrawn_at) VALUES(?,?)
     ON CONFLICT(id) DO UPDATE SET withdrawn_at=MAX(league_optout_watermarks.withdrawn_at, excluded.withdrawn_at)`,
    viewer,
    now,
  );
}

function resolveLeagueProfile(query, viewer, message, allowPortrait) {
  const existing = query("SELECT name, avatar FROM league_players WHERE id=?", viewer)[0] || null;
  let name;
  if (message.name !== undefined) {
    name = validText(message.name, 24);
    check(name, "Use a display name of 1–24 characters.");
  } else {
    const existingName = validText(existing?.name, 24);
    let profileName = "";
    if (!existingName && tableExists(query, "profile_identities")) {
      const nick = query("SELECT default_nickname FROM profile_identities WHERE id=?", viewer)[0]?.default_nickname;
      profileName = validText(nick, 24);
    }
    if (!existingName && !profileName && tableExists(query, "display_profiles")) {
      const alias = query("SELECT alias FROM display_profiles WHERE id=?", viewer)[0]?.alias;
      profileName = validText(alias, 24);
    }
    name = existingName || profileName || validText(defaultIdentityFor(viewer).displayName, 24) || viewer.slice(0, 12);
  }
  let avatar;
  if (message.avatar !== undefined) {
    check(
      LEGACY_AVATARS.has(message.avatar) || (allowPortrait && validPortrait(message.avatar)),
      "Select a player avatar.",
    );
    avatar = message.avatar;
  } else {
    const existingAvatar = existing?.avatar && (LEGACY_AVATARS.has(existing.avatar) || validPortrait(existing.avatar))
      ? existing.avatar
      : "";
    let cardAvatar = "";
    if (!existingAvatar && tableExists(query, "profile_cards")) {
      const raw = query("SELECT avatar FROM profile_cards WHERE id=?", viewer)[0]?.avatar;
      if (LEGACY_AVATARS.has(raw) || validPortrait(raw)) cardAvatar = raw;
    }
    avatar = existingAvatar || cardAvatar || encodePortrait(portraitFor(viewer));
  }
  return { name, avatar };
}

function update(query, viewer, game, difficulty, message) {
  const only = (...fields) => check(Object.keys(message).every(k => k === "action" || fields.includes(k)),
    "Unexpected league fields.");
  switch (message.action) {
    case "profile": {
      only("name", "avatar");
      const { name, avatar } = resolveLeagueProfile(query, viewer, message, true);
      query(`INSERT INTO league_players VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET
        name=excluded.name, avatar=excluded.avatar`, viewer, name, avatar);
      query("DELETE FROM league_optout WHERE id=?", viewer);
      break;
    }
    case "score": {
      only("score");
      const { score } = message;
      check(validPoints(game, score), "Invalid score.");
      check(query("SELECT 1 FROM league_players WHERE id=?", viewer).length,
        "Publish your profile before posting a score.", 409);
      query(`INSERT INTO league_scores VALUES(?,?,?,?) ON CONFLICT(id,game,difficulty)
        DO UPDATE SET score=excluded.score WHERE excluded.score > league_scores.score`,
        viewer, game, difficulty, score);
      break;
    }
    case "follow": {
      only("id", "follow");
      const { id, follow } = message;
      check(publisher(id) && id !== viewer && typeof follow === "boolean", "Select another player.");
      if (!follow) {
        query("DELETE FROM league_follows WHERE viewer=? AND player=?", viewer, id);
        break;
      }
      check(query("SELECT 1 FROM league_players WHERE id=?", id).length, "Unknown player.", 404);
      query("INSERT OR IGNORE INTO league_follows VALUES(?,?)", viewer, id);
      // This check and the insert share a transaction. Retrying the 100th follow is safe.
      check(query("SELECT count(*) AS n FROM league_follows WHERE viewer=?", viewer)[0].n <= 100,
        "Unfollow someone first. You can follow up to 100 players.", 409);
      break;
    }
    case "withdraw":
      only();
      withdrawPlayer(query, viewer);
      break;
    default:
      throw new LeagueError("Unknown league action.", 400);
  }
}

function standings(query, viewer, game, difficulty, friends) {
  const moderation = loadModeration(query, game);
  const isHidden = moderation.hasAny ? id => moderation.isBlocked(id, null) : null;
  const profile = viewer && query("SELECT id,name,avatar FROM league_players WHERE id=?", viewer)[0] || null;
  const rawFollowing = !viewer ? [] : query(`SELECT id,name,avatar FROM league_follows f
    JOIN league_players p ON f.player=p.id WHERE viewer=? ORDER BY name,id`, viewer);
  const following = isHidden ? rawFollowing.filter(r => !isHidden(r.id)) : rawFollowing;
  const isSuper = hasSuperBoard(game);
  const rawBest = profile && (!isHidden || !isHidden(viewer))
    ? query("SELECT score FROM league_scores WHERE id=? AND game=? AND difficulty=?",
      viewer, game, difficulty)[0]?.score ?? null
    : null;
  const best = rawBest !== null && validPoints(game, rawBest) ? rawBest : null;
  // Filter moderated players and invalid scores *before* competition ranking and taking the top 100.
  const limitSql = isHidden || isSuper ? "" : " LIMIT 100";
  const rawRows = friends
    ? query(`SELECT id,name,avatar,score FROM
        (SELECT player AS id FROM league_follows WHERE viewer=? UNION ALL SELECT ?)
        JOIN league_scores USING(id) JOIN league_players USING(id)
        WHERE game=? AND difficulty=? ORDER BY score DESC,id`, viewer, viewer, game, difficulty)
    : query(`SELECT id,name,avatar,score FROM league_scores JOIN league_players USING(id)
        WHERE game=? AND difficulty=? ORDER BY score DESC,id${limitSql}`, game, difficulty);
  const visibleRows = rawRows.filter(r => (!isHidden || !isHidden(r.id)) && validPoints(game, r.score));
  const rows = friends ? visibleRows : visibleRows.slice(0, 100);
  for (const [i, row] of rows.entries()) {
    row.rank = i && rows[i-1].score === row.score ? rows[i-1].rank : i + 1;
  }
  return { viewer, profile, following, rows, best, selfReported: true };
}

function checkPageAccess(query, scope, viewer, write = false) {
  const match = PAGE_SCOPE_RE.exec(scope);
  if (!match) return;
  const pageId = match[1];
  if (!tableExists(query, "pages")) throw new LeagueError("Page not found.", 404);
  const page = query("SELECT id,owner,scope FROM pages WHERE id=?", pageId)[0];
  if (!page) throw new LeagueError("Page not found.", 404);
  if (viewer && page.owner === viewer) return;
  if (!write && page.scope === "public") return;
  // Uniform 404 prevents private-page existence oracles and blocks non-owner POSTs.
  throw new LeagueError("Page not found.", 404);
}

function parseBoolParam(raw, fallback = false, errorMessage = "Invalid includeOffline parameter.") {
  if (raw == null) return fallback;
  if (raw === "true" || raw === "1") return true;
  if (raw === "false" || raw === "0") return false;
  throw new LeagueError(errorMessage, 400);
}

function parseNonNegIntParam(raw, name) {
  check(/^(0|[1-9][0-9]*)$/.test(raw), `Invalid ${name} parameter.`);
  const n = Number(raw);
  check(Number.isSafeInteger(n) && n >= 0, `Invalid ${name} parameter.`);
  return n;
}

function parseGeneralizedParams(params) {
  const allowed = new Set([
    "scope",
    "cohort",
    "filter",
    "includeOffline",
    "trust",
    "mode",
    "build",
    "revision",
    "since",
    "until",
    "limit",
    "offset",
    "cursor",
    "aroundViewer",
    "ruleset",
  ]);
  for (const key of params.keys()) {
    check(allowed.has(key) && params.getAll(key).length === 1, "Unexpected league parameters.");
  }
  const scope = params.get("scope");
  check(typeof scope === "string" && (SCOPE_RE.test(scope) || PAGE_SCOPE_RE.test(scope)), "Select a valid scope.");
  const cohortRaw = params.get("cohort");
  const rawRuleset = params.get("ruleset");
  const ruleset = rawRuleset === null ? null : Number(rawRuleset);
  if (ruleset !== null) check(scope === "pacifism" && /^[0-9]{2}$/.test(rawRuleset) &&
    isPacifismRuleset(ruleset) && (cohortRaw === null || cohortRaw === "all"), "Invalid Pacifism ruleset.");
  const cohort = cohortRaw == null ? (ruleset === null ? "default" : "all") : cohortRaw;
  check(cohort === "all" || (cohort !== "." && cohort !== ".." && COHORT_RE.test(cohort)), "Invalid cohort.");
  const filter = params.get("filter") ?? "global";
  check(FILTERS.has(filter), "Invalid filter.");
  const includeOffline = parseBoolParam(params.get("includeOffline"), false, "Invalid includeOffline parameter.");
  const aroundViewer = parseBoolParam(params.get("aroundViewer"), false, "Invalid aroundViewer parameter.");
  const defaultLimit = filter === "global" ? GLOBAL_LIMIT : PRIVATE_LIMIT;
  const limitRaw = params.get("limit");
  let limit = defaultLimit;
  if (limitRaw !== null) {
    check(/^[1-9][0-9]*$/.test(limitRaw), "Invalid limit parameter.");
    const parsedLimit = Number(limitRaw);
    check(Number.isSafeInteger(parsedLimit) && parsedLimit >= 1, "Invalid limit parameter.");
    limit = Math.min(parsedLimit, MAX_PAGE_LIMIT);
  }
  const offsetRaw = params.get("offset");
  const cursorRaw = params.get("cursor");
  const parsedOffset = offsetRaw !== null ? parseNonNegIntParam(offsetRaw, "offset") : null;
  const parsedCursor = cursorRaw !== null ? parseNonNegIntParam(cursorRaw, "cursor") : null;
  if (parsedOffset !== null && parsedCursor !== null) {
    check(parsedOffset === parsedCursor, "Conflicting offset and cursor parameters.");
  }
  const offset = parsedCursor ?? parsedOffset ?? 0;
  const modeParam = params.get("mode");
  if (modeParam != null) check(MODES.has(modeParam), "Invalid mode.");
  const trustParam = params.get("trust");
  if (trustParam != null) check(TRUST_FILTERS.has(trustParam), "Invalid trust filter.");
  const mode = modeParam ?? (
    trustParam === "step_assisted"
      ? "next_tick"
      : (trustParam === "all" || trustParam === "offline")
        ? "all"
        : "continuous"
  );
  const trustFilter = trustParam ?? (mode === "next_tick" ? "step_assisted" : "verified_tier");
  const build = params.get("build");
  const revision = params.get("revision");
  if (build !== null) check(/^[a-f0-9]{64}$/.test(build), "Invalid build digest.");
  if (revision !== null) check(/^[a-f0-9]{40}$/.test(revision), "Invalid release revision.");
  const timestamp = name => {
    if (!params.has(name)) return null;
    const value = params.get(name);
    check(/^(0|[1-9][0-9]{0,15})$/.test(value) && Number.isSafeInteger(+value), "Invalid receipt date.");
    return +value;
  };
  const since = timestamp("since"), until = timestamp("until");
  check(since === null || until === null || since <= until, "Invalid receipt date range.");
  const windowed = [build, revision, since, until].some(v => v !== null);
  if (windowed) check(["verified_tier", "verified", "audited"].includes(trustFilter) && mode !== "next_tick",
    "Release filters require verified standings.");
  return {
    build,
    revision,
    since,
    until,
    windowed,
    scope,
    cohort,
    cohortProvided: cohortRaw != null,
    ruleset,
    filter,
    includeOffline,
    mode,
    modeParam,
    trustFilter,
    limit,
    offset,
    aroundViewer,
  };
}

function loadModeration(query, scope) {
  const players = new Set();
  const runs = new Set();
  const rows = query("SELECT target_key, kind, scope FROM league_moderation WHERE scope IS NULL OR scope='' OR scope=?", scope);
  for (const row of rows) {
    if (row.kind === "player") players.add(row.target_key);
    else if (row.kind === "run") runs.add(row.target_key);
  }
  const hasAny = players.size > 0 || runs.size > 0;
  const isBlocked = (playerId, runId) =>
    hasAny && (
      players.has(playerId) ||
      players.has(`${scope}:${playerId}`) ||
      Boolean(runId && (runs.has(runId) || runs.has(`${scope}:${runId}`)))
    );
  return { hasAny, isBlocked };
}

function loadOptout(query) {
  const set = new Set();
  for (const row of query("SELECT id FROM league_optout")) set.add(row.id);
  return set;
}

function loadOptoutWatermarks(query) {
  const map = new Map();
  for (const row of query("SELECT id, withdrawn_at FROM league_optout_watermarks")) {
    if (typeof row.withdrawn_at === "number" && Number.isFinite(row.withdrawn_at)) {
      map.set(row.id, row.withdrawn_at);
    }
  }
  return map;
}

function resolveFriendsSet(query, viewer) {
  const allowed = new Set([viewer]);
  for (const row of query("SELECT player FROM league_follows WHERE viewer=?", viewer)) {
    if (publisher(row.player)) allowed.add(row.player);
  }
  const blocked = new Set();
  if (tableExists(query, "social_edges")) {
    for (const row of query("SELECT peer, blocked FROM social_edges WHERE owner=?", viewer)) {
      if (!publisher(row.peer)) continue;
      if (row.blocked) blocked.add(row.peer);
      else allowed.add(row.peer);
    }
  }
  if (tableExists(query, "social_pairs")) {
    for (const row of query("SELECT a, b FROM social_pairs WHERE accepted=1 AND (a=? OR b=?)", viewer, viewer)) {
      const peer = row.a === viewer ? row.b : row.a;
      if (publisher(peer)) allowed.add(peer);
    }
  }
  for (const peer of blocked) {
    if (peer !== viewer) allowed.delete(peer);
  }
  return allowed;
}

function validRunTimestamp(value) {
  return typeof value === "number" && Number.isFinite(value) && value >= 0;
}

function validUpdatedAt(row) {
  // `runs_public.updated_at` is INTEGER NOT NULL; require a finite non-negative number with no fallback.
  if (!validRunTimestamp(row.updated_at)) return null;
  return row.updated_at === 0 ? 0 : row.updated_at;
}

// Host receipts attest to the reviewed build at issuance. Once the
// installed module changes, require its immutable release descriptor as
// well. Cache only successful first-party lookups within this actor.
const releases = new WeakMap();
async function historicalBuild(env, claims) {
  if (!env.PACKAGES || !/^[0-9a-f]{40}$/.test(claims.revision)) return false;
  let cache = releases.get(env);
  if (!cache) releases.set(env, cache = new Map());
  let doc = cache.get(claims.revision);
  if (!doc) {
    const item = await env.PACKAGES.get("validators-v1-release-" + claims.revision + ".json");
    if (!item || item.size > 1024 * 1024) return false;
    doc = await item.json();
    if (doc.schema !== "id.validator.release/v1" || doc.revision !== claims.revision ||
        doc.abi !== "id.roc-web-wasm/v1" || !Array.isArray(doc.apps)) return false;
    if (cache.size >= 16) cache.delete(cache.keys().next().value);
    cache.set(claims.revision, doc);
  }
  return doc.abi === claims.abi && doc.apps.some(app => app.appId === claims.appId &&
    app.buildSha256 === claims.buildSha256 && app.validatorSha256 === claims.validatorSha256);
}

const PROOF_CACHE_MAX = 4096;
const verifiedProofs = new WeakMap();
const keyPart = v => (v === null ? "N" : v === undefined ? "U" : typeof v === "number" ? (Object.is(v, -0) ? "D-0" : `D${v}`) : `S${String(v).length}:${v}`);
// One entry per run, compared field by field. A cold board read checks every
// row, so building and hashing a key with the whole receipt cost more than the
// rest of the read (#27997).
const PROOF_FIELDS = ["owner", "app_id", "trust", "settings_hash", "build_sha256", "final_state_hash", "proof_json"];
function sameProof(entry, issuer, row, release) {
  if (entry.issuer !== issuer || !Object.is(entry.score, row.score) ||
      entry.releaseBuild !== release?.buildSha256 || entry.releaseValidator !== release?.validatorSha256 ||
      entry.hasRelease !== Boolean(release)) return false;
  for (const field of PROOF_FIELDS) if (entry[field] !== row[field]) return false;
  return true;
}
async function officialProof(row, env) {
  if (!row.proof_json || !env?.verifyRunReceipt || !env.RUN_ISSUER ||
      !["verified", "audited"].includes(row.trust)) return null;
  const release = env.RUN_VALIDATORS?.[row.app_id];
  let cache = verifiedProofs.get(env);
  const hit = cache?.get(row.run_id);
  if (hit && sameProof(hit, env.RUN_ISSUER, row, release)) {
    cache.delete(row.run_id);
    cache.set(row.run_id, hit);
    return hit.value;
  }
  try {
    const { receipt, receiptObjectId } = JSON.parse(row.proof_json);
    const { signature, ...signed } = receipt;
    const { resultId, ...claims } = signed;
    if (claims.issuer !== env.RUN_ISSUER || claims.format !== "id.run.receipt/v1" ||
        claims.mode !== (row.trust === "audited" ? "live" : "replay") ||
        claims.playerId !== row.owner || claims.runId !== row.run_id || claims.appId !== row.app_id ||
        claims.score !== row.score || claims.settingsHash !== row.settings_hash ||
        claims.buildSha256 !== row.build_sha256 || claims.finalStateHash !== row.final_state_hash ||
        resultId !== sha256HexSync(canonicalRunJson(claims)) ||
        !await env.verifyRunReceipt(canonicalRunJson(signed), signature)) return null;
    if (claims.appId === "bricks" && claims.scoringPolicy !== undefined &&
        !validPoints("bricks", claims.score, claims.scoringPolicy)) return null;
    const installed = release && claims.buildSha256 === release.buildSha256 &&
      claims.validatorSha256 === release.validatorSha256;
    if (!installed && !await historicalBuild(env, claims)) return null;
    const value = { receipt, ...(receiptObjectId ? { receiptObjectId } : {}) };
    if (!cache) verifiedProofs.set(env, cache = new Map());
    cache.delete(row.run_id);
    if (cache.size >= PROOF_CACHE_MAX) cache.delete(cache.keys().next().value);
    const entry = { issuer: env.RUN_ISSUER, score: row.score, hasRelease: Boolean(release),
      releaseBuild: release?.buildSha256, releaseValidator: release?.validatorSha256, value };
    for (const field of PROOF_FIELDS) entry[field] = row[field];
    cache.set(row.run_id, entry);
    return value;
  } catch {
    return null;
  }
}

async function classifyRunRow(row, env) {
  if (row.status !== "ended") return null;
  if (!validRunTimestamp(row.started_at) || !validRunTimestamp(row.ended_at) || row.started_at > row.ended_at) {
    return null;
  }
  // Fail-closed strict integer flag checks (NULL/"0"/"1"/corrupt never promote to verified).
  const offline = row.offline !== 0;
  const nextTickAssisted = row.next_tick_assisted === 1;
  const adjusted = row.settings_changed === 1 || row.restarted === 1;
  const flagsClean =
    (row.offline === 0 || (row.offline === 1 && row.trust === "verified")) &&
    row.replayed === 1 &&
    row.next_tick_assisted === 0 &&
    row.settings_changed === 0 &&
    row.restarted === 0;
  const proof = flagsClean ? await officialProof(row, env) : null;
  if (proof) return {
    trust: row.trust, offline: false, recordedOffline: offline, nextTickAssisted: false,
    adjusted: false, badge: proof.receipt.mode, ...proof,
  };
  if (offline) {
    return {
      trust: "offline",
      offline: true,
      nextTickAssisted,
      adjusted,
      badge: nextTickAssisted ? "offline * · step-assisted" : "offline *",
      offlineMarker: "*",
    };
  }
  return {
    trust: "self_reported",
    offline: false,
    nextTickAssisted,
    adjusted,
    badge: nextTickAssisted ? "step-assisted" : "self-reported",
  };
}

function chunk(list, size = IN_CHUNK) {
  const out = [];
  for (let i = 0; i < list.length; i += size) out.push(list.slice(i, i + size));
  return out;
}

async function readRunsPublicRows(db, scope, cohort, includeOffline, ownerList) {
  const cohortSql = cohort === "all"
    ? ""
    : cohort === "default"
      ? " AND (settings_hash='default' OR settings_hash='' OR settings_hash IS NULL)"
      : " AND settings_hash=?";
  const cohortArgs = cohort !== "all" && cohort !== "default" ? [cohort] : [];
  const offlineSql = includeOffline ? "" : " AND (offline=0 OR (offline=1 AND trust='verified' AND replayed=1))";
  const groups = ownerList ? chunk(ownerList, IN_CHUNK) : [null];
  if (groups.length === 1) {
    const owners = groups[0];
    const ownerSql = owners ? ` AND owner IN (${owners.map(() => "?").join(",")})` : "";
    const ownerArgs = owners ?? [];
    const sql = `SELECT run_id, owner, app_id, settings_hash, started_at, ended_at, status,
        build_sha256, final_state_hash, json_extract(header_json, '$.scoreProof') AS proof_json,
        score, metric, trust, replayed, offline, next_tick_assisted, settings_changed, restarted, updated_at
      FROM runs_public
      WHERE app_id=? AND status='ended' AND score IS NOT NULL${cohortSql}${offlineSql}${ownerSql}
      ORDER BY score DESC, updated_at ASC`;
    return d1All(db, sql, scope, ...cohortArgs, ...ownerArgs);
  }
  const results = [];
  for (const owners of groups) {
    const ownerSql = ` AND owner IN (${owners.map(() => "?").join(",")})`;
    const sql = `SELECT run_id, owner, app_id, settings_hash, started_at, ended_at, status,
        build_sha256, final_state_hash, json_extract(header_json, '$.scoreProof') AS proof_json,
        score, metric, trust, replayed, offline, next_tick_assisted, settings_changed, restarted, updated_at
      FROM runs_public
      WHERE app_id=? AND status='ended' AND score IS NOT NULL${cohortSql}${offlineSql}${ownerSql}
      ORDER BY score DESC, updated_at ASC`;
    const rows = await d1All(db, sql, scope, ...cohortArgs, ...owners);
    for (let i = 0; i < rows.length; i++) results.push(rows[i]);
  }
  return results;
}

function pushBest(map, row) {
  const prev = map.get(row.playerId);
  if (!prev || compareLeaderboardRows(row, prev) < 0) map.set(row.playerId, row);
}

function rankBucket(map, { groupByTrust = false } = {}) {
  const rows = [...map.values()].sort(compareLeaderboardRows).map(r => ({ ...r }));
  return assignCompetitionRanks(rows, { groupByTrust });
}

function combineAndRankAll(lists) {
  return assignCompetitionRanks(
    lists
      .flat()
      .map(r => ({ ...r }))
      .sort(compareLeaderboardRows),
    { groupByTrust: true },
  );
}

const DEFAULT_IDENTITY_CACHE = new Map();
const DEFAULT_IDENTITY_MAX = 4096;
function defaultIdentityFor(playerId) {
  let cached = DEFAULT_IDENTITY_CACHE.get(playerId);
  if (cached) return cached;
  cached = Object.freeze({
    avatarP2: encodePortrait(portraitFor(playerId)),
    displayName: defaultAlias(trueColor(playerId)),
  });
  if (DEFAULT_IDENTITY_CACHE.size >= DEFAULT_IDENTITY_MAX) {
    DEFAULT_IDENTITY_CACHE.clear();
  }
  DEFAULT_IDENTITY_CACHE.set(playerId, cached);
  return cached;
}

function enrichIdentity(query, buckets) {
  const ids = new Set();
  for (const list of buckets) for (const row of list) ids.add(row.playerId);
  if (!ids.size) return;
  const idList = [...ids];
  const leaguePlayers = new Map();
  const displayProfiles = new Map();
  const profileCards = new Map();
  const hasDisplayProfiles = tableExists(query, "display_profiles");
  const hasProfileCards = tableExists(query, "profile_cards");
  for (const part of chunk(idList, IN_CHUNK)) {
    const marks = part.map(() => "?").join(",");
    for (const row of query(`SELECT id, name, avatar FROM league_players WHERE id IN (${marks})`, ...part)) {
      leaguePlayers.set(row.id, row);
    }
    if (hasDisplayProfiles) {
      for (const row of query(`SELECT id, alias FROM display_profiles WHERE id IN (${marks})`, ...part)) {
        displayProfiles.set(row.id, row);
      }
    }
    if (hasProfileCards) {
      for (const row of query(`SELECT id, avatar FROM profile_cards WHERE id IN (${marks})`, ...part)) {
        profileCards.set(row.id, row);
      }
    }
  }
  // Never read `private_names` (`pet`).
  for (const list of buckets) {
    for (const row of list) {
      const lp = leaguePlayers.get(row.playerId);
      const dp = displayProfiles.get(row.playerId);
      const pc = profileCards.get(row.playerId);
      const lpAvatar = validPortrait(pc?.avatar) ? pc.avatar : validPortrait(lp?.avatar) ? lp.avatar : "";
      const lpName = validText(lp?.name, 24);
      const dpAlias = validText(dp?.alias, 24);
      const fallback = lpAvatar && (lpName || dpAlias) ? null : defaultIdentityFor(row.playerId);
      row.avatarP2 = lpAvatar || fallback.avatarP2;
      row.displayName = lpName || dpAlias || fallback.displayName;
    }
  }
}

// The operator-selected board replaces all other sources for this scope.
// Reapply withdrawals and moderation after the asynchronous signature pass.
function boardSnapshot(query, host, viewer, opts, id) {
  const { scope, filter, trustFilter, build, revision, since, until } = opts;
  const optout = loadOptout(query), cutoffs = loadOptoutWatermarks(query);
  const moderation = loadModeration(query, scope);
  const visible = filter === "friends" ? resolveFriendsSet(query, viewer) : filter === "mine" ? new Set([viewer]) : null;
  const candidates = [];
  for (const row of host.list(scope, id)) {
    const { owner, run_id, result_id, updated_at } = row;
    if (!publisher(owner) || optout.has(owner) || moderation.isBlocked(owner, run_id) ||
        visible && !visible.has(owner)) continue;
    let r;
    try { r = JSON.parse(row.proof); } catch { continue; }
    if (!isBoardReceipt(r) || r.playerId !== owner || r.runId !== run_id || r.resultId !== result_id ||
        r.issuer !== host.issuer || r.appId !== scope || r.board?.id !== id ||
        ![r.startedAt, r.receivedAt, r.elapsedMs, updated_at].every(validRunTimestamp) ||
        trustFilter !== "verified_tier" && boardTrust(r) !== trustFilter ||
        build && build !== r.buildSha256 || revision && revision !== r.revision ||
        since !== null && r.receivedAt < since || until !== null && r.receivedAt > until) continue;
    if (host.inputSetup({ owner, runId: run_id, appId: scope, buildSha256: r.buildSha256 }) !== r.board.input)
      continue;
    const cutoff = cutoffs.get(owner);
    if (cutoff !== undefined && !(r.startedAt > cutoff && r.receivedAt > cutoff &&
        r.startedAt + r.elapsedMs > cutoff && updated_at > cutoff)) continue;
    candidates.push(row);
  }
  return candidates;
}

async function privateStandings(query, host, env, viewer, opts, id, target) {
  const { scope, cohort, filter, includeOffline, trustFilter, mode, offset, limit, aroundViewer } = opts;
  const snapshot = boardSnapshot(query, host, viewer, opts, id);
  const proofs = snapshot.map(row => JSON.parse(row.proof));
  const ranked = await host.competition.standings(env, proofs, scope, id, target);
  check(scoreHost(env, scope) === host &&
    JSON.stringify(snapshot) === JSON.stringify(boardSnapshot(query, host, viewer, opts, id)),
    "Standings changed. Please retry.", 503);
  const results = new Map(proofs.map(r => [r.resultId, r]));
  const full = ranked.rows.map(row => {
    const r = results.get(row.resultId);
    // The board is public to readers of this private host. The owner's
    // evidence, settings, bindings, inputs and full receipt stay private.
    return { ...row, runId: r.runId, trust: boardTrust(r), metric: r.metric, cohort: id,
      source: "competition", buildSha256: r.buildSha256, revision: r.revision, receivedAt: r.receivedAt,
      recordedOffline: r.recordedOffline, ...(r.scoringPolicy ? { scoringPolicy: r.scoringPolicy } : {}),
      nextTickAssisted: false, adjusted: false, replayed: true };
  });
  const totalPlayers = full.length;
  const rows = full.slice(offset, offset + limit);
  const hasMore = offset + rows.length < totalPlayers;
  const index = viewer ? full.findIndex(r => r.playerId === viewer) : -1;
  const mine = full[index];
  const viewerWindow = aroundViewer && mine ?
    full.slice(Math.max(0, index - VIEWER_WINDOW_RADIUS), index + VIEWER_WINDOW_RADIUS + 1) : [];
  enrichIdentity(query, [rows, viewerWindow, mine ? [mine] : []]);
  return {
    format: "id.leaderboard/v1", board: id, scope, cohort, filter, includeOffline, trustFilter, mode, viewer,
    disabled: false, sources: { competition: true, runsPublic: false, entries: false, legacy: false },
    totalPlayers, offset, hasMore, nextCursor: hasMore ? String(offset + rows.length) : null,
    viewerRank: mine ? { rank: mine.rank, totalPlayers, score: mine.score, runId: mine.runId,
      trust: mine.trust, row: mine } : null,
    ...(aroundViewer ? { viewerWindow } : {}), rows, selfReportedRows: [], stepAssistedRows: [], offlineRows: [],
    ...(target ? { eligible: ranked.eligible } : {}),
  };
}

export async function privateBoardRank(env, host, viewer, receipt) {
  const opts = parseGeneralizedParams(new URLSearchParams({ scope: receipt.appId }));
  const query = database(host.storage);
  checkPageAccess(query, opts.scope, viewer, false);
  const result = await privateStandings(query, host, env, viewer, opts, receipt.board.id, receipt.resultId);
  return { rank: result.viewerRank?.rank ?? null, totalPlayers: result.totalPlayers, eligible: result.eligible };
}

async function generalizedStandings(query, env, viewer, opts) {
  const { scope, cohort, filter, includeOffline, trustFilter, mode, modeParam, ruleset } = opts;
  const limit = filter === "global" ? GLOBAL_LIMIT : PRIVATE_LIMIT;
  const optout = loadOptout(query);
  const optoutWatermarks = loadOptoutWatermarks(query);
  const moderation = loadModeration(query, scope);
  const allowedPlayers = filter === "friends" ? resolveFriendsSet(query, viewer) : filter === "mine" ? new Set([viewer]) : null;
  const hasOptout = optout.size > 0;
  const allowRow = (playerId, runId) =>
    publisher(playerId) &&
    (!hasOptout || !optout.has(playerId)) &&
    (!moderation.hasAny || !moderation.isBlocked(playerId, runId)) &&
    (!allowedPlayers || allowedPlayers.has(playerId));

  const verifiedMap = new Map();
  const selfMap = new Map();
  const stepMap = new Map();
  const offlineMap = new Map();
  const offlineStepMap = new Map();

  let runsPublicUsed = false;
  let entriesUsed = false;
  let legacyUsed = false;

  // Strictly disjoint bucket routing (zero shared mutable references; offline step-assisted never shadowed).
  const insertClassified = (row, declaredRuleset = null) => {
    // A signed run derives membership from the verified receipt, not a
    // submitted string or the D1 settings hash. Unknown historic rows
    // remain available in all-results views, never in a specific ruleset.
    if (ruleset !== null) {
      const r = row.receipt;
      const selected = r ? pacifismLevel({ initial: r.settings, mode: r.gameMode }) : declaredRuleset;
      if (selected !== ruleset) return;
    }
    if (opts.windowed) {
      const r = row.receipt;
      if (!r || (opts.build && r.buildSha256 !== opts.build) ||
          (opts.revision && r.revision !== opts.revision) || !Number.isSafeInteger(r.receivedAt) ||
          (opts.since !== null && r.receivedAt < opts.since) ||
          (opts.until !== null && r.receivedAt > opts.until)) return;
    }
    if (row.offline) {
      if (includeOffline) pushBest(row.nextTickAssisted ? offlineStepMap : offlineMap, row);
    } else if (row.nextTickAssisted) {
      pushBest(stepMap, row);
    } else if ((row.trust === "verified" || row.trust === "audited") && !row.adjusted) {
      // Preserve each build and settings cohort's best *together* with its
      // exact proof. A smaller witnessed result cannot hide a larger replay.
      if (trustFilter === "audited" && row.trust !== "audited" ||
          trustFilter === "verified" && row.trust !== "verified") return;
      // Older Bricks builds are opt-in. A revision or build filter still
      // requires the exact historical release proof above.
      if (scope === "bricks" && !opts.build && !opts.revision &&
          row.receipt.buildSha256 !== env.RUN_VALIDATORS?.bricks?.buildSha256) return;
      const key = replayKey(row.playerId, row.receipt, row.cohort);
      const prev = verifiedMap.get(key);
      if (betterReplay(row, prev)) verifiedMap.set(key, row);
    } else {
      pushBest(selfMap, row);
    }
  };

  // 1. D1 `runs_public` (fail closed when `!env?.GRAPH` or table missing; transient D1 errors propagate as 503).
  const hasRunsTable = await d1TableExists(env?.GRAPH, "runs_public");
  if (hasRunsTable) {
    runsPublicUsed = true;
    const ownerList = filter === "mine" ? [viewer] : filter === "friends" ? [...allowedPlayers] : null;
    if (!ownerList || ownerList.length > 0) {
      const batch = await readRunsPublicRows(env.GRAPH, scope, cohort, includeOffline, ownerList);
      const hasWatermarks = optoutWatermarks.size > 0;
      for (let i = 0; i < batch.length; i++) {
        const r = batch[i];
        if (r.app_id !== scope && isPoolExcluded(r.app_id)) continue;
        if (!allowRow(r.owner, r.run_id)) continue;
        const score = validFiniteScore(r.score);
        if (score === null) continue;
        if (hasSuperBoard(scope) && (!validPoints(scope, score) || cleanMetric(r.metric) !== "points")) continue;
        const updatedAt = validUpdatedAt(r);
        if (updatedAt === null) continue;
        if (hasWatermarks) {
          const cutoff = optoutWatermarks.get(r.owner);
          if (cutoff !== undefined) {
            const startedAt = validRunTimestamp(r.started_at) ? r.started_at : -Infinity;
            const endedAt = validRunTimestamp(r.ended_at) ? r.ended_at : -Infinity;
            if (!(startedAt > cutoff && endedAt > cutoff && updatedAt > cutoff)) continue;
          }
        }
        const cls = await classifyRunRow(r, env);
        if (!cls) continue;
        if (cls.offline && !includeOffline) continue;
        // Fast-path: skip allocating row objects when the player's current bucket best strictly wins on score.
        const targetMap = cls.offline
          ? (cls.nextTickAssisted ? offlineStepMap : offlineMap)
          : cls.nextTickAssisted
            ? stepMap
            : cls.receipt
              ? verifiedMap
              : selfMap;
        const prev = targetMap.get(r.owner);
        if (
          prev &&
          prev.trust === cls.trust &&
          prev.nextTickAssisted === cls.nextTickAssisted &&
          prev.offline === cls.offline &&
          prev.adjusted === cls.adjusted &&
          prev.score > score
        ) {
          continue;
        }
        const safeRunId = cleanReadRunId(r.run_id);
        const row = {
          playerId: r.owner,
          avatarP2: "",
          displayName: "",
          score,
          metric: cleanMetric(r.metric),
          trust: cls.trust,
          nextTickAssisted: cls.nextTickAssisted,
          adjusted: cls.adjusted,
          offline: cls.offline,
          cohort: String(r.settings_hash || "default"),
          badge: cls.badge,
          ...(cls.receipt ? { receipt: cls.receipt, recordedOffline: cls.recordedOffline } : {}),
          ...(cls.receiptObjectId ? { receiptObjectId: cls.receiptObjectId } : {}),
          ...(cls.offline ? { offlineMarker: "*" } : {}),
          ...(safeRunId ? { runId: safeRunId } : {}),
          updatedAt,
        };
        insertClassified(row);
      }
    }
  }

  // 2. DO `league_entries` (always `self_reported` or `offline`, never `verified`/`audited`).
  const entryRows = cohort === "all"
    ? query(
        "SELECT id, scope, cohort, score, metric, next_tick_assisted, adjusted, offline, run_id, updated_at FROM league_entries WHERE scope=?",
        scope,
      )
    : query(
        "SELECT id, scope, cohort, score, metric, next_tick_assisted, adjusted, offline, run_id, updated_at FROM league_entries WHERE scope=? AND cohort=?",
        scope,
        cohort,
      );
  if (entryRows.length) entriesUsed = true;
  for (const r of entryRows) {
    if (r.scope !== scope && isPoolExcluded(r.scope)) continue;
    if (!allowRow(r.id, r.run_id)) continue;
    const score = validFiniteScore(r.score);
    if (score === null) continue;
    if (hasSuperBoard(scope) && (!validPoints(scope, score) || cleanMetric(r.metric) !== "points")) continue;
    const offline = r.offline !== 0;
    if (offline && !includeOffline) continue;
    const nextTickAssisted = r.next_tick_assisted === 1;
    const adjusted = r.adjusted === 1;
    const safeRunId = cleanReadRunId(r.run_id);
    const row = {
      playerId: r.id,
      avatarP2: "",
      displayName: "",
      score,
      metric: cleanMetric(r.metric),
      trust: offline ? "offline" : "self_reported",
      nextTickAssisted,
      adjusted,
      offline,
      cohort: String(r.cohort || "default"),
      badge: offline
        ? (nextTickAssisted ? "offline * · step-assisted" : "offline *")
        : (nextTickAssisted ? "step-assisted" : "self-reported"),
      ...(offline ? { offlineMarker: "*" } : {}),
      ...(safeRunId ? { runId: safeRunId } : {}),
      updatedAt: normUpdatedAt(r.updated_at),
    };
    const declaredRuleset = /^2[1-8]$/.test(String(r.cohort)) ? Number(r.cohort) : null;
    insertClassified(row, declaredRuleset);
  }

  // 3. Legacy DO `league_scores` (Midway / Pacifism / solo / super boards -> `self_reported`).
  if (scope === "pacifism" || hasSoloBoard(scope) || hasSuperBoard(scope) || midway.has(scope)) {
    const filterDiff = ruleset ?? (cohort === "default"
      ? (scope === "pacifism" ? null : 2)
      : cohort !== "all" && /^(0|[1-9]\d{0,4})$/.test(cohort)
        ? Number(cohort)
        : null);
    const legacyRows = filterDiff !== null
      ? query("SELECT id, game, difficulty, score FROM league_scores WHERE game=? AND difficulty=?", scope, filterDiff)
      : cohort === "all"
        ? query("SELECT id, game, difficulty, score FROM league_scores WHERE game=?", scope)
        : [];
    if (legacyRows.length) legacyUsed = true;
    for (const r of legacyRows) {
      if (isPoolExcluded(r.game)) continue;
      if (!allowRow(r.id, null)) continue;
      const score = validFiniteScore(r.score);
      if (score === null || (hasSuperBoard(r.game) && !validPoints(r.game, score))) continue;
      pushBest(selfMap, {
        playerId: r.id,
        avatarP2: "",
        displayName: "",
        score,
        metric: "points",
        trust: "self_reported",
        nextTickAssisted: false,
        adjusted: false,
        offline: false,
        cohort: String(r.difficulty),
        badge: "self-reported",
        updatedAt: 0,
      });
    }
  }

  // 4. Legacy DO `wake_rankings` (`wake-rush` best/all -> `self_reported`) and `wake_verified` (`verified`).
  if (scope === "wake-rush") {
    const queryWakeCohort = (table, selectCols, joinSql = "") => {
      if (cohort === "all") {
        return query(`SELECT ${selectCols} FROM ${table}${joinSql} WHERE ${table}.category='best' AND ${table}.bucket='all'`);
      }
      if (cohort === "default") {
        return query(
          `SELECT ${selectCols} FROM ${table}${joinSql} WHERE ${table}.category='best' AND ${table}.bucket='all' AND ${table}.difficulty=0 AND ${table}.stage=0 AND ${table}.lap=0`,
        );
      }
      if (/^[0-2]$/.test(cohort)) {
        return query(
          `SELECT ${selectCols} FROM ${table}${joinSql} WHERE ${table}.category='best' AND ${table}.bucket='all' AND ${table}.difficulty=? AND ${table}.stage=0 AND ${table}.lap=0`,
          Number(cohort),
        );
      }
      const m = WAKE_COHORT_RE.exec(cohort);
      if (m) {
        return query(
          `SELECT ${selectCols} FROM ${table}${joinSql} WHERE ${table}.category='best' AND ${table}.bucket='all' AND ${table}.difficulty=? AND ${table}.stage=? AND ${table}.lap=?`,
          Number(m[1]),
          Number(m[2]),
          Number(m[3]),
        );
      }
      return [];
    };

    const wakeRows = queryWakeCohort(
      "wake_rankings",
      "wake_rankings.id, wake_rankings.difficulty, wake_rankings.stage, wake_rankings.lap, wake_rankings.score, wake_rankings.frames, wake_rankings.posted",
    );
    if (wakeRows.length) legacyUsed = true;
    for (const r of wakeRows) {
      if (!allowRow(r.id, null)) continue;
      const score = validFiniteScore(r.score);
      if (score === null) continue;
      pushBest(selfMap, {
        playerId: r.id,
        avatarP2: "",
        displayName: "",
        score,
        metric: "points",
        trust: "self_reported",
        nextTickAssisted: false,
        adjusted: false,
        offline: false,
        cohort: `${r.difficulty}:${r.stage}:${r.lap}`,
        badge: "self-reported",
        ...(Number.isSafeInteger(r.frames) && r.frames > 0 ? { frames: r.frames } : {}),
        updatedAt: normUpdatedAt(r.posted),
      });
    }

    if (
      tableExists(query, "wake_verified") &&
      tableExists(query, "wake_proofs") &&
      typeof env?.RUN_ISSUER === "string" &&
      env.RUN_ISSUER.length > 0 &&
      trustFilter !== "self_reported" &&
      trustFilter !== "audited" &&
      trustFilter !== "step_assisted" &&
      trustFilter !== "offline"
    ) {
      const joinSql = " INNER JOIN wake_proofs wp ON wp.artifact=wake_verified.artifact AND wp.id=wake_verified.id";
      const selectCols = "wake_verified.id, wake_verified.rules, wake_verified.build, wake_verified.difficulty, wake_verified.stage, wake_verified.lap, wake_verified.score, wake_verified.frames, wake_verified.posted, wake_verified.artifact, wp.evidence, wp.issuer, wp.receipt";
      const wakeVerifiedRows = queryWakeCohort("wake_verified", selectCols, joinSql);
      if (wakeVerifiedRows.length) legacyUsed = true;
      for (const r of wakeVerifiedRows) {
        if (r.issuer !== env.RUN_ISSUER) continue;
        if (!allowRow(r.id, r.artifact) || (r.evidence && !allowRow(r.id, r.evidence))) continue;
        const posted = typeof r.posted === "number" && Number.isFinite(r.posted) && r.posted >= 0 ? r.posted : -Infinity;
        if (optoutWatermarks.size > 0) {
          const cutoff = optoutWatermarks.get(r.id);
          if (cutoff !== undefined && !(posted > cutoff)) continue;
        }
        const score = validFiniteScore(r.score);
        if (score === null) continue;
        let receipt;
        if (typeof r.receipt !== "string" || !r.receipt) continue;
        try {
          receipt = JSON.parse(r.receipt);
          if (!receipt || typeof receipt !== "object" || Array.isArray(receipt)) continue;
        } catch {
          continue;
        }
        const rowCohort = `${r.difficulty}:${r.stage}:${r.lap}`;
        if (opts.windowed) {
          if ((opts.build && receipt.buildSha256 !== opts.build) ||
              (opts.revision && receipt.revision !== opts.revision) || !Number.isSafeInteger(receipt.receivedAt) ||
              (opts.since !== null && receipt.receivedAt < opts.since) ||
              (opts.until !== null && receipt.receivedAt > opts.until)) continue;
        }
        const safeRunId = cleanReadRunId(r.evidence || r.artifact);
        const row = {
          playerId: r.id,
          avatarP2: "",
          displayName: "",
          score,
          metric: "points",
          trust: "verified",
          nextTickAssisted: false,
          adjusted: false,
          offline: false,
          cohort: rowCohort,
          badge: "replay",
          ...(Number.isSafeInteger(r.frames) && r.frames > 0 ? { frames: r.frames } : {}),
          receipt,
          ...(safeRunId ? { runId: safeRunId } : {}),
          updatedAt: normUpdatedAt(r.posted),
        };
        const key = replayKey(row.playerId, receipt, rowCohort);
        const prev = verifiedMap.get(key);
        if (betterReplay(row, prev)) verifiedMap.set(key, row);
      }
    }
  }

  const bucketLimit = limit;
  const pageLimit = opts.limit ?? bucketLimit;
  const offset = opts.offset ?? 0;
  const aroundViewer = opts.aroundViewer === true;

  const allVerifiedRows = rankBucket(verifiedMap);
  const allSelfReportedRows = rankBucket(selfMap, { groupByTrust: true });
  const allStepAssistedRows = rankBucket(stepMap, { groupByTrust: true });
  const allOfflinePlainRows = includeOffline ? rankBucket(offlineMap, { groupByTrust: true }) : [];
  const allOfflineStepRows = includeOffline ? rankBucket(offlineStepMap, { groupByTrust: true }) : [];
  const allOfflineRows = includeOffline ? combineAndRankAll([allOfflinePlainRows, allOfflineStepRows]) : [];

  // Strict INTERSECTION (AND) of `mode` and `trustFilter` across the FULL ranked list before slicing.
  let fullRows;
  if (mode === "next_tick") {
    if (trustFilter === "verified_tier" || trustFilter === "verified" || trustFilter === "audited") {
      fullRows = [];
    } else if (trustFilter === "self_reported" || trustFilter === "step_assisted") {
      fullRows = allStepAssistedRows;
    } else if (trustFilter === "offline") {
      fullRows = includeOffline ? allOfflineStepRows : [];
    } else {
      // `mode=next_tick&trust=all`: disjoint online step-assisted + optional offline step-assisted.
      fullRows = combineAndRankAll([allStepAssistedRows, includeOffline ? allOfflineStepRows : []]);
    }
  } else if (trustFilter === "step_assisted") {
    // Explicit `mode=continuous` + `trust=step_assisted` is an empty intersection.
    fullRows = [];
  } else if (trustFilter === "verified_tier") {
    fullRows = allVerifiedRows;
  } else if (trustFilter === "verified") {
    fullRows = assignCompetitionRanks(allVerifiedRows.filter(r => r.trust === "verified").map(r => ({ ...r })));
  } else if (trustFilter === "audited") {
    fullRows = assignCompetitionRanks(allVerifiedRows.filter(r => r.trust === "audited").map(r => ({ ...r })));
  } else if (trustFilter === "self_reported") {
    fullRows = allSelfReportedRows;
  } else if (trustFilter === "offline") {
    fullRows = includeOffline
      ? (mode === "continuous" ? allOfflinePlainRows : allOfflineRows)
      : [];
  } else {
    // `trust === "all"`: merge strictly disjoint buckets ordered by `compareLeaderboardRows`.
    fullRows = combineAndRankAll([
      allVerifiedRows,
      allSelfReportedRows,
      mode === "continuous" ? [] : allStepAssistedRows,
      includeOffline ? (mode === "continuous" ? allOfflinePlainRows : allOfflineRows) : [],
    ]);
  }

  // For wake-rush, deduplicate per player across trust tiers and cohorts:
  // higher trust wins first (so a self-reported run never demotes a verified player
  // below lower-scoring verified players), breaking ties by compareLeaderboardRows.
  if (scope === "wake-rush" && fullRows.length > 1) {
    const bestByPlayer = new Map();
    for (const row of fullRows) {
      const prev = bestByPlayer.get(row.playerId);
      if (!prev || compareLeaderboardRows(row, prev) < 0) {
        bestByPlayer.set(row.playerId, row);
      }
    }
    if (bestByPlayer.size < fullRows.length) {
      const groupByTrust = trustFilter !== "verified_tier" && trustFilter !== "verified" && trustFilter !== "audited";
      fullRows = assignCompetitionRanks(
        [...bestByPlayer.values()].sort(compareLeaderboardRows),
        { groupByTrust },
      );
    }
  }

  const totalPlayers = fullRows.length;
  const rows = fullRows.slice(offset, offset + pageLimit);
  const hasMore = offset + rows.length < totalPlayers;
  const nextCursor = hasMore ? String(offset + rows.length) : null;

  const selfReportedRows = allSelfReportedRows.slice(0, bucketLimit);
  const stepAssistedRows = allStepAssistedRows.slice(0, bucketLimit);
  const offlineRows = allOfflineRows.slice(0, bucketLimit);

  const viewerIdx = viewer ? fullRows.findIndex(r => r.playerId === viewer) : -1;
  const viewerRow = viewerIdx >= 0 ? { ...fullRows[viewerIdx] } : null;
  const board = bricksBoard(viewerRow);
  const peers = board === null ? fullRows : fullRows.filter(row => bricksBoard(row) === board);
  const peerIdx = board === null ? viewerIdx : peers.findIndex(row => row.playerId === viewer);
  const viewerWindow = aroundViewer
    ? (peerIdx >= 0
        ? peers
            .slice(Math.max(0, peerIdx - VIEWER_WINDOW_RADIUS), peerIdx + VIEWER_WINDOW_RADIUS + 1)
            .map(r => ({ ...r }))
        : [])
    : undefined;

  const enrichTargets = [rows, selfReportedRows, stepAssistedRows, offlineRows];
  if (viewerRow) enrichTargets.push([viewerRow]);
  if (viewerWindow && viewerWindow.length) enrichTargets.push(viewerWindow);
  enrichIdentity(query, enrichTargets);

  const viewerRank = viewerRow
    ? {
        rank: viewerRow.rank,
        totalPlayers: peers.length,
        score: viewerRow.score,
        runId: viewerRow.runId ?? null,
        trust: viewerRow.trust,
        row: viewerRow,
      }
    : null;

  return {
    format: "id.leaderboard/v1",
    scope,
    cohort,
    ...(ruleset === null ? {} : { ruleset }),
    filter,
    includeOffline,
    trustFilter,
    mode,
    viewer,
    disabled: false,
    sources: { runsPublic: runsPublicUsed, entries: entriesUsed, legacy: legacyUsed },
    totalPlayers,
    offset,
    hasMore,
    nextCursor,
    viewerRank,
    ...(aroundViewer ? { viewerWindow } : {}),
    rows,
    selfReportedRows,
    stepAssistedRows,
    offlineRows,
  };
}

async function applyGeneralizedPost(storage, query, env, viewer, opts, message) {
  const only = (...fields) => check(Object.keys(message).every(k => k === "action" || fields.includes(k)),
    "Unexpected league fields.");

  if (message.action === "score") {
    for (const key of Object.keys(message)) {
      check(!FORBIDDEN_SCORE_KEYS.has(key), "Cannot set server-owned ranking fields.");
    }
    only("score", "cohort", "metric", "offline", "nextTickAssisted", "adjusted", "runId");
    const cleanScore = validFiniteScore(message.score);
    check(cleanScore !== null, "Invalid score.");
    if (hasSuperBoard(opts.scope)) check(validPoints(opts.scope, cleanScore), "Invalid score.");
    const bodyCohort = message.cohort;
    if (bodyCohort !== undefined) {
      check(
        typeof bodyCohort === "string" &&
          bodyCohort !== "all" &&
          bodyCohort !== "." &&
          bodyCohort !== ".." &&
          COHORT_RE.test(bodyCohort),
        "Invalid cohort.",
      );
    }
    if (opts.cohortProvided && bodyCohort !== undefined) {
      check(opts.cohort === bodyCohort, "Cohort mismatch.");
    }
    const cohort = bodyCohort ?? (opts.cohortProvided ? opts.cohort : "default");
    check(cohort !== "all" && cohort !== "." && cohort !== "..", "Cannot post to wildcard cohort.");
    let metric = "points";
    if (message.metric !== undefined) {
      metric = validText(message.metric, 64);
      check(metric && !HTML_ANGLE_RE.test(metric), "Invalid metric.");
    }
    if (hasSuperBoard(opts.scope)) check(metric === "points", "Invalid metric.");
    const offline = message.offline ?? false;
    const nextTickAssisted = message.nextTickAssisted ?? false;
    const adjusted = message.adjusted ?? false;
    check(typeof offline === "boolean" && typeof nextTickAssisted === "boolean" && typeof adjusted === "boolean",
      "Invalid score flags.");
    let runId = null;
    if (message.runId !== undefined) {
      check(typeof message.runId === "string" && RUN_ID_RE.test(message.runId), "Invalid runId.");
      runId = message.runId;
      // Fail closed: never persist an unverified foreign `runId` when D1 `runs_public` is missing or errors.
      let hasRunsTable = false;
      try {
        hasRunsTable = await d1TableExists(env?.GRAPH, "runs_public");
      } catch {
        throw new LeagueError("Run verification storage unavailable.", 503);
      }
      check(hasRunsTable, "Run verification storage unavailable.", 503);
      let rows;
      try {
        rows = await d1All(env.GRAPH, "SELECT owner, app_id, status, offline, next_tick_assisted FROM runs_public WHERE run_id=?", runId);
      } catch {
        throw new LeagueError("Run verification storage unavailable.", 503);
      }
      check(rows.length > 0, "Unknown runId.", 404);
      check(rows[0].owner === viewer, "Run belongs to another player.", 403);
      check(!isPoolExcluded(rows[0].app_id) && rows[0].app_id === opts.scope, "Run belongs to a different app.", 403);
      const moderation = loadModeration(query, opts.scope);
      check(!moderation.isBlocked(viewer, runId), "Run is moderated.", 403);
      check(rows[0].status === "ended", "Run has not ended.", 400);
      check(rows[0].offline === 0 || offline === true, "Offline run must be submitted with offline: true.", 400);
      check(rows[0].next_tick_assisted === 0 || nextTickAssisted === true, "Step-assisted run must be submitted with nextTickAssisted: true.", 400);
    }
    const trust = offline ? "offline" : "self_reported";
    storage.transactionSync(() => {
      check(query("SELECT 1 FROM league_players WHERE id=?", viewer).length,
        "Publish your profile before posting a score.", 409);
      const existingCohort = query(
        "SELECT 1 FROM league_entries WHERE id=? AND scope=? AND cohort=? LIMIT 1",
        viewer,
        opts.scope,
        cohort,
      );
      if (!existingCohort.length) {
        const cohortCount = query(
          "SELECT count(DISTINCT cohort) AS n FROM league_entries WHERE id=? AND scope=?",
          viewer,
          opts.scope,
        )[0].n;
        check(cohortCount < MAX_COHORTS_PER_SCOPE, "Too many cohorts for this game.", 409);
      }
      query(
        `INSERT INTO league_entries(id, scope, cohort, score, metric, trust, next_tick_assisted, adjusted, offline, run_id, updated_at)
         VALUES(?,?,?,?,?,?,?,?,?,?,?)
         ON CONFLICT(id, scope, cohort, trust, next_tick_assisted, adjusted, offline)
         DO UPDATE SET score=excluded.score, metric=excluded.metric, run_id=excluded.run_id, updated_at=excluded.updated_at
         WHERE excluded.score > league_entries.score`,
        viewer,
        opts.scope,
        cohort,
        cleanScore,
        metric,
        trust,
        nextTickAssisted ? 1 : 0,
        adjusted ? 1 : 0,
        offline ? 1 : 0,
        runId,
        Date.now(),
      );
    });
    return;
  }

  storage.transactionSync(() => {
    switch (message.action) {
      case "profile": {
        only("name", "avatar");
        const { name, avatar } = resolveLeagueProfile(query, viewer, message, true);
        query(`INSERT INTO league_players VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET
          name=excluded.name, avatar=excluded.avatar`, viewer, name, avatar);
        query("DELETE FROM league_optout WHERE id=?", viewer);
        break;
      }
      case "follow": {
        only("id", "follow");
        const { id, follow } = message;
        check(publisher(id) && id !== viewer && typeof follow === "boolean", "Select another player.");
        if (!follow) {
          query("DELETE FROM league_follows WHERE viewer=? AND player=?", viewer, id);
          break;
        }
        check(query("SELECT 1 FROM league_players WHERE id=?", id).length, "Unknown player.", 404);
        query("INSERT OR IGNORE INTO league_follows VALUES(?,?)", viewer, id);
        check(query("SELECT count(*) AS n FROM league_follows WHERE viewer=?", viewer)[0].n <= 100,
          "Unfollow someone first. You can follow up to 100 players.", 409);
        break;
      }
      case "withdraw":
        only();
        withdrawPlayer(query, viewer);
        break;
      default:
        throw new LeagueError("Unknown league action.", 400);
    }
  });
}

export async function leagueResponse(request, storage, actor, admit, env = null) {
  try {
    const { origin, searchParams: params } = new URL(request.url);
    const viewer = !actor?.guest && publisher(actor?.id) ? actor.id : null;
    const write = request.method === "POST";
    check(write || request.method === "GET", "Use GET or POST.", 405);

    // Hard Pool exclusion FIRST, before legacy/generalized routing, on both GET & POST.
    const allScopes = params.getAll("scope");
    const allGames = params.getAll("game");
    const excludedScope = allScopes.find(isPoolExcluded) ?? allGames.find(isPoolExcluded);
    if (excludedScope !== undefined) return poolResponse(request.method, excludedScope);

    const hasScope = params.has("scope");
    const hasGame = params.has("game");
    check(!(hasScope && hasGame), "Choose either game or scope, not both.");

    if (hasScope) {
      const host = scoreHost(env, params.get("scope"));
      const challenge = host && !write ? request.headers.get("x-id-standings") : null;
      let boardId;
      if (host) {
        check(host.storage === storage && host.issuer === origin, "Board host mismatch.", 403);
        boardId = params.get("board") ?? host.defaults.get(params.get("scope"));
        check(params.getAll("board").length <= 1 && /^[a-f0-9]{64}$/.test(boardId), "Invalid board.");
        params.delete("board");
        if (challenge !== null) {
          check(/^[a-f0-9]{32}$/.test(challenge), "Invalid standings challenge.");
          // The scorebook requests all tiers by default. Only independently
          // verified results exist here, including eligible offline replays.
          if (params.get("trust") === "all" && params.get("includeOffline") === "1") {
            check(params.getAll("trust").length === 1 && params.getAll("includeOffline").length === 1,
              "Repeated trust filter.");
            params.set("trust", "verified_tier");
            params.delete("includeOffline");
          }
        }
      }
      const opts = parseGeneralizedParams(params);
      if (host) check(["all", "default"].includes(opts.cohort) && opts.mode === "continuous" &&
        ["verified_tier", "verified", "audited"].includes(opts.trustFilter) && !opts.includeOffline,
        "Select one verified board.");
      check(!write || !opts.windowed, "Release filters apply only to standings.");
      check(opts.ruleset === null || (!write && !host), "Pacifism rulesets apply only to public standings reads.");
      if (opts.filter === "friends" || opts.filter === "mine") {
        check(viewer, "Sign in to see this leaderboard.", 401);
      }
      const canUseBoardCache = !host && !write && opts.filter === "global" && viewer === null && !opts.aroundViewer && !PAGE_SCOPE_RE.test(opts.scope);
      const db = env?.GRAPH ?? null;
      const cacheKey = canUseBoardCache ? boardCacheKey(opts, env, env?.RUN_VALIDATORS?.[opts.scope]) : null;
      if (canUseBoardCache) {
        const cached = readBoardCache(storage, db, cacheKey, Date.now());
        if (cached !== null) return new Response(cached, { status: 200, headers: jsonHeaders });
      }
      const query = database(storage);
      let committed = false;
      if (write) {
        check(request.headers.get("origin") === origin, "Same-origin posting required.", 403);
        check(viewer, "Sign in at Launchpad first.", 401);
        check(admit(viewer), "Too many updates. Try again in a minute.", 429);
        checkPageAccess(query, opts.scope, viewer, true);
        const message = await command(request, GENERALIZED_BODY_LIMIT);
        check(!host || ["profile", "follow", "withdraw"].includes(message.action),
          "Only verified runs can enter this board.");
        await applyGeneralizedPost(storage, query, env, viewer, opts, message);
        invalidateLeagueCache(storage);
        committed = true;
      } else {
        checkPageAccess(query, opts.scope, viewer, false);
      }
      if (host) {
        try {
          const standings = () => privateStandings(query, host, env, viewer, opts, boardId);
          const board = await standings();
          if (challenge === null) return Response.json(board, { headers });
          // Sign only the public projection. Bind the full selection,
          // positions, viewer window and page to this one browser request.
          const { pathname, search } = new URL(request.url);
          const digest = obj => sha256HexSync(canonicalRunJson(obj));
          const claims = { format: "id.score.page/v1", issuer: host.issuer, challenge,
            request: pathname + search, evidenceSha256: digest(board) };
          const signed = { ...claims, resultId: digest(claims) };
          const signature = await env.signRunReceipt(canonicalRunJson(signed));
          check(digest(await standings()) === claims.evidenceSha256,
            "Standings changed. Please retry.", 503);
          return Response.json({ ...board, pageProof: { ...signed, signature } }, { headers });
        } catch (error) {
          if (!committed) throw error;
          return Response.json({ format: "id.leaderboard/v1", ok: true, standingsUnavailable: true,
            board: boardId, scope: opts.scope, rows: [], viewerRank: null }, { headers });
        }
      }
      if (committed) {
        try {
          return Response.json(await generalizedStandings(query, env, viewer, opts), { headers });
        } catch (err) {
          console.error("League post-commit standings read failed", err?.name);
          const hasEntries = query("SELECT 1 FROM league_entries WHERE scope=? LIMIT 1", opts.scope).length > 0;
          return Response.json(
            {
              format: "id.leaderboard/v1",
              ok: true,
              standingsUnavailable: true,
              scope: opts.scope,
              cohort: opts.cohort,
              filter: opts.filter,
              includeOffline: opts.includeOffline,
              trustFilter: opts.trustFilter,
              mode: opts.mode,
              viewer,
              disabled: false,
              sources: { runsPublic: false, entries: hasEntries, legacy: false },
              totalPlayers: 0,
              offset: opts.offset,
              hasMore: false,
              nextCursor: null,
              viewerRank: null,
              ...(opts.aroundViewer ? { viewerWindow: [] } : {}),
              rows: [],
              selfReportedRows: [],
              stepAssistedRows: [],
              offlineRows: [],
            },
            { status: 200, headers },
          );
        }
      }
      const standingsBody = await generalizedStandings(query, env, viewer, opts);
      if (canUseBoardCache && (!db || standingsBody.sources.runsPublic)) {
        const serialized = JSON.stringify(standingsBody);
        writeBoardCache(storage, db, cacheKey, serialized, Date.now());
        return new Response(serialized, { status: 200, headers: jsonHeaders });
      }
      return Response.json(standingsBody, { headers });
    }

    // Strict legacy mode (`?game=...` without `?scope=`).
    const game = params.get("game"), level = params.get("difficulty"), filter = params.get("following");
    const wake = game === "wake-rush" ? wakeBoard(params, check) : null;
    check(!write || !wake?.receipt, "Replay downloads are read-only.", 405);
    if (!wake) check([...params.keys()].every(k => ["game", "difficulty", "following"].includes(k) && params.getAll(k).length === 1),
      "Unexpected league parameters.");
    check(wake || game === "pacifism" || hasSoloBoard(game) || hasSuperBoard(game) || midway.has(game), "Select a league game.");
    const validBoard = wake ? true : game === "pacifism" ? /^2[1-8]$/.test(level ?? "") :
      level === "2" || (midway.get(game)?.keys.some(([key]) => key === "v") && ["1", "3"].includes(level));
    check(validBoard, "Select a league board.");
    check(filter == null || filter === "1" || filter === "0", "Invalid following filter.");
    const difficulty = Number(level);
    if (filter === "1") check(viewer, "Sign in to see followed players.", 401);
    if (write) {
      check(request.headers.get("origin") === origin, "Same-origin posting required.", 403);
      check(viewer, "Sign in at Launchpad first.", 401);
      check(admit(viewer), "Too many updates. Try again in a minute.", 429);
      const message = await command(request, wake?.verified ? replayBodyLimit : LEGACY_BODY_LIMIT);
      const query = database(storage);
      if (wake) check(["profile", "withdraw", wake.verified ? "replay" : "result"].includes(message.action),
        "Select a Wake Rush action.");
      if (wake?.verified && message.action === "replay") {
        await submitVerifiedWake(storage, query, viewer, wake, message, env, origin,
          () => loadModeration(query, "wake-rush").isBlocked, check);
      } else {
        storage.transactionSync(() => wake && message.action === "result"
          ? submitWake(query, viewer, wake, message, check) : update(query, viewer, game, difficulty, message));
      }
      invalidateLeagueCache(storage);
    }
    if (wake) {
      const query = database(storage);
      const mod = loadModeration(query, "wake-rush");
      const result = wake.verified ? verifiedWake(query, viewer, wake, env, origin, mod.isBlocked, check)
        : wakeStandings(query, viewer, wake, mod.hasAny ? mod.isBlocked : null);
      return Response.json(result, { headers });
    }
    return Response.json(standings(database(storage), viewer, game, difficulty, filter === "1"), { headers });
  } catch (error) {
    if (error instanceof LeagueError) return Response.json({ error: error.message }, { status: error.status, headers });
    console.error("League request failed", error.name);
    return Response.json({ error: "Rankings temporarily unavailable." }, { status: 503, headers });
  }
}
