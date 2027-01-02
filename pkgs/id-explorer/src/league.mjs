import { boardTrust, isBoardReceipt, scoreHost } from "./score-host.mjs";
import { competitionKey } from "../player/club/competition.mjs";
// Public leaderboards (`id.leaderboard/v1`) and legacy Midway / Pacifism / Wake Rush boards.
// Strict trust provenance: client score claims are ALWAYS `self_reported` (or `offline`).
// Only receipts signed by this host for a registered build can rank.
// A legacy replay flag alone does not attest to terminal eligibility.
import { canonicalRunJson, hashSettingsSync, sha256HexSync } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
// Local saves, match inputs, private names, other seats and block lists stay private.
import { initializeVerifiedWake, replayBodyLimit, submitVerifiedWake, verifiedWake } from "./wake-verified.mjs";
import { initializeWake, wakeBoard, submitWake, wakeStandings } from "./wake-league.mjs";
import { hasSoloBoard, hasSuperBoard, isPacifismRuleset, pacifismLevel, validPoints } from "../player/club/app-services.mjs";
import { midway } from "../../id/examples/roc-web-wasm/web/midway.mjs";
import { defaultAlias, personID, trueColor } from "../player/club/identity.mjs";
import { encodePortrait, portraitFor, validPortrait } from "../community/portraits.mjs";
import { POOL_EXCLUDED_IDS, isPoolExcluded as isBasePoolExcluded, normalizePoolToken } from "./pool-id.mjs";
import {
  DEFAULT_BOARD_ID,
  DEFAULT_ELO_RATING,
  DEFAULT_VERIFIED_TIERS,
  KNOWN_VM_SYSTEM_IDS,
  MAX_ELO_RATING,
  MIN_ELO_RATING,
  VERIFICATION_TIERS,
  aspectScaleBoardId,
  buildGlobalProjection,
  computeEloUpdate,
  computeKda,
  computeWinRate,
  difficultyBoardId,
  extractPrimaryScore,
  getBoardSpec,
  isPoolExcludedScope,
  isValidAppScope,
  isValidBoardId,
  listBoardSpecs,
  normalizeGlobalScore,
  normalizeVerificationTier,
  parseBoardDimensions,
  validateMetrics,
  verificationTierToLegacyTrust,
} from "./board-specs.mjs";
import { findWatchDescriptor } from "../platforms/vm-watch.mjs";
import rocValidatorsManifest from "./roc-validators-manifest.json" with { type: "json" };

const KNOWN_VM_SYSTEM_SET = new Set(KNOWN_VM_SYSTEM_IDS);

function parseVmCartridgeScope(scope) {
  if (typeof scope !== "string") return null;
  const slash = scope.indexOf("/");
  if (slash <= 0 || slash === scope.length - 1) return null;
  const systemId = scope.slice(0, slash);
  const slug = scope.slice(slash + 1);
  if (!KNOWN_VM_SYSTEM_SET.has(systemId)) return null;
  if (!slug || slug.includes("/")) return null;
  const shaMatch = /^sha256-([0-9a-f]{64})$/i.exec(slug);
  return {
    systemId,
    cartridgeId: scope,
    cartridgeSha256: shaMatch ? shaMatch[1].toLowerCase() : undefined,
  };
}

export function scopeHasVerifiedScorer(scope, env = null) {
  if (typeof scope !== "string" || !scope) return false;
  if (scope === "pacifism" || hasSoloBoard(scope)) return true;
  if (env?.RUN_VALIDATORS && Object.hasOwn(env.RUN_VALIDATORS, scope)) return true;
  const manifestApps = rocValidatorsManifest?.apps;
  if (manifestApps && Object.hasOwn(manifestApps, scope) && manifestApps[scope]?.scoring === true) {
    return true;
  }
  const vmScope = parseVmCartridgeScope(scope);
  if (vmScope) {
    const desc = findWatchDescriptor(vmScope);
    if (desc && desc.matchTier !== "session-only" && desc.sessionOnly !== true) {
      return true;
    }
  }
  return false;
}

function computeDefaultIncludeSelfReported(scope, env = null) {
  if (typeof scope !== "string" || !scope || isPoolExcluded(scope)) return false;
  if (!parseVmCartridgeScope(scope)) return false;
  return !scopeHasVerifiedScorer(scope, env);
}

export function isPoolExcluded(value, opts = { failClosedPercent: true }) {
  return isBasePoolExcluded(value, opts) || isPoolExcludedScope(value, opts);
}
export {
  POOL_EXCLUDED_IDS,
  VERIFICATION_TIERS,
  DEFAULT_VERIFIED_TIERS,
  aspectScaleBoardId,
  buildGlobalProjection,
  difficultyBoardId,
  normalizeGlobalScore,
  parseBoardDimensions,
};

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
    keyPart(opts.boardId),
    keyPart(opts.cohort),
    keyPart(opts.ruleset),
    keyPart(opts.trustFilter),
    keyPart(opts.trustParam ?? null),
    keyPart(opts.trustProvided === true),
    keyPart(opts.verificationTier),
    keyPart(opts.includeSelfReported),
    keyPart(opts.includeSelfReportedProvided === true),
    keyPart(computeDefaultIncludeSelfReported(opts.scope, env)),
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
    keyPart(opts.history),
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
const VERIFIED_TIER_SET = new Set(DEFAULT_VERIFIED_TIERS);
const VERIFICATION_TIER_SET = new Set(VERIFICATION_TIERS);
const VERIFICATION_TIER_FILTERS = new Set(["verified_tier", "all", ...VERIFICATION_TIERS]);
const TRUST_FILTERS = new Set([
  "verified_tier",
  "verified",
  "audited",
  "self_reported",
  "offline",
  "step_assisted",
  "all",
  ...DEFAULT_VERIFIED_TIERS,
]);
const FILTERS = new Set(["global", "friends", "mine"]);
const MODES = new Set(["continuous", "next_tick", "global"]);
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
  "verificationTier",
  "verification_tier",
  "elo",
  "winRate",
  "kda",
  "wins",
  "losses",
  "draws",
  "streak",
  "bestStreak",
  "matches",
]);
const PROTO_KEYS = new Set(["__proto__", "constructor", "prototype"]);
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
const MAX_BOARDS_PER_SCOPE = 64;
const MAX_LISTED_BOARDS_PER_SCOPE = 128;
const MAX_SCORE = 1e9;
const LEGACY_BODY_LIMIT = 1024;
const GENERALIZED_BODY_LIMIT = 4096;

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

function normScore(value, direction = "desc") {
  const score = validFiniteScore(value);
  return score === null ? (direction === "asc" ? Infinity : -1) : score;
}

function readRowTiebreaker(row, key) {
  if (!row || typeof row !== "object" || typeof key !== "string" || PROTO_KEYS.has(key)) return null;
  const pick = (obj) => {
    if (!obj || typeof obj !== "object" || !Object.hasOwn(obj, key)) return null;
    const v = obj[key];
    if (typeof v === "number" && Number.isFinite(v)) return v === 0 ? 0 : v;
    if (typeof v === "boolean") return v ? 1 : 0;
    return null;
  };
  const fromMetrics = pick(row.metrics);
  if (fromMetrics !== null) return fromMetrics;
  const fromMatch = pick(row.matchStats);
  if (fromMatch !== null) return fromMatch;
  return pick(row);
}

function normUpdatedAt(value) {
  return typeof value === "number" && Number.isFinite(value) && value >= 0
    ? (value === 0 ? 0 : value)
    : Number.MAX_SAFE_INTEGER;
}

function cmpStr(a, b) {
  return a < b ? -1 : a > b ? 1 : 0;
}

export function compareLeaderboardRows(a, b, { direction = "desc", tiebreakers = [] } = {}) {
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
  const dir = direction === "asc" ? "asc" : "desc";
  const sa = normScore(a?.score, dir);
  const sb = normScore(b?.score, dir);
  if (sa !== sb) return dir === "asc" ? sa - sb : sb - sa;
  if (Array.isArray(tiebreakers) && tiebreakers.length > 0) {
    for (let i = 0; i < tiebreakers.length; i++) {
      const tbSpec = tiebreakers[i];
      if (!tbSpec || typeof tbSpec.key !== "string") continue;
      const va = readRowTiebreaker(a, tbSpec.key);
      const vb = readRowTiebreaker(b, tbSpec.key);
      if (va === null && vb === null) continue;
      if (va === null) return 1;
      if (vb === null) return -1;
      if (va !== vb) return tbSpec.direction === "asc" ? va - vb : vb - va;
    }
  }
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

function sameRankMetrics(prev, row, tiebreakers) {
  if (!prev || prev.score !== row.score) return false;
  if (Array.isArray(tiebreakers) && tiebreakers.length > 0) {
    for (let i = 0; i < tiebreakers.length; i++) {
      const tbSpec = tiebreakers[i];
      if (!tbSpec || typeof tbSpec.key !== "string") continue;
      if (readRowTiebreaker(prev, tbSpec.key) !== readRowTiebreaker(row, tbSpec.key)) return false;
    }
  }
  return true;
}

function assignCompetitionRanks(rows, { groupByTrust = false, direction = "desc", tiebreakers = [] } = {}) {
  const boards = new Map();
  for (let i = 0; i < rows.length; i++) {
    const board = bricksBoard(rows[i]);
    if (board !== null) {
      if (!boards.has(board)) boards.set(board, []);
      boards.get(board).push(rows[i]);
    }
    const prev = i > 0 ? rows[i - 1] : null;
    const tied = prev && sameRankMetrics(prev, rows[i], tiebreakers) && (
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
    group.sort((a, b) => (direction === "asc" ? a.score - b.score : b.score - a.score));
    for (let i = 0; i < group.length; ++i) {
      const previous = group[i - 1];
      group[i].rank = previous && previous.score === group[i].score ? previous.rank : i + 1;
    }
  }
  return rows;
}

const VM_RECEIPT_ABIS = new Set(["id.vm-replay/v1", "id.vm-watch/v1", "id.vm-telemetry/v1"]);
function isVmReceiptObject(receipt) {
  return Boolean(
    receipt &&
      typeof receipt === "object" &&
      VM_RECEIPT_ABIS.has(receipt.abi) &&
      typeof receipt.systemId === "string" &&
      receipt.systemId.length > 0 &&
      typeof receipt.cartridgeSha256 === "string" &&
      receipt.cartridgeSha256.length > 0,
  );
}

// Keep each winning row and its proof together.
// A cached receipt object is reused across board reads, so remember its key.
const replayKeys = new WeakMap();
function replayKey(playerId, receipt, cohort, scope = "") {
  const memo = receipt && typeof receipt === "object" ? replayKeys.get(receipt) : undefined;
  if (memo && memo.playerId === playerId && memo.cohort === cohort && memo.scope === scope) return memo.key;
  const key = isVmReceiptObject(receipt)
    ? JSON.stringify([
        scope,
        playerId,
        receipt.issuer ?? "",
        receipt.appId ?? "",
        receipt.boardId ?? DEFAULT_BOARD_ID,
        receipt.systemId,
        receipt.cartridgeSha256,
        cohort,
      ])
    : JSON.stringify([scope, playerId, competitionKey(receipt, cohort)]);
  if (receipt && typeof receipt === "object") replayKeys.set(receipt, { playerId, cohort, scope, key });
  return key;
}

function betterReplay(candidate, previous, compareOpts = undefined) {
  if (!previous) return true;
  if (compareOpts?.direction === "asc") {
    return candidate.score < previous.score ||
      (candidate.score === previous.score && compareLeaderboardRows(candidate, previous, compareOpts) < 0);
  }
  return candidate.score > previous.score ||
    (candidate.score === previous.score && compareLeaderboardRows(candidate, previous, compareOpts) < 0);
}

// Pure deterministic shard merge (S13.11):
// `topN(mergeShardStandings(perGameShards)) === topN(global)` with ties,
// strict weak ordering, trust/mode intersection, and hard Pool exclusion.
export function mergeShardStandings(
  shards,
  { limit = GLOBAL_LIMIT, includeOffline = false, trust = null, mode = null, direction = "desc", tiebreakers = [] } = {},
) {
  if (!Array.isArray(shards)) return [];
  if (mode !== undefined && mode !== null && mode !== "continuous" && mode !== "next_tick" && mode !== "all") return [];
  const cap = Number.isInteger(limit) && limit > 0 ? Math.min(limit, 1000) : GLOBAL_LIMIT;
  const compareOpts = { direction: direction === "asc" ? "asc" : "desc", tiebreakers: Array.isArray(tiebreakers) ? tiebreakers : [] };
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
        } else if (VERIFIED_TIER_SET.has(trust)) {
          const effTier = normalizeVerificationTier(raw.verificationTier, effTrust);
          if ((effTrust !== "audited" && effTrust !== "verified") || nextTickAssisted || offline || adjusted || effTier !== trust) continue;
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
      if (replay ? betterReplay(cand, existing, compareOpts) : !existing || compareLeaderboardRows(cand, existing, compareOpts) < 0) {
        bestByKey.set(key, cand);
      }
    }
  }
  const merged = [...bestByKey.values()].sort((a, b) => compareLeaderboardRows(a, b, compareOpts)).slice(0, cap);
  return assignCompetitionRanks(merged, {
    groupByTrust: !trust || trust === "all" || trust === "offline",
    ...compareOpts,
  });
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
      defaultIncludeSelfReported: false,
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
    query(`CREATE TABLE IF NOT EXISTS league_board_entries(
      id TEXT NOT NULL,
      scope TEXT NOT NULL,
      board_id TEXT NOT NULL DEFAULT 'main',
      cohort TEXT NOT NULL DEFAULT 'default',
      score REAL NOT NULL,
      metric TEXT,
      sort_direction TEXT NOT NULL DEFAULT 'desc',
      metrics_json TEXT,
      trust TEXT NOT NULL DEFAULT 'self_reported',
      verification_tier TEXT NOT NULL DEFAULT 'self_reported',
      next_tick_assisted INTEGER NOT NULL DEFAULT 0,
      adjusted INTEGER NOT NULL DEFAULT 0,
      offline INTEGER NOT NULL DEFAULT 0,
      run_id TEXT,
      updated_at INTEGER NOT NULL,
      PRIMARY KEY(id, scope, board_id, cohort, trust, next_tick_assisted, adjusted, offline)
    )`);
    query("CREATE INDEX IF NOT EXISTS league_board_entries_desc ON league_board_entries(scope, board_id, cohort, trust, score DESC, updated_at ASC, id ASC)");
    query("CREATE INDEX IF NOT EXISTS league_board_entries_asc ON league_board_entries(scope, board_id, cohort, trust, score ASC, updated_at ASC, id ASC)");
    query("CREATE INDEX IF NOT EXISTS league_board_entries_owner ON league_board_entries(id)");
    query(`CREATE TABLE IF NOT EXISTS league_match_stats(
      player_id TEXT NOT NULL,
      scope TEXT NOT NULL,
      board_id TEXT NOT NULL DEFAULT 'match:elo',
      cohort TEXT NOT NULL DEFAULT 'default',
      verification_tier TEXT NOT NULL DEFAULT 'self_reported',
      offline INTEGER NOT NULL DEFAULT 0,
      wins INTEGER NOT NULL DEFAULT 0,
      losses INTEGER NOT NULL DEFAULT 0,
      draws INTEGER NOT NULL DEFAULT 0,
      kills INTEGER NOT NULL DEFAULT 0,
      deaths INTEGER NOT NULL DEFAULT 0,
      assists INTEGER NOT NULL DEFAULT 0,
      elo REAL NOT NULL DEFAULT 1200,
      matches INTEGER NOT NULL DEFAULT 0,
      streak INTEGER NOT NULL DEFAULT 0,
      best_streak INTEGER NOT NULL DEFAULT 0,
      updated_at INTEGER NOT NULL,
      PRIMARY KEY(player_id, scope, board_id, cohort, verification_tier, offline)
    )`);
    const matchCols = query("PRAGMA table_info(league_match_stats)");
    if (!matchCols.some(c => c.name === "offline")) {
      const migrate = () => {
        query(`CREATE TABLE league_match_stats_v2(
          player_id TEXT NOT NULL,
          scope TEXT NOT NULL,
          board_id TEXT NOT NULL DEFAULT 'match:elo',
          cohort TEXT NOT NULL DEFAULT 'default',
          verification_tier TEXT NOT NULL DEFAULT 'self_reported',
          offline INTEGER NOT NULL DEFAULT 0,
          wins INTEGER NOT NULL DEFAULT 0,
          losses INTEGER NOT NULL DEFAULT 0,
          draws INTEGER NOT NULL DEFAULT 0,
          kills INTEGER NOT NULL DEFAULT 0,
          deaths INTEGER NOT NULL DEFAULT 0,
          assists INTEGER NOT NULL DEFAULT 0,
          elo REAL NOT NULL DEFAULT 1200,
          matches INTEGER NOT NULL DEFAULT 0,
          streak INTEGER NOT NULL DEFAULT 0,
          best_streak INTEGER NOT NULL DEFAULT 0,
          updated_at INTEGER NOT NULL,
          PRIMARY KEY(player_id, scope, board_id, cohort, verification_tier, offline)
        )`);
        query(`INSERT INTO league_match_stats_v2(
          player_id, scope, board_id, cohort, verification_tier, offline,
          wins, losses, draws, kills, deaths, assists, elo, matches, streak, best_streak, updated_at
        ) SELECT
          player_id, scope, board_id, cohort, verification_tier, 0,
          wins, losses, draws, kills, deaths, assists, elo, matches, streak, best_streak, updated_at
        FROM league_match_stats`);
        query("DROP TABLE league_match_stats");
        query("ALTER TABLE league_match_stats_v2 RENAME TO league_match_stats");
      };
      if (typeof storage.transactionSync === "function") storage.transactionSync(migrate);
      else migrate();
    }
    query("CREATE INDEX IF NOT EXISTS league_match_stats_board ON league_match_stats(scope, board_id, cohort, verification_tier, offline, elo DESC, wins DESC, updated_at ASC, player_id ASC)");
    query("CREATE INDEX IF NOT EXISTS league_match_stats_player ON league_match_stats(player_id)");
    query(`CREATE TABLE IF NOT EXISTS league_match_runs(
      run_id TEXT PRIMARY KEY,
      player_id TEXT NOT NULL,
      scope TEXT NOT NULL,
      board_id TEXT NOT NULL,
      created_at INTEGER NOT NULL
    )`);
    query("CREATE INDEX IF NOT EXISTS league_match_runs_player ON league_match_runs(player_id)");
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
const runsPublicSchemaInfo = new WeakMap();
export function invalidateRunsPublicSchemaCache(db) {
  if (!db || typeof db !== "object") return;
  runsPublicSchemaInfo.delete(db);
  existingTables.get(db)?.delete("runs_public");
}
function detectRunsPublicSchema(ddl) {
  const text = typeof ddl === "string" ? ddl : "";
  return {
    hasBoardId: /\bboard_id\b/i.test(text),
    hasSortDirection: /\bsort_direction\b/i.test(text),
    hasMetricsJson: /\bmetrics_json\b/i.test(text),
    hasVerificationTier: /\bverification_tier\b/i.test(text),
    hasSystemId: /\bsystem_id\b/i.test(text),
    hasCartridgeSha256: /\bcartridge_sha256\b/i.test(text),
  };
}
async function d1TableExists(db, name) {
  if (!db || typeof db.prepare !== "function") return false;
  const known = existingTables.get(db);
  if (known?.has(name)) return true;
  try {
    const rows = await d1All(db, "SELECT 1 AS ok, sql FROM sqlite_master WHERE type='table' AND name=?", name);
    if (rows.length > 0) {
      let set = known;
      if (!set) existingTables.set(db, set = new Set());
      set.add(name);
      if (name === "runs_public") {
        runsPublicSchemaInfo.set(db, detectRunsPublicSchema(rows[0]?.sql));
      }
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

async function command(request, maxBytes = LEGACY_BODY_LIMIT, { allowOp = false } = {}) {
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
  if (allowOp) {
    if (message.action !== undefined && message.op !== undefined) {
      check(message.action === message.op, "Conflicting action and op fields.");
    }
    const verb = message.action ?? message.op;
    check(typeof verb === "string" && verb.length > 0, "Select a league action.");
  } else {
    check(typeof message.action === "string", "Select a league action.");
  }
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
  query("DELETE FROM league_board_entries WHERE id=?", viewer);
  query("DELETE FROM league_match_stats WHERE player_id=?", viewer);
  query("DELETE FROM league_match_runs WHERE player_id=?", viewer);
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
    "boardId",
    "cohort",
    "filter",
    "includeOffline",
    "includeSelfReported",
    "trust",
    "verificationTier",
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
    "history",
  ]);
  for (const key of params.keys()) {
    check(allowed.has(key) && params.getAll(key).length === 1, "Unexpected league parameters.");
  }
  const scope = params.get("scope");
  check(typeof scope === "string" && (isValidAppScope(scope) || PAGE_SCOPE_RE.test(scope)), "Select a valid scope.");
  const boardIdRaw = params.get("boardId");
  const boardId = boardIdRaw == null ? DEFAULT_BOARD_ID : boardIdRaw;
  check(isValidBoardId(boardId), "Invalid boardId.");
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
  const includeSelfReportedProvided = params.has("includeSelfReported");
  const includeSelfReported = parseBoolParam(params.get("includeSelfReported"), false, "Invalid includeSelfReported parameter.");
  const aroundViewer = parseBoolParam(params.get("aroundViewer"), false, "Invalid aroundViewer parameter.");
  const history = parseBoolParam(params.get("history"), false, "Invalid history parameter.");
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
  const trustProvided = params.has("trust");
  const trustParam = params.get("trust");
  if (trustParam != null) check(TRUST_FILTERS.has(trustParam), "Invalid trust filter.");
  const verificationTierParam = params.get("verificationTier");
  if (verificationTierParam != null) {
    check(VERIFICATION_TIER_FILTERS.has(verificationTierParam), "Invalid verificationTier filter.");
  }
  if (trustParam != null && verificationTierParam != null) {
    const trustIsVerified =
      trustParam === "verified_tier" ||
      trustParam === "verified" ||
      trustParam === "audited" ||
      VERIFIED_TIER_SET.has(trustParam);
    const tierIsVerified = verificationTierParam === "verified_tier" || VERIFIED_TIER_SET.has(verificationTierParam);
    if ((trustParam === "self_reported" || trustParam === "offline") && tierIsVerified) {
      throw new LeagueError("Conflicting trust and verificationTier filters.", 400);
    }
    if (trustIsVerified && verificationTierParam === "self_reported") {
      throw new LeagueError("Conflicting trust and verificationTier filters.", 400);
    }
    if (VERIFIED_TIER_SET.has(trustParam) && VERIFIED_TIER_SET.has(verificationTierParam) && trustParam !== verificationTierParam) {
      throw new LeagueError("Conflicting trust and verificationTier filters.", 400);
    }
    if (trustParam === "audited" && VERIFIED_TIER_SET.has(verificationTierParam) && verificationTierParam !== "verified_roc") {
      throw new LeagueError("Conflicting trust and verificationTier filters.", 400);
    }
  }
  const mode = modeParam ?? (
    trustParam === "step_assisted"
      ? "next_tick"
      : (trustParam === "all" || trustParam === "offline")
        ? "all"
        : "continuous"
  );
  const trustFilter =
    trustParam ??
    verificationTierParam ??
    (mode === "next_tick" ? "step_assisted" : "verified_tier");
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
  if (windowed) check(["verified_tier", "verified", "audited", ...DEFAULT_VERIFIED_TIERS].includes(trustFilter) && mode !== "next_tick",
    "Release filters require verified standings.");
  return {
    build,
    revision,
    since,
    until,
    windowed,
    scope,
    boardId,
    boardIdProvided: boardIdRaw != null,
    cohort,
    cohortProvided: cohortRaw != null,
    ruleset,
    filter,
    includeOffline,
    includeSelfReported,
    includeSelfReportedProvided,
    verificationTier: verificationTierParam,
    mode,
    modeParam,
    trustFilter,
    trustParam,
    trustProvided,
    limit,
    offset,
    aroundViewer,
    history,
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
const PROOF_FIELDS = [
  "owner",
  "app_id",
  "trust",
  "settings_hash",
  "build_sha256",
  "final_state_hash",
  "proof_json",
  "board_id",
  "sort_direction",
  "verification_tier",
  "system_id",
  "cartridge_sha256",
];
function sameProof(entry, issuer, row, release, catalogSha256) {
  if (entry.issuer !== issuer || !Object.is(entry.score, row.score) ||
      entry.releaseBuild !== release?.buildSha256 || entry.releaseValidator !== release?.validatorSha256 ||
      entry.hasRelease !== Boolean(release) || entry.catalogSha256 !== catalogSha256) return false;
  for (const field of PROOF_FIELDS) if (entry[field] !== row[field]) return false;
  return true;
}
async function officialProof(row, env) {
  if (!row.proof_json || !env?.verifyRunReceipt || !env.RUN_ISSUER ||
      !["verified", "audited"].includes(row.trust)) return null;
  const release = env.RUN_VALIDATORS?.[row.app_id];
  const catalogSha256 =
    env.ROC_CATALOG_SHA256 && Object.hasOwn(env.ROC_CATALOG_SHA256, row.app_id)
      ? env.ROC_CATALOG_SHA256[row.app_id]
      : undefined;
  let cache = verifiedProofs.get(env);
  const hit = cache?.get(row.run_id);
  if (hit && sameProof(hit, env.RUN_ISSUER, row, release, catalogSha256)) {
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
    const receiptBoardId = claims.boardId ?? DEFAULT_BOARD_ID;
    const rowBoardId = row.board_id || DEFAULT_BOARD_ID;
    if (receiptBoardId !== rowBoardId) return null;
    if (row.sort_direction && claims.sortDirection && row.sort_direction !== claims.sortDirection) return null;
    if (claims.appId === "bricks" && claims.scoringPolicy !== undefined &&
        !validPoints("bricks", claims.score, claims.scoringPolicy)) return null;
    const installed = release && claims.buildSha256 === release.buildSha256 &&
      claims.validatorSha256 === release.validatorSha256;
    const isVmReceipt =
      typeof claims.systemId === "string" && claims.systemId.length > 0 &&
      typeof claims.cartridgeSha256 === "string" && /^[a-f0-9]{64}$/.test(claims.cartridgeSha256) &&
      ["id.vm-replay/v1", "id.vm-watch/v1", "id.vm-telemetry/v1"].includes(claims.abi) &&
      (claims.buildSha256 === claims.cartridgeSha256 ||
        (typeof claims.coreWasmSha256 === "string" &&
          /^[a-f0-9]{64}$/.test(claims.coreWasmSha256) &&
          claims.buildSha256 === claims.coreWasmSha256)) &&
      (!row.cartridge_sha256 || claims.cartridgeSha256 === row.cartridge_sha256) &&
      (!row.system_id || claims.systemId === row.system_id);
    const manifestApps = rocValidatorsManifest?.apps;
    const isManifestRocReceipt =
      !release &&
      claims.abi === "id.roc-web-wasm/v1" &&
      claims.verificationTier === "verified_roc" &&
      typeof claims.appId === "string" &&
      claims.validatorId === `roc-manifest:${claims.appId}` &&
      typeof claims.buildSha256 === "string" &&
      /^[a-f0-9]{64}$/.test(claims.buildSha256) &&
      claims.validatorSha256 === claims.buildSha256 &&
      Boolean(manifestApps && Object.hasOwn(manifestApps, claims.appId) && manifestApps[claims.appId]?.scoring === true) &&
      (catalogSha256 === undefined || claims.buildSha256 === catalogSha256);
    const expectedTier = VERIFIED_TIER_SET.has(claims.verificationTier)
      ? claims.verificationTier
      : (isVmReceipt ? "verified_replay" : "verified_roc");
    if (row.verification_tier && row.verification_tier !== expectedTier) return null;
    if (!installed && !isVmReceipt && !isManifestRocReceipt && !await historicalBuild(env, claims)) return null;
    const value = { receipt, ...(receiptObjectId ? { receiptObjectId } : {}) };
    if (!cache) verifiedProofs.set(env, cache = new Map());
    cache.delete(row.run_id);
    if (cache.size >= PROOF_CACHE_MAX) cache.delete(cache.keys().next().value);
    const entry = { issuer: env.RUN_ISSUER, score: row.score, hasRelease: Boolean(release),
      releaseBuild: release?.buildSha256, releaseValidator: release?.validatorSha256, catalogSha256, value };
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
  if (proof) {
    const signedTier = proof.receipt?.verificationTier;
    const isVmReceipt =
      ["id.vm-replay/v1", "id.vm-watch/v1", "id.vm-telemetry/v1"].includes(proof.receipt?.abi) ||
      (typeof proof.receipt?.systemId === "string" && proof.receipt.systemId.length > 0);
    const verificationTier = VERIFIED_TIER_SET.has(signedTier)
      ? signedTier
      : (isVmReceipt ? "verified_replay" : "verified_roc");
    return {
      trust: row.trust,
      verificationTier,
      offline: false,
      recordedOffline: offline,
      nextTickAssisted: false,
      adjusted: false,
      badge: proof.receipt.mode,
      ...proof,
    };
  }
  if (offline) {
    return {
      trust: "offline",
      verificationTier: "self_reported",
      offline: true,
      nextTickAssisted,
      adjusted,
      badge: nextTickAssisted ? "offline * · step-assisted" : "offline *",
      offlineMarker: "*",
    };
  }
  return {
    trust: "self_reported",
    verificationTier: "self_reported",
    offline: false,
    nextTickAssisted,
    adjusted,
    badge: nextTickAssisted ? "step-assisted" : "self-reported",
  };
}

const VALID_MATCH_OUTCOMES = new Set(["win", "loss", "draw"]);

function isPlainSafeObj(val) {
  return Boolean(
    val &&
      typeof val === "object" &&
      !Array.isArray(val) &&
      (Object.getPrototypeOf(val) === Object.prototype || Object.getPrototypeOf(val) === null) &&
      !hasProtoKeys(val),
  );
}

function readOptionalCombatInt(obj, key) {
  if (!obj || !Object.hasOwn(obj, key) || obj[key] === undefined) return { present: false, valid: true, value: 0 };
  const v = obj[key];
  if (!Number.isSafeInteger(v) || v < 0 || v > 1_000_000) return { present: true, valid: false, value: 0 };
  return { present: true, valid: true, value: v };
}

function extractSignedMatchAttestation(receipt) {
  if (!isPlainSafeObj(receipt)) return null;
  const combat = receipt.combat === undefined ? null : (isPlainSafeObj(receipt.combat) ? receipt.combat : Symbol("invalid"));
  const metrics = receipt.metrics === undefined ? null : (isPlainSafeObj(receipt.metrics) ? receipt.metrics : Symbol("invalid"));
  if (typeof combat === "symbol" || typeof metrics === "symbol") return null;

  const explicitOutcomes = [];
  for (const src of [receipt, combat, metrics]) {
    if (src && Object.hasOwn(src, "outcome") && src.outcome !== undefined) {
      if (typeof src.outcome !== "string" || !VALID_MATCH_OUTCOMES.has(src.outcome)) return null;
      explicitOutcomes.push(src.outcome);
    }
  }
  if (explicitOutcomes.length > 1 && explicitOutcomes.some(o => o !== explicitOutcomes[0])) return null;
  let outcome = explicitOutcomes[0] ?? null;

  const wldSources = [combat, metrics].filter(
    src => src && (Object.hasOwn(src, "wins") || Object.hasOwn(src, "losses") || Object.hasOwn(src, "draws")),
  );
  for (const src of wldSources) {
    const w = readOptionalCombatInt(src, "wins");
    const l = readOptionalCombatInt(src, "losses");
    const d = readOptionalCombatInt(src, "draws");
    if (!w.valid || !l.valid || !d.valid) return null;
    const sum = w.value + l.value + d.value;
    if (sum !== 1) return null;
    const derived = w.value === 1 ? "win" : l.value === 1 ? "loss" : "draw";
    if (outcome !== null && outcome !== derived) return null;
    outcome = derived;
  }
  if (outcome === null) return null;

  const resolveCounter = (key) => {
    const c = readOptionalCombatInt(combat, key);
    const m = readOptionalCombatInt(metrics, key);
    if (!c.valid || !m.valid) return null;
    if (c.present && m.present && c.value !== m.value) return null;
    return { present: c.present || m.present, value: c.present ? c.value : m.present ? m.value : 0 };
  };
  const kills = resolveCounter("kills");
  const deaths = resolveCounter("deaths");
  const assists = resolveCounter("assists");
  if (!kills || !deaths || !assists) return null;
  const hasCombatCounters = kills.present || deaths.present || assists.present;

  const oppElos = [];
  for (const src of [receipt, combat, metrics]) {
    if (src && Object.hasOwn(src, "opponentElo") && src.opponentElo !== undefined) {
      const v = src.opponentElo;
      if (typeof v !== "number" || !Number.isFinite(v) || v < MIN_ELO_RATING || v > MAX_ELO_RATING) return null;
      oppElos.push(v);
    }
  }
  if (oppElos.length > 1 && oppElos.some(v => v !== oppElos[0])) return null;
  const opponentElo = oppElos[0] ?? null;

  const oppIds = [];
  for (const src of [receipt, combat]) {
    if (src && Object.hasOwn(src, "opponentId") && src.opponentId !== undefined) {
      if (!publisher(src.opponentId)) return null;
      oppIds.push(src.opponentId);
    }
  }
  if (oppIds.length > 1 && oppIds.some(v => v !== oppIds[0])) return null;
  const opponentId = oppIds[0] ?? null;

  return {
    outcome,
    kills: kills.value,
    deaths: deaths.value,
    assists: assists.value,
    hasCombatCounters,
    opponentElo,
    opponentId,
  };
}

function parseSafeMetricsJson(raw) {
  if (typeof raw !== "string" || !raw) return null;
  try {
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed) || Object.getPrototypeOf(parsed) !== Object.prototype) {
      return null;
    }
    if (hasProtoKeys(parsed)) return null;
    return parsed;
  } catch {
    return null;
  }
}

function chunk(list, size = IN_CHUNK) {
  const out = [];
  for (let i = 0; i < list.length; i += size) out.push(list.slice(i, i + size));
  return out;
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

function rowMatchesRequestedScope(row, scope) {
  if (!row || typeof row.app_id !== "string" || typeof scope !== "string" || !scope) return false;
  if (isPoolExcluded(row.app_id)) return false;
  if (typeof row.source_app_id === "string" && row.source_app_id && isPoolExcluded(row.source_app_id)) return false;
  let parsedSettings = null;
  if (typeof row.settings_json === "string" && row.settings_json) {
    try {
      const candidate = JSON.parse(row.settings_json);
      if (candidate && typeof candidate === "object" && !Array.isArray(candidate)) {
        parsedSettings = candidate;
        if (typeof parsedSettings.sourceAppId === "string" && isPoolExcluded(parsedSettings.sourceAppId)) return false;
        if (typeof parsedSettings.cartridgeId === "string" && isPoolExcluded(parsedSettings.cartridgeId)) return false;
        if (
          typeof parsedSettings.systemId === "string" &&
          typeof parsedSettings.cartridgeId === "string" &&
          isPoolExcluded(`${parsedSettings.systemId}/${parsedSettings.cartridgeId}`)
        ) {
          return false;
        }
      }
    } catch {
      parsedSettings = null;
    }
  }
  if (row.app_id === scope) return true;
  if (!scope.includes("/")) return false;
  const sanitized = sanitizeAppScopeForRunHeader(scope);
  if (!sanitized || sanitized === scope || row.app_id !== sanitized) return false;
  if (row.source_app_id !== scope || isPoolExcluded(row.source_app_id)) return false;
  if (
    !parsedSettings ||
    typeof row.settings_hash !== "string" ||
    !/^[0-9a-f]{64}$/.test(row.settings_hash)
  ) {
    return false;
  }
  try {
    if (parsedSettings.sourceAppId !== scope) return false;
    return hashSettingsSync(parsedSettings) === row.settings_hash;
  } catch {
    return false;
  }
}

async function readRunsPublicRows(
  db,
  scope,
  cohort,
  includeOffline,
  ownerList,
  { boardId = DEFAULT_BOARD_ID, direction = "desc", customBoardsOut = null } = {},
) {
  const schema = runsPublicSchemaInfo.get(db) ?? {
    hasBoardId: false,
    hasSortDirection: false,
    hasMetricsJson: false,
    hasVerificationTier: false,
    hasSystemId: false,
    hasCartridgeSha256: false,
  };
  const extraSelect = [
    schema.hasBoardId ? "board_id" : "",
    schema.hasSortDirection ? "sort_direction" : "",
    schema.hasMetricsJson ? "metrics_json" : "",
    schema.hasVerificationTier ? "verification_tier" : "",
    schema.hasSystemId ? "system_id" : "",
    schema.hasCartridgeSha256 ? "cartridge_sha256" : "",
  ].filter(Boolean);
  const extraSelectSql = extraSelect.length ? ", " + extraSelect.join(", ") : "";
  const extraNullsSql = extraSelect.length ? ", " + extraSelect.map(() => "NULL").join(", ") : "";
  const collectCustomBoards = Array.isArray(customBoardsOut) && schema.hasBoardId && schema.hasSortDirection;
  const boardSql = schema.hasBoardId
    ? (boardId === DEFAULT_BOARD_ID
        ? " AND (board_id='main' OR board_id='' OR board_id IS NULL)"
        : " AND board_id=?")
    : (boardId === DEFAULT_BOARD_ID
        ? ""
        : " AND json_extract(header_json, '$.boardId')=?");
  const boardArgs = boardId === DEFAULT_BOARD_ID ? [] : [boardId];
  const vmDefaultCohortSql = schema.hasSystemId
    ? " OR (system_id IS NOT NULL AND replayed=1 AND trust IN ('verified','audited') AND json_extract(header_json, '$.settings.vmReplaySchema')='id.vm-replay/v1' AND coalesce(json_extract(header_json, '$.settings.cohort'), 'default')='default')"
    : "";
  const cohortSql = cohort === "all"
    ? ""
    : cohort === "default"
      ? ` AND (settings_hash='default' OR settings_hash='' OR settings_hash IS NULL${vmDefaultCohortSql})`
      : " AND settings_hash=?";
  const cohortArgs = cohort !== "all" && cohort !== "default" ? [cohort] : [];
  const offlineSql = includeOffline ? "" : " AND (offline=0 OR (offline=1 AND trust='verified' AND replayed=1))";
  const orderDir = direction === "asc" ? "ASC" : "DESC";
  const scopeMatch = appScopeSqlClause(scope);
  const runSelectCols = `run_id, owner, app_id, settings_hash, started_at, ended_at, status,
        build_sha256, final_state_hash, json_extract(header_json, '$.scoreProof') AS proof_json,
        json_extract(header_json, '$.settings.cohort') AS vm_cohort,
        json_extract(header_json, '$.settings') AS settings_json,
        json_extract(header_json, '$.settings.sourceAppId') AS source_app_id,
        score, metric, trust, replayed, offline, next_tick_assisted, settings_changed, restarted, updated_at${extraSelectSql}`;
  const groups = ownerList ? chunk(ownerList, IN_CHUNK) : [null];
  const buildSql = (ownerSql, withMeta) => {
    const core = `SELECT ${withMeta ? "0 AS _board_meta, " : ""}${runSelectCols}
      FROM runs_public
      WHERE ${scopeMatch.sql} AND status='ended' AND score IS NOT NULL${boardSql}${cohortSql}${offlineSql}${ownerSql}
      ORDER BY score ${orderDir}, updated_at ASC`;
    if (!withMeta) return core;
    return `SELECT * FROM (${core})
      UNION ALL
      SELECT 1 AS _board_meta, board_id AS run_id, NULL, NULL, NULL, NULL, NULL, NULL,
        NULL, NULL, NULL, NULL, NULL, NULL,
        NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL${extraNullsSql}
      FROM (
        SELECT DISTINCT board_id FROM runs_public
        WHERE ${scopeMatch.sql} AND board_id != 'main' AND status='ended' AND replayed=1
          AND trust IN ('verified','audited') AND sort_direction IN ('asc','desc')
        ORDER BY board_id ASC
        LIMIT ?
      )`;
  };
  const splitRows = (rows) => {
    const out = [];
    for (let i = 0; i < rows.length; i++) {
      const r = rows[i];
      if (r && r._board_meta === 1) {
        if (typeof r.run_id === "string") customBoardsOut.push(r.run_id);
      } else {
        out.push(r);
      }
    }
    return out;
  };
  if (groups.length === 1) {
    const owners = groups[0];
    const ownerSql = owners ? ` AND owner IN (${owners.map(() => "?").join(",")})` : "";
    const ownerArgs = owners ?? [];
    if (collectCustomBoards) {
      const rows = await d1All(
        db,
        buildSql(ownerSql, true),
        ...scopeMatch.args,
        ...boardArgs,
        ...cohortArgs,
        ...ownerArgs,
        ...scopeMatch.args,
        MAX_LISTED_BOARDS_PER_SCOPE,
      );
      return splitRows(rows);
    }
    return d1All(db, buildSql(ownerSql, false), ...scopeMatch.args, ...boardArgs, ...cohortArgs, ...ownerArgs);
  }
  const results = [];
  for (let gi = 0; gi < groups.length; gi++) {
    const owners = groups[gi];
    const ownerSql = ` AND owner IN (${owners.map(() => "?").join(",")})`;
    const withMeta = collectCustomBoards && gi === 0;
    const rows = withMeta
      ? splitRows(
          await d1All(
            db,
            buildSql(ownerSql, true),
            ...scopeMatch.args,
            ...boardArgs,
            ...cohortArgs,
            ...owners,
            ...scopeMatch.args,
            MAX_LISTED_BOARDS_PER_SCOPE,
          ),
        )
      : await d1All(db, buildSql(ownerSql, false), ...scopeMatch.args, ...boardArgs, ...cohortArgs, ...owners);
    for (let i = 0; i < rows.length; i++) results.push(rows[i]);
  }
  return results;
}

function pushBest(map, row, compareOpts = undefined) {
  const prev = map.get(row.playerId);
  if (!prev || compareLeaderboardRows(row, prev, compareOpts) < 0) map.set(row.playerId, row);
}

function rankBucket(map, { groupByTrust = false, direction = "desc", tiebreakers = [] } = {}) {
  const compareOpts = { direction, tiebreakers };
  const rows = [...map.values()].sort((a, b) => compareLeaderboardRows(a, b, compareOpts)).map(r => ({ ...r }));
  return assignCompetitionRanks(rows, { groupByTrust, ...compareOpts });
}

function combineAndRankAll(lists, compareOpts = undefined) {
  return assignCompetitionRanks(
    lists
      .flat()
      .map(r => ({ ...r }))
      .sort((a, b) => compareLeaderboardRows(a, b, compareOpts)),
    { groupByTrust: true, ...(compareOpts ?? {}) },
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
    defaultIncludeSelfReported: false,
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

function resolveEffectiveBoardSpec(query, scope, boardId) {
  const known = getBoardSpec(scope, boardId, { allowDynamic: true, allowCustomBoardId: false });
  if (known) return { spec: known, registered: true, established: true };
  // For ad-hoc unregistered custom boards, infer & lock stored sort_direction once established.
  let storedDir = "desc";
  let established = false;
  if (tableExists(query, "league_board_entries")) {
    const hit = query(
      "SELECT sort_direction FROM league_board_entries WHERE scope=? AND board_id=? ORDER BY updated_at ASC LIMIT 1",
      scope,
      boardId,
    )[0];
    if (hit) {
      established = true;
      if (hit.sort_direction === "asc") storedDir = "asc";
    }
  }
  return {
    spec: getBoardSpec(scope, boardId, { allowDynamic: true, allowCustomBoardId: true, sortDirection: storedDir }),
    registered: false,
    established,
  };
}

async function listAvailableBoardsForScope(
  query,
  env,
  scope,
  { hasRunsTable = false, activeBoardSpec = null, d1CustomBoardIds = null } = {},
) {
  const byId = new Map();
  const registeredIds = new Set();
  for (const spec of listBoardSpecs(scope)) {
    registeredIds.add(spec.boardId);
    byId.set(spec.boardId, {
      boardId: spec.boardId,
      label: spec.label,
      category: spec.category,
      metric: spec.primaryMetric.key,
      direction: spec.direction,
    });
  }
  if (byId.size < MAX_LISTED_BOARDS_PER_SCOPE && tableExists(query, "league_board_entries")) {
    for (const r of query(
      "SELECT DISTINCT board_id, sort_direction FROM league_board_entries WHERE scope=? ORDER BY board_id ASC LIMIT ?",
      scope,
      MAX_LISTED_BOARDS_PER_SCOPE,
    )) {
      if (byId.size >= MAX_LISTED_BOARDS_PER_SCOPE) break;
      if (typeof r.board_id === "string" && isValidBoardId(r.board_id) && !byId.has(r.board_id)) {
        const s = getBoardSpec(scope, r.board_id, {
          allowDynamic: true,
          allowCustomBoardId: true,
          sortDirection: r.sort_direction === "asc" ? "asc" : "desc",
        });
        if (s) {
          byId.set(s.boardId, {
            boardId: s.boardId,
            label: s.label,
            category: s.category,
            metric: s.primaryMetric.key,
            direction: s.direction,
          });
        }
      }
    }
  }
  if (byId.size < MAX_LISTED_BOARDS_PER_SCOPE && tableExists(query, "league_match_stats")) {
    for (const r of query(
      "SELECT DISTINCT board_id FROM league_match_stats WHERE scope=? ORDER BY board_id ASC LIMIT ?",
      scope,
      MAX_LISTED_BOARDS_PER_SCOPE,
    )) {
      if (byId.size >= MAX_LISTED_BOARDS_PER_SCOPE) break;
      if (typeof r.board_id === "string" && isValidBoardId(r.board_id) && !byId.has(r.board_id)) {
        const s = getBoardSpec(scope, r.board_id, { allowDynamic: true, allowCustomBoardId: true });
        if (s) {
          byId.set(s.boardId, {
            boardId: s.boardId,
            label: s.label,
            category: s.category,
            metric: s.primaryMetric.key,
            direction: s.direction,
          });
        }
      }
    }
  }
  if (hasRunsTable && env?.GRAPH) {
    const runsSchema = runsPublicSchemaInfo.get(env.GRAPH) ?? {};
    if (runsSchema.hasBoardId && runsSchema.hasSortDirection) {
      let candidateBoardIds = d1CustomBoardIds;
      if (!Array.isArray(candidateBoardIds)) {
        const scopeMatch = appScopeSqlClause(scope);
        const d1BoardRows = await d1All(
          env.GRAPH,
          `SELECT DISTINCT board_id FROM runs_public
           WHERE ${scopeMatch.sql} AND board_id != 'main' AND status='ended' AND replayed=1
             AND trust IN ('verified','audited') AND sort_direction IN ('asc','desc')
           ORDER BY board_id ASC
           LIMIT ?`,
          ...scopeMatch.args,
          MAX_LISTED_BOARDS_PER_SCOPE,
        );
        candidateBoardIds = d1BoardRows.map((r) => r?.board_id);
      }
      for (const bid of candidateBoardIds) {
        if (typeof bid !== "string" || !isValidBoardId(bid) || registeredIds.has(bid)) {
          continue;
        }
        if (!byId.has(bid) && byId.size >= MAX_LISTED_BOARDS_PER_SCOPE) continue;
        const verifiedDir = await resolveVerifiedD1BoardDirection(env, scope, bid, runsSchema);
        if (verifiedDir === "asc" || verifiedDir === "desc") {
          const s = getBoardSpec(scope, bid, {
            allowDynamic: true,
            allowCustomBoardId: true,
            sortDirection: verifiedDir,
          });
          if (s && (byId.has(s.boardId) || byId.size < MAX_LISTED_BOARDS_PER_SCOPE)) {
            byId.set(s.boardId, {
              boardId: s.boardId,
              label: s.label,
              category: s.category,
              metric: s.primaryMetric.key,
              direction: s.direction,
            });
          }
        }
      }
    }
  }
  if (
    activeBoardSpec?.boardId &&
    byId.has(activeBoardSpec.boardId) &&
    !registeredIds.has(activeBoardSpec.boardId)
  ) {
    byId.get(activeBoardSpec.boardId).direction = activeBoardSpec.direction;
  }
  return [...byId.values()];
}

async function resolveVerifiedD1BoardDirection(env, scope, boardId, schema) {
  if (!env?.GRAPH || !schema?.hasBoardId || !schema?.hasSortDirection) return null;
  const extraCols = [
    schema.hasVerificationTier ? "verification_tier" : "",
    schema.hasSystemId ? "system_id" : "",
    schema.hasCartridgeSha256 ? "cartridge_sha256" : "",
  ].filter(Boolean);
  const extraSql = extraCols.length ? ", " + extraCols.join(", ") : "";
  const scopeMatch = appScopeSqlClause(scope);
  const rows = await d1All(
    env.GRAPH,
    `SELECT run_id, owner, app_id, settings_hash, started_at, ended_at, status,
            build_sha256, final_state_hash, json_extract(header_json, '$.scoreProof') AS proof_json,
            json_extract(header_json, '$.settings') AS settings_json,
            json_extract(header_json, '$.settings.sourceAppId') AS source_app_id,
            score, metric, trust, replayed, offline, next_tick_assisted, settings_changed, restarted, updated_at,
            board_id, sort_direction${extraSql}
     FROM runs_public
     WHERE ${scopeMatch.sql} AND board_id=? AND status='ended' AND replayed=1 AND trust IN ('verified','audited') AND sort_direction IN ('asc','desc')
     ORDER BY updated_at ASC
     LIMIT 32`,
    ...scopeMatch.args,
    boardId,
  );
  for (const r of rows) {
    if (!rowMatchesRequestedScope(r, scope)) continue;
    const cls = await classifyRunRow(r, env);
    if (cls?.receipt) {
      if (cls.receipt.sortDirection === "asc" || cls.receipt.sortDirection === "desc") {
        return cls.receipt.sortDirection;
      }
      return "desc";
    }
  }
  return null;
}

async function generalizedStandings(query, env, viewer, opts) {
  const { scope, boardId, cohort, filter, includeOffline, includeSelfReported, trustFilter, verificationTier, mode, ruleset } = opts;
  const limit = filter === "global" ? GLOBAL_LIMIT : PRIVATE_LIMIT;
  const hasRunsTable = await d1TableExists(env?.GRAPH, "runs_public");
  const defaultIncludeSelfReported = computeDefaultIncludeSelfReported(scope, env);
  const autoShowSelfReported =
    defaultIncludeSelfReported &&
    !opts.includeSelfReportedProvided &&
    verificationTier == null &&
    (opts.trustParam == null || opts.trustParam === "verified_tier") &&
    mode !== "next_tick";
  const tierRestrictsToVerifiedEarly =
    verificationTier === "verified_tier" ||
    (typeof verificationTier === "string" && VERIFIED_TIER_SET.has(verificationTier));
  const showSelfReportedEarly =
    includeSelfReported === true ||
    autoShowSelfReported ||
    trustFilter === "self_reported" ||
    verificationTier === "self_reported" ||
    (trustFilter === "all" && !tierRestrictsToVerifiedEarly);
  let { spec: boardSpec, registered: boardRegistered, established: boardEstablished } =
    resolveEffectiveBoardSpec(query, scope, boardId);
  if (!boardRegistered && hasRunsTable) {
    const runsSchema = runsPublicSchemaInfo.get(env.GRAPH) ?? {};
    const verifiedD1Dir = await resolveVerifiedD1BoardDirection(env, scope, boardId, runsSchema);
    if (verifiedD1Dir === "asc" || verifiedD1Dir === "desc") {
      boardSpec = getBoardSpec(scope, boardId, {
        allowDynamic: true,
        allowCustomBoardId: true,
        sortDirection: verifiedD1Dir,
      });
      boardEstablished = true;
    } else if (!boardEstablished && showSelfReportedEarly && runsSchema.hasBoardId && runsSchema.hasSortDirection) {
      const scopeMatch = appScopeSqlClause(scope);
      const dirRows = await d1All(
        env.GRAPH,
        `SELECT app_id, settings_hash,
                json_extract(header_json, '$.settings') AS settings_json,
                json_extract(header_json, '$.settings.sourceAppId') AS source_app_id,
                sort_direction
         FROM runs_public
         WHERE ${scopeMatch.sql} AND board_id=? AND status='ended' AND trust IN ('self_reported','offline') AND sort_direction IN ('asc','desc')
         ORDER BY updated_at ASC
         LIMIT 32`,
        ...scopeMatch.args,
        boardId,
      );
      const matchedDirRow = dirRows.find((r) => rowMatchesRequestedScope(r, scope));
      const d1Dir = matchedDirRow?.sort_direction;
      if (d1Dir === "asc" || d1Dir === "desc") {
        boardSpec = getBoardSpec(scope, boardId, {
          allowDynamic: true,
          allowCustomBoardId: true,
          sortDirection: d1Dir,
        });
      }
    }
  }
  const boardDirection = boardSpec?.direction === "asc" ? "asc" : "desc";
  const boardTiebreakers = Array.isArray(boardSpec?.tiebreakers) ? boardSpec.tiebreakers : [];
  const compareOpts = { direction: boardDirection, tiebreakers: boardTiebreakers };
  const isMainBoard = boardId === DEFAULT_BOARD_ID;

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
  let matchStatsUsed = false;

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
      if (includeOffline) pushBest(row.nextTickAssisted ? offlineStepMap : offlineMap, row, compareOpts);
    } else if (row.nextTickAssisted) {
      pushBest(stepMap, row, compareOpts);
    } else if ((row.trust === "verified" || row.trust === "audited") && !row.adjusted) {
      // Preserve each build and settings cohort's best *together* with its
      // exact proof. A smaller witnessed result cannot hide a larger replay.
      if (trustFilter === "audited" && row.trust !== "audited" ||
          trustFilter === "verified" && row.trust !== "verified") return;
      // Older Bricks builds are opt-in. A revision or build filter still
      // requires the exact historical release proof above.
      if (scope === "bricks" && !opts.build && !opts.revision && row.receipt &&
          row.receipt.buildSha256 !== env.RUN_VALIDATORS?.bricks?.buildSha256) return;
      const key = row.receipt
        ? replayKey(row.playerId, row.receipt, row.cohort)
        : JSON.stringify(["match", row.playerId, row.cohort, row.verificationTier ?? "verified_roc"]);
      const prev = verifiedMap.get(key);
      if (betterReplay(row, prev, compareOpts)) verifiedMap.set(key, row);
    } else {
      pushBest(selfMap, row, compareOpts);
    }
  };

  // 1. D1 `runs_public` (fail closed when `!env?.GRAPH` or table missing; transient D1 errors propagate as 503).
  const recordedMatchRunIds = new Set();
  if (tableExists(query, "league_match_runs")) {
    for (const mr of query("SELECT run_id FROM league_match_runs WHERE scope=? AND board_id=?", scope, boardId)) {
      if (typeof mr.run_id === "string") recordedMatchRunIds.add(mr.run_id);
    }
  }
  let d1CustomBoardIds = null;
  if (hasRunsTable) {
    runsPublicUsed = true;
    const ownerList = filter === "mine" ? [viewer] : filter === "friends" ? [...allowedPlayers] : null;
    if (!ownerList || ownerList.length > 0) {
      d1CustomBoardIds = [];
      const batch = await readRunsPublicRows(env.GRAPH, scope, cohort, includeOffline, ownerList, {
        boardId,
        direction: boardDirection,
        customBoardsOut: d1CustomBoardIds,
      });
      const hasWatermarks = optoutWatermarks.size > 0;
      for (let i = 0; i < batch.length; i++) {
        const r = batch[i];
        if (recordedMatchRunIds.size > 0 && recordedMatchRunIds.has(r.run_id)) continue;
        if (!rowMatchesRequestedScope(r, scope)) continue;
        if (!allowRow(r.owner, r.run_id)) continue;
        const score = validFiniteScore(r.score);
        if (score === null) continue;
        if (hasSuperBoard(scope) && isMainBoard && (!validPoints(scope, score) || cleanMetric(r.metric) !== "points")) continue;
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
        const prevStrictlyBetter = prev ? (boardDirection === "asc" ? prev.score < score : prev.score > score) : false;
        if (
          prev &&
          prev.trust === cls.trust &&
          prev.nextTickAssisted === cls.nextTickAssisted &&
          prev.offline === cls.offline &&
          prev.adjusted === cls.adjusted &&
          prevStrictlyBetter
        ) {
          continue;
        }
        const safeRunId = cleanReadRunId(r.run_id);
        const rowMetrics = parseSafeMetricsJson(r.metrics_json) ??
          (cls.receipt?.metrics && typeof cls.receipt.metrics === "object" && !Array.isArray(cls.receipt.metrics) && !hasProtoKeys(cls.receipt.metrics)
            ? cls.receipt.metrics
            : null);
        const vmLogicalCohort =
          isVmReceiptObject(cls.receipt) && (cohort === "default" || cohort === "all")
            ? (typeof r.vm_cohort === "string" && r.vm_cohort ? r.vm_cohort : "default")
            : String(r.settings_hash || "default");
        const row = {
          playerId: r.owner,
          avatarP2: "",
          displayName: "",
          score,
          metric: cleanMetric(r.metric),
          trust: cls.trust,
          verificationTier: cls.verificationTier,
          nextTickAssisted: cls.nextTickAssisted,
          adjusted: cls.adjusted,
          offline: cls.offline,
          cohort: vmLogicalCohort,
          badge: cls.badge,
          ...(rowMetrics ? { metrics: rowMetrics } : {}),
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

  // 2a. DO `league_board_entries` (multi-board, ASC/DESC, metrics, opt-in self_reported/offline).
  if (tableExists(query, "league_board_entries")) {
    const boardRows = cohort === "all"
      ? query(
          "SELECT id, scope, board_id, cohort, score, metric, sort_direction, metrics_json, next_tick_assisted, adjusted, offline, run_id, updated_at FROM league_board_entries WHERE scope=? AND board_id=?",
          scope,
          boardId,
        )
      : query(
          "SELECT id, scope, board_id, cohort, score, metric, sort_direction, metrics_json, next_tick_assisted, adjusted, offline, run_id, updated_at FROM league_board_entries WHERE scope=? AND board_id=? AND cohort=?",
          scope,
          boardId,
          cohort,
        );
    if (boardRows.length) entriesUsed = true;
    for (const r of boardRows) {
      if (r.scope !== scope && isPoolExcluded(r.scope)) continue;
      if (!allowRow(r.id, r.run_id)) continue;
      const score = validFiniteScore(r.score);
      if (score === null) continue;
      if (hasSuperBoard(scope) && isMainBoard && (!validPoints(scope, score) || cleanMetric(r.metric) !== "points")) continue;
      const offline = r.offline !== 0;
      if (offline && !includeOffline) continue;
      const nextTickAssisted = r.next_tick_assisted === 1;
      const adjusted = r.adjusted === 1;
      const safeRunId = cleanReadRunId(r.run_id);
      const rowMetrics = parseSafeMetricsJson(r.metrics_json);
      const row = {
        playerId: r.id,
        avatarP2: "",
        displayName: "",
        score,
        metric: cleanMetric(r.metric),
        trust: offline ? "offline" : "self_reported",
        verificationTier: "self_reported",
        nextTickAssisted,
        adjusted,
        offline,
        cohort: String(r.cohort || "default"),
        badge: offline
          ? (nextTickAssisted ? "offline * · step-assisted" : "offline *")
          : (nextTickAssisted ? "step-assisted" : "self-reported"),
        ...(rowMetrics ? { metrics: rowMetrics } : {}),
        ...(offline ? { offlineMarker: "*" } : {}),
        ...(safeRunId ? { runId: safeRunId } : {}),
        updatedAt: normUpdatedAt(r.updated_at),
      };
      const declaredRuleset = /^2[1-8]$/.test(String(r.cohort)) ? Number(r.cohort) : null;
      insertClassified(row, declaredRuleset);
    }
  }

  // 2b. DO `league_entries` (main board legacy `self_reported` / `offline`, never `verified`/`audited`).
  if (isMainBoard) {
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
        verificationTier: "self_reported",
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
  }

  // 3. Legacy DO `league_scores` (Midway / Pacifism / solo / super main boards -> `self_reported`).
  if (isMainBoard && (scope === "pacifism" || hasSoloBoard(scope) || hasSuperBoard(scope) || midway.has(scope))) {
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
        verificationTier: "self_reported",
        nextTickAssisted: false,
        adjusted: false,
        offline: false,
        cohort: String(r.difficulty),
        badge: "self-reported",
        updatedAt: 0,
      }, compareOpts);
    }
  }

  // 4. Legacy DO `wake_rankings` (`wake-rush` main board best/all -> `self_reported`) and `wake_verified` (`verified_roc`).
  if (isMainBoard && scope === "wake-rush") {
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
        verificationTier: "self_reported",
        nextTickAssisted: false,
        adjusted: false,
        offline: false,
        cohort: `${r.difficulty}:${r.stage}:${r.lap}`,
        badge: "self-reported",
        ...(Number.isSafeInteger(r.frames) && r.frames > 0 ? { frames: r.frames } : {}),
        updatedAt: normUpdatedAt(r.posted),
      }, compareOpts);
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
          verificationTier: "verified_roc",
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
        if (betterReplay(row, prev, compareOpts)) verifiedMap.set(key, row);
      }
    }
  }

  // 5. DO `league_match_stats` (W/L/D, K/D/A, KDA, Elo, winRate, streaks) — match boards only.
  if (boardSpec?.category === "match_competitive" && tableExists(query, "league_match_stats")) {
    const matchRows = cohort === "all"
      ? query(
          `SELECT player_id, scope, board_id, cohort, verification_tier, offline, wins, losses, draws,
                  kills, deaths, assists, elo, matches, streak, best_streak, updated_at
           FROM league_match_stats WHERE scope=? AND board_id=?`,
          scope,
          boardId,
        )
      : query(
          `SELECT player_id, scope, board_id, cohort, verification_tier, offline, wins, losses, draws,
                  kills, deaths, assists, elo, matches, streak, best_streak, updated_at
           FROM league_match_stats WHERE scope=? AND board_id=? AND cohort=?`,
          scope,
          boardId,
          cohort,
        );
    if (matchRows.length) matchStatsUsed = true;
    const primaryKey = boardSpec?.primaryMetric?.key ?? "elo";
    for (const r of matchRows) {
      if (r.scope !== scope && isPoolExcluded(r.scope)) continue;
      if (!allowRow(r.player_id, null)) continue;
      const isOfflineMatch = r.offline !== 0;
      if (isOfflineMatch && !includeOffline) continue;
      const wins = Math.max(0, Number(r.wins) || 0);
      const losses = Math.max(0, Number(r.losses) || 0);
      const draws = Math.max(0, Number(r.draws) || 0);
      const kills = Math.max(0, Number(r.kills) || 0);
      const deaths = Math.max(0, Number(r.deaths) || 0);
      const assists = Math.max(0, Number(r.assists) || 0);
      const matches = Math.max(0, Number(r.matches) || (wins + losses + draws));
      const elo = Number.isFinite(r.elo) ? Math.round(r.elo * 100) / 100 : DEFAULT_ELO_RATING;
      const kda = Math.round(computeKda(kills, deaths, assists) * 100) / 100;
      const winRate = Math.round(computeWinRate(wins, losses, draws) * 10000) / 10000;
      const streak = Number.isFinite(r.streak) ? Math.trunc(r.streak) : 0;
      const bestStreak = Number.isFinite(r.best_streak) ? Math.max(0, Math.trunc(r.best_streak)) : 0;
      const matchStats = {
        wins,
        losses,
        draws,
        kills,
        deaths,
        assists,
        kda,
        elo,
        winRate,
        matches,
        streak,
        bestStreak,
      };
      const primaryScore =
        primaryKey === "kda" ? kda :
        primaryKey === "wins" ? wins :
        primaryKey === "winRate" ? winRate :
        elo;
      const cleanPrimary = validFiniteScore(primaryScore);
      if (cleanPrimary === null) continue;
      const tier = !isOfflineMatch && VERIFICATION_TIER_SET.has(r.verification_tier)
        ? r.verification_tier
        : "self_reported";
      const isVerifiedMatch = !isOfflineMatch && VERIFIED_TIER_SET.has(tier);
      const trust = verificationTierToLegacyTrust(tier, { offline: isOfflineMatch });
      const row = {
        playerId: r.player_id,
        avatarP2: "",
        displayName: "",
        score: cleanPrimary,
        metric: primaryKey,
        trust,
        verificationTier: tier,
        nextTickAssisted: false,
        adjusted: false,
        offline: isOfflineMatch,
        cohort: String(r.cohort || "default"),
        badge: isOfflineMatch ? "offline *" : (isVerifiedMatch ? tier : "self-reported"),
        ...(isOfflineMatch ? { offlineMarker: "*" } : {}),
        metrics: { ...matchStats },
        matchStats,
        updatedAt: normUpdatedAt(r.updated_at),
      };
      insertClassified(row);
    }
  }

  const bucketLimit = limit;
  const pageLimit = opts.limit ?? bucketLimit;
  const offset = opts.offset ?? 0;
  const aroundViewer = opts.aroundViewer === true;

  const allVerifiedRows = rankBucket(verifiedMap, compareOpts);
  const allSelfReportedRows = rankBucket(selfMap, { groupByTrust: true, ...compareOpts });
  const allStepAssistedRows = rankBucket(stepMap, { groupByTrust: true, ...compareOpts });
  const allOfflinePlainRows = includeOffline ? rankBucket(offlineMap, { groupByTrust: true, ...compareOpts }) : [];
  const allOfflineStepRows = includeOffline ? rankBucket(offlineStepMap, { groupByTrust: true, ...compareOpts }) : [];
  const allOfflineRows = includeOffline ? combineAndRankAll([allOfflinePlainRows, allOfflineStepRows], compareOpts) : [];

  // Strict INTERSECTION (AND) of `mode`, `trustFilter`, and `verificationTier` across the FULL ranked list before slicing.
  let fullRows;
  if (mode === "next_tick") {
    if (trustFilter === "verified_tier" || trustFilter === "verified" || trustFilter === "audited" || VERIFIED_TIER_SET.has(trustFilter)) {
      fullRows = [];
    } else if (trustFilter === "self_reported" || trustFilter === "step_assisted") {
      fullRows = allStepAssistedRows;
    } else if (trustFilter === "offline") {
      fullRows = includeOffline ? allOfflineStepRows : [];
    } else {
      // `mode=next_tick&trust=all`: disjoint online step-assisted + optional offline step-assisted.
      fullRows = combineAndRankAll([allStepAssistedRows, includeOffline ? allOfflineStepRows : []], compareOpts);
    }
  } else if (trustFilter === "step_assisted") {
    // Explicit `mode=continuous` + `trust=step_assisted` is an empty intersection.
    fullRows = [];
  } else if (trustFilter === "verified_tier") {
    fullRows = allVerifiedRows;
  } else if (VERIFIED_TIER_SET.has(trustFilter)) {
    fullRows = assignCompetitionRanks(
      allVerifiedRows.filter(r => r.verificationTier === trustFilter).map(r => ({ ...r })),
      compareOpts,
    );
  } else if (trustFilter === "verified") {
    fullRows = assignCompetitionRanks(allVerifiedRows.filter(r => r.trust === "verified").map(r => ({ ...r })), compareOpts);
  } else if (trustFilter === "audited") {
    fullRows = assignCompetitionRanks(allVerifiedRows.filter(r => r.trust === "audited").map(r => ({ ...r })), compareOpts);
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
    ], compareOpts);
  }

  if (verificationTier && verificationTier !== "all") {
    if (verificationTier === "verified_tier") {
      fullRows = assignCompetitionRanks(
        fullRows
          .filter(
            r =>
              (r.trust === "verified" || r.trust === "audited") &&
              VERIFIED_TIER_SET.has(r.verificationTier) &&
              !r.nextTickAssisted &&
              !r.offline &&
              !r.adjusted,
          )
          .map(r => ({ ...r })),
        compareOpts,
      );
    } else if (VERIFIED_TIER_SET.has(verificationTier) && trustFilter !== verificationTier) {
      fullRows = assignCompetitionRanks(
        fullRows
          .filter(
            r =>
              (r.trust === "verified" || r.trust === "audited") &&
              r.verificationTier === verificationTier &&
              !r.nextTickAssisted &&
              !r.offline &&
              !r.adjusted,
          )
          .map(r => ({ ...r })),
        compareOpts,
      );
    } else if (verificationTier === "self_reported" && trustFilter !== "self_reported") {
      fullRows = assignCompetitionRanks(
        fullRows
          .filter(r => r.verificationTier === "self_reported")
          .map(r => ({ ...r })),
        { groupByTrust: true, ...compareOpts },
      );
    }
  }

  const tierRestrictsToVerified =
    verificationTier === "verified_tier" || VERIFIED_TIER_SET.has(verificationTier);

  // For wake-rush main board, deduplicate per player across trust tiers and cohorts:
  // higher trust wins first (so a self-reported run never demotes a verified player
  // below lower-scoring verified players), breaking ties by compareLeaderboardRows.
  if (isMainBoard && scope === "wake-rush" && fullRows.length > 1) {
    const bestByPlayer = new Map();
    for (const row of fullRows) {
      const prev = bestByPlayer.get(row.playerId);
      if (!prev || compareLeaderboardRows(row, prev, compareOpts) < 0) {
        bestByPlayer.set(row.playerId, row);
      }
    }
    if (bestByPlayer.size < fullRows.length) {
      const groupByTrust =
        !tierRestrictsToVerified &&
        trustFilter !== "verified_tier" &&
        trustFilter !== "verified" &&
        trustFilter !== "audited" &&
        !VERIFIED_TIER_SET.has(trustFilter);
      fullRows = assignCompetitionRanks(
        [...bestByPlayer.values()].sort((a, b) => compareLeaderboardRows(a, b, compareOpts)),
        { groupByTrust, ...compareOpts },
      );
    }
  }

  const totalPlayers = fullRows.length;
  const rows = fullRows.slice(offset, offset + pageLimit);
  const hasMore = offset + rows.length < totalPlayers;
  const nextCursor = hasMore ? String(offset + rows.length) : null;

  // Option 4 strict default hiding: never leak self-reported rows unless explicitly requested,
  // except on unconfigured VM ROMs without a verified scorer (Option 3 default-unhide exception),
  // where selfReportedRows remain strictly segregated from verified rows[].
  const showSelfReported =
    includeSelfReported === true ||
    autoShowSelfReported ||
    trustFilter === "self_reported" ||
    verificationTier === "self_reported" ||
    (trustFilter === "all" && !tierRestrictsToVerified);
  const selfReportedRows = showSelfReported ? allSelfReportedRows.slice(0, bucketLimit) : [];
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
        verificationTier: viewerRow.verificationTier ?? "self_reported",
        row: viewerRow,
      }
    : null;

  const boards = await listAvailableBoardsForScope(query, env, scope, {
    hasRunsTable,
    activeBoardSpec: boardSpec,
    d1CustomBoardIds,
  });

  return {
    format: "id.leaderboard/v1",
    scope,
    boardId,
    boardSpec: {
      boardId: boardSpec.boardId,
      label: boardSpec.label,
      category: boardSpec.category,
      metric: boardSpec.primaryMetric.key,
      direction: boardSpec.direction,
      tiebreakers: boardSpec.tiebreakers,
      metricsSchema: boardSpec.metricsSchema,
    },
    boards,
    verificationTiers: VERIFICATION_TIERS,
    selfReportedAvailable: true,
    defaultIncludeSelfReported: Boolean(defaultIncludeSelfReported),
    cohort,
    ...(ruleset === null ? {} : { ruleset }),
    filter,
    includeOffline,
    includeSelfReported,
    trustFilter,
    ...(verificationTier ? { verificationTier } : {}),
    mode,
    viewer,
    disabled: false,
    sources: {
      runsPublic: runsPublicUsed,
      entries: entriesUsed,
      legacy: legacyUsed,
      ...(matchStatsUsed ? { matchStats: true } : {}),
    },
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

async function verifyRunOwnershipForSubmission(query, env, viewer, scope, runId, { offline = false, nextTickAssisted = false, needClassification = false } = {}) {
  check(typeof runId === "string" && RUN_ID_RE.test(runId), "Invalid runId.");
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
    if (needClassification) {
      const schema = runsPublicSchemaInfo.get(env.GRAPH) ?? {};
      const extraCols = [
        schema.hasBoardId ? "board_id" : "",
        schema.hasSortDirection ? "sort_direction" : "",
        schema.hasVerificationTier ? "verification_tier" : "",
        schema.hasSystemId ? "system_id" : "",
        schema.hasCartridgeSha256 ? "cartridge_sha256" : "",
      ].filter(Boolean);
      const extraSql = extraCols.length ? ", " + extraCols.join(", ") : "";
      rows = await d1All(
        env.GRAPH,
        `SELECT run_id, owner, app_id, settings_hash, started_at, ended_at, status,
                build_sha256, final_state_hash, json_extract(header_json, '$.scoreProof') AS proof_json,
                json_extract(header_json, '$.settings') AS settings_json,
                json_extract(header_json, '$.settings.sourceAppId') AS source_app_id,
                score, metric, trust, replayed, offline, next_tick_assisted, settings_changed, restarted, updated_at${extraSql}
         FROM runs_public WHERE run_id=?`,
        runId,
      );
    } else {
      rows = await d1All(
        env.GRAPH,
        `SELECT owner, app_id, settings_hash,
                json_extract(header_json, '$.settings') AS settings_json,
                json_extract(header_json, '$.settings.sourceAppId') AS source_app_id,
                status, offline, next_tick_assisted, started_at, ended_at, updated_at
         FROM runs_public WHERE run_id=?`,
        runId,
      );
    }
  } catch {
    throw new LeagueError("Run verification storage unavailable.", 503);
  }
  check(rows.length > 0, "Unknown runId.", 404);
  check(rows[0].owner === viewer, "Run belongs to another player.", 403);
  check(!isPoolExcluded(rows[0].app_id) && rowMatchesRequestedScope(rows[0], scope), "Run belongs to a different app.", 403);
  const moderation = loadModeration(query, scope);
  check(!moderation.isBlocked(viewer, runId), "Run is moderated.", 403);
  const wmRow = query("SELECT withdrawn_at FROM league_optout_watermarks WHERE id=?", viewer)[0];
  if (wmRow && typeof wmRow.withdrawn_at === "number" && Number.isFinite(wmRow.withdrawn_at)) {
    const cutoff = wmRow.withdrawn_at;
    const startedOk = validRunTimestamp(rows[0].started_at) && rows[0].started_at > cutoff;
    const endedOk = validRunTimestamp(rows[0].ended_at) && rows[0].ended_at > cutoff;
    const updatedOk = validRunTimestamp(rows[0].updated_at) && rows[0].updated_at > cutoff;
    check(
      startedOk && endedOk && updatedOk && rows[0].started_at <= rows[0].ended_at,
      "Run predates player withdrawal.",
      403,
    );
  }
  check(rows[0].status === "ended", "Run has not ended.", 400);
  check(rows[0].offline === 0 || offline === true, "Offline run must be submitted with offline: true.", 400);
  check(rows[0].next_tick_assisted === 0 || nextTickAssisted === true, "Step-assisted run must be submitted with nextTickAssisted: true.", 400);
  return rows[0];
}

function checkCohortCap(query, viewer, scope, cohort) {
  const existingMain = query(
    "SELECT 1 FROM league_entries WHERE id=? AND scope=? AND cohort=? LIMIT 1",
    viewer,
    scope,
    cohort,
  );
  if (existingMain.length) return;
  const existingBoard = query(
    "SELECT 1 FROM league_board_entries WHERE id=? AND scope=? AND cohort=? LIMIT 1",
    viewer,
    scope,
    cohort,
  );
  if (existingBoard.length) return;
  const existingMatch = query(
    "SELECT 1 FROM league_match_stats WHERE player_id=? AND scope=? AND cohort=? LIMIT 1",
    viewer,
    scope,
    cohort,
  );
  if (existingMatch.length) return;
  const countRows = query(
    `SELECT count(*) AS n FROM (
       SELECT DISTINCT cohort FROM league_entries WHERE id=? AND scope=?
       UNION
       SELECT DISTINCT cohort FROM league_board_entries WHERE id=? AND scope=?
       UNION
       SELECT DISTINCT cohort FROM league_match_stats WHERE player_id=? AND scope=?
     )`,
    viewer,
    scope,
    viewer,
    scope,
    viewer,
    scope,
  );
  const cohortCount = Number(countRows[0]?.n ?? 0);
  check(cohortCount < MAX_COHORTS_PER_SCOPE, "Too many cohorts for this game.", 409);
}

function checkBoardCap(query, viewer, scope, boardId) {
  const staticBoards = new Set([DEFAULT_BOARD_ID, ...listBoardSpecs(scope).map(b => b.boardId)]);
  // Built-in static boards for the scope are always allowed without consuming ad-hoc cap.
  if (staticBoards.has(boardId)) return;
  const existingBoard = query(
    "SELECT 1 FROM league_board_entries WHERE id=? AND scope=? AND board_id=? LIMIT 1",
    viewer,
    scope,
    boardId,
  );
  if (existingBoard.length) return;
  const existingMatch = query(
    "SELECT 1 FROM league_match_stats WHERE player_id=? AND scope=? AND board_id=? LIMIT 1",
    viewer,
    scope,
    boardId,
  );
  if (existingMatch.length) return;
  const existingRows = query(
    `SELECT DISTINCT board_id FROM league_board_entries WHERE id=? AND scope=?
     UNION
     SELECT DISTINCT board_id FROM league_match_stats WHERE player_id=? AND scope=?`,
    viewer,
    scope,
    viewer,
    scope,
  );
  let adHocCount = 0;
  for (const row of existingRows) {
    if (!staticBoards.has(row.board_id)) adHocCount += 1;
  }
  check(adHocCount < MAX_BOARDS_PER_SCOPE, "Too many boards for this game.", 409);
}

function ensureProfileNotOptedOut(query, viewer, { requireExisting = false } = {}) {
  if (requireExisting) {
    check(query("SELECT 1 FROM league_players WHERE id=?", viewer).length,
      "Publish your profile before posting a score.", 409);
    return;
  }
  check(query("SELECT 1 FROM league_optout WHERE id=?", viewer).length === 0,
    "Rejoin the league before posting a score.", 409);
  if (!query("SELECT 1 FROM league_players WHERE id=?", viewer).length) {
    const { name, avatar } = resolveLeagueProfile(query, viewer, {}, true);
    query("INSERT OR IGNORE INTO league_players VALUES(?,?,?)", viewer, name, avatar);
  }
}

async function applyGeneralizedPost(storage, query, env, viewer, opts, message) {
  const verb = message.action ?? message.op;
  const only = (...fields) => check(
    Object.keys(message).every(k => k === "action" || k === "op" || fields.includes(k)),
    "Unexpected league fields.",
  );

  if (verb === "score" || verb === "submit_self_reported") {
    for (const key of Object.keys(message)) {
      check(!FORBIDDEN_SCORE_KEYS.has(key), "Cannot set server-owned ranking fields.");
    }
    if (verb === "score") {
      only("score", "boardId", "cohort", "metric", "metrics", "offline", "nextTickAssisted", "adjusted", "runId");
    } else {
      only("score", "boardId", "cohort", "metric", "sortDirection", "metrics", "offline", "nextTickAssisted", "adjusted", "runId");
    }

    const bodyBoardId = message.boardId;
    if (bodyBoardId !== undefined) {
      check(isValidBoardId(bodyBoardId), "Invalid boardId.");
    }
    if (opts.boardIdProvided && bodyBoardId !== undefined) {
      check(opts.boardId === bodyBoardId, "Board mismatch.");
    }
    const boardId = bodyBoardId ?? (opts.boardIdProvided ? opts.boardId : DEFAULT_BOARD_ID);
    let { spec: resolvedSpec, registered, established } = resolveEffectiveBoardSpec(query, opts.scope, boardId);
    let direction = resolvedSpec?.direction === "asc" ? "asc" : "desc";
    if (!registered) {
      const hasRunsTable = await d1TableExists(env?.GRAPH, "runs_public");
      if (hasRunsTable) {
        const verifiedD1Dir = await resolveVerifiedD1BoardDirection(
          env,
          opts.scope,
          boardId,
          runsPublicSchemaInfo.get(env.GRAPH) ?? {},
        );
        if (verifiedD1Dir === "asc" || verifiedD1Dir === "desc") {
          direction = verifiedD1Dir;
          established = true;
          resolvedSpec = getBoardSpec(opts.scope, boardId, {
            allowDynamic: true,
            allowCustomBoardId: true,
            sortDirection: verifiedD1Dir,
          });
        }
      }
    }
    if (verb === "submit_self_reported" && message.sortDirection !== undefined) {
      check(message.sortDirection === "asc" || message.sortDirection === "desc", "Invalid sortDirection.");
      if (!registered && !established) {
        direction = message.sortDirection;
      } else {
        check(
          message.sortDirection === direction,
          registered
            ? "Cannot override registered board sortDirection."
            : "Cannot override established custom board sortDirection.",
        );
      }
    }
    const activeSpec = registered
      ? resolvedSpec
      : getBoardSpec(opts.scope, boardId, { allowDynamic: true, allowCustomBoardId: true, sortDirection: direction });

    let cleanMetrics = null;
    if (message.metrics !== undefined) {
      const validated = validateMetrics(message.metrics, activeSpec, { allowExtra: true, maxBytes: 1024 });
      check(validated.ok, validated.ok ? "" : (validated.errors[0] || "Invalid metrics."));
      cleanMetrics = validated.metrics;
    }

    const rawScore = message.score !== undefined
      ? message.score
      : (cleanMetrics ? extractPrimaryScore(cleanMetrics, activeSpec) : null);
    const cleanScore = validFiniteScore(rawScore);
    check(cleanScore !== null, "Invalid score.");
    const useLegacyEntries =
      verb === "score" &&
      boardId === DEFAULT_BOARD_ID &&
      direction === "desc" &&
      cleanMetrics === null;
    if (!useLegacyEntries && activeSpec?.primaryMetric) {
      const pmMin = activeSpec.primaryMetric.min;
      const pmMax = activeSpec.primaryMetric.max;
      if (typeof pmMin === "number" && Number.isFinite(pmMin)) {
        check(cleanScore >= pmMin, "Score below board minimum.");
      }
      if (typeof pmMax === "number" && Number.isFinite(pmMax)) {
        check(cleanScore <= pmMax, "Score exceeds board maximum.");
      }
    }
    if (hasSuperBoard(opts.scope) && boardId === DEFAULT_BOARD_ID) check(validPoints(opts.scope, cleanScore), "Invalid score.");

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

    let metric =
      verb === "score" && boardId === DEFAULT_BOARD_ID
        ? "points"
        : (activeSpec?.primaryMetric?.key === "score" ? "points" : (activeSpec?.primaryMetric?.key ?? "points"));
    if (message.metric !== undefined) {
      metric = validText(message.metric, 64);
      check(metric && !HTML_ANGLE_RE.test(metric), "Invalid metric.");
    }
    if (hasSuperBoard(opts.scope) && boardId === DEFAULT_BOARD_ID) check(metric === "points", "Invalid metric.");

    const offline = message.offline ?? false;
    const nextTickAssisted = message.nextTickAssisted ?? false;
    const adjusted = message.adjusted ?? false;
    check(typeof offline === "boolean" && typeof nextTickAssisted === "boolean" && typeof adjusted === "boolean",
      "Invalid score flags.");

    let runId = null;
    if (message.runId !== undefined) {
      runId = message.runId;
      await verifyRunOwnershipForSubmission(query, env, viewer, opts.scope, runId, { offline, nextTickAssisted });
    }

    const trust = offline ? "offline" : "self_reported";

    const now = Date.now();
    storage.transactionSync(() => {
      ensureProfileNotOptedOut(query, viewer, { requireExisting: verb === "score" });
      checkCohortCap(query, viewer, opts.scope, cohort);
      if (useLegacyEntries) {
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
          now,
        );
      } else {
        checkBoardCap(query, viewer, opts.scope, boardId);
        if (!registered && !established) {
          const raceHit = query(
            "SELECT sort_direction FROM league_board_entries WHERE scope=? AND board_id=? ORDER BY updated_at ASC LIMIT 1",
            opts.scope,
            boardId,
          )[0];
          if (raceHit) {
            const lockedDir = raceHit.sort_direction === "asc" ? "asc" : "desc";
            check(lockedDir === direction, "Cannot override established custom board sortDirection.");
          }
        }
        const metricsJson = cleanMetrics ? JSON.stringify(cleanMetrics) : null;
        const existing = query(
          `SELECT score, metrics_json, updated_at FROM league_board_entries
           WHERE id=? AND scope=? AND board_id=? AND cohort=? AND trust=? AND next_tick_assisted=? AND adjusted=? AND offline=?`,
          viewer,
          opts.scope,
          boardId,
          cohort,
          trust,
          nextTickAssisted ? 1 : 0,
          adjusted ? 1 : 0,
          offline ? 1 : 0,
        )[0];
        let shouldWrite = !existing;
        if (existing) {
          const tiebreakers = Array.isArray(activeSpec?.tiebreakers) ? activeSpec.tiebreakers : [];
          const candRow = {
            playerId: viewer,
            score: cleanScore,
            trust,
            nextTickAssisted,
            adjusted,
            offline,
            cohort,
            scope: opts.scope,
            metrics: cleanMetrics,
            updatedAt: now,
          };
          const prevRow = {
            playerId: viewer,
            score: existing.score,
            trust,
            nextTickAssisted,
            adjusted,
            offline,
            cohort,
            scope: opts.scope,
            metrics: parseSafeMetricsJson(existing.metrics_json),
            updatedAt: normUpdatedAt(existing.updated_at),
          };
          // Strictly better on primary score or tiebreakers (exact ties keep incumbent).
          const strictlyBetter =
            (direction === "asc" ? candRow.score < prevRow.score : candRow.score > prevRow.score) ||
            (candRow.score === prevRow.score &&
              tiebreakers.length > 0 &&
              !sameRankMetrics(prevRow, candRow, tiebreakers) &&
              compareLeaderboardRows(candRow, prevRow, { direction, tiebreakers }) < 0);
          shouldWrite = strictlyBetter;
        }
        if (shouldWrite) {
          query(
            `INSERT INTO league_board_entries(
               id, scope, board_id, cohort, score, metric, sort_direction, metrics_json,
               trust, verification_tier, next_tick_assisted, adjusted, offline, run_id, updated_at
             ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
             ON CONFLICT(id, scope, board_id, cohort, trust, next_tick_assisted, adjusted, offline)
             DO UPDATE SET
               score=excluded.score,
               metric=excluded.metric,
               sort_direction=excluded.sort_direction,
               metrics_json=excluded.metrics_json,
               verification_tier='self_reported',
               run_id=excluded.run_id,
               updated_at=excluded.updated_at`,
            viewer,
            opts.scope,
            boardId,
            cohort,
            cleanScore,
            metric,
            direction,
            metricsJson,
            trust,
            "self_reported",
            nextTickAssisted ? 1 : 0,
            adjusted ? 1 : 0,
            offline ? 1 : 0,
            runId,
            now,
          );
        }
      }
    });
    return null;
  }

  if (verb === "record_match") {
    for (const key of Object.keys(message)) {
      check(!FORBIDDEN_SCORE_KEYS.has(key), "Cannot set server-owned ranking fields.");
    }
    only("boardId", "cohort", "outcome", "kills", "deaths", "assists", "opponentElo", "opponentId", "runId", "metrics", "offline");

    const bodyBoardId = message.boardId;
    if (bodyBoardId !== undefined) check(isValidBoardId(bodyBoardId), "Invalid boardId.");
    if (opts.boardIdProvided && bodyBoardId !== undefined) check(opts.boardId === bodyBoardId, "Board mismatch.");
    const boardId = bodyBoardId ?? (opts.boardIdProvided ? opts.boardId : "match:elo");
    const { spec: matchSpec } = resolveEffectiveBoardSpec(query, opts.scope, boardId);
    check(matchSpec?.category === "match_competitive", "Match stats require a competitive match board.");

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
    if (opts.cohortProvided && bodyCohort !== undefined) check(opts.cohort === bodyCohort, "Cohort mismatch.");
    const cohort = bodyCohort ?? (opts.cohortProvided ? opts.cohort : "default");
    check(cohort !== "all" && cohort !== "." && cohort !== "..", "Cannot post to wildcard cohort.");

    const outcome = message.outcome;
    check(outcome === "win" || outcome === "loss" || outcome === "draw", "Outcome must be win, loss, or draw.");

    const parseCombatInt = (val, name) => {
      if (val === undefined) return 0;
      check(Number.isSafeInteger(val) && val >= 0 && val <= 1_000_000, `Invalid ${name}.`);
      return val;
    };
    const kills = parseCombatInt(message.kills, "kills");
    const deaths = parseCombatInt(message.deaths, "deaths");
    const assists = parseCombatInt(message.assists, "assists");

    let explicitOppElo = null;
    if (message.opponentElo !== undefined) {
      check(
        typeof message.opponentElo === "number" &&
          Number.isFinite(message.opponentElo) &&
          message.opponentElo >= MIN_ELO_RATING &&
          message.opponentElo <= MAX_ELO_RATING,
        "Invalid opponentElo.",
      );
      explicitOppElo = message.opponentElo;
    }
    let opponentId = null;
    if (message.opponentId !== undefined) {
      check(publisher(message.opponentId) && message.opponentId !== viewer, "Invalid opponentId.");
      opponentId = message.opponentId;
    }
    const offline = message.offline ?? false;
    check(typeof offline === "boolean", "Invalid offline flag.");

    if (message.metrics !== undefined) {
      const validated = validateMetrics(message.metrics, matchSpec, { allowExtra: true, maxBytes: 1024 });
      check(validated.ok, validated.ok ? "" : (validated.errors[0] || "Invalid metrics."));
    }

    let runId = null;
    let verificationTier = "self_reported";
    let attestedOpponentElo = null;
    let attestedOpponentId = null;
    if (message.runId !== undefined) {
      runId = message.runId;
      const runRow = await verifyRunOwnershipForSubmission(query, env, viewer, opts.scope, runId, {
        offline,
        nextTickAssisted: false,
        needClassification: true,
      });
      const runBoardId = runRow.board_id || DEFAULT_BOARD_ID;
      check(runBoardId === boardId, "Run belongs to a different board.", 400);
      const runCohort = String(runRow.settings_hash || "default");
      check(runCohort === cohort, "Run belongs to a different cohort.", 400);
      const cls = await classifyRunRow(runRow, env);
      if (cls?.receipt && VERIFIED_TIER_SET.has(cls.verificationTier)) {
        const receiptBoardId = cls.receipt.boardId ?? DEFAULT_BOARD_ID;
        const receiptCohort = String(cls.receipt.settingsHash || "default");
        check(receiptBoardId === boardId, "Run belongs to a different board.", 400);
        check(receiptCohort === cohort, "Run belongs to a different cohort.", 400);
        const attested = extractSignedMatchAttestation(cls.receipt);
        const kdaNeedsCounters = matchSpec.primaryMetric?.key === "kda";
        if (attested && (!kdaNeedsCounters || attested.hasCombatCounters)) {
          check(
            attested.outcome === outcome &&
              attested.kills === kills &&
              attested.deaths === deaths &&
              attested.assists === assists,
            "Submitted match stats do not match signed receipt.",
            400,
          );
          if (explicitOppElo !== null) {
            check(
              attested.opponentElo !== null && explicitOppElo === attested.opponentElo,
              "Verified match cannot use unattested opponentElo.",
              400,
            );
          }
          if (attested.opponentId !== null) {
            check(attested.opponentId !== viewer, "Invalid opponentId.", 400);
          }
          if (opponentId !== null) {
            check(
              attested.opponentId !== null && opponentId === attested.opponentId,
              attested.opponentId === null
                ? "Verified match cannot use unattested opponentId."
                : "Submitted opponentId does not match signed receipt.",
              400,
            );
          }
          if (attested.opponentId !== null) {
            attestedOpponentId = attested.opponentId;
          }
          attestedOpponentElo = attested.opponentElo;
          verificationTier = cls.verificationTier;
        }
        // Otherwise fail closed: receipt without signed match attestation stays `self_reported`.
      }
    }

    const isVerifiedWrite = VERIFIED_TIER_SET.has(verificationTier);
    const storedOffline = isVerifiedWrite ? 0 : (offline ? 1 : 0);
    const now = Date.now();
    let matchStatsOut = null;
    storage.transactionSync(() => {
      ensureProfileNotOptedOut(query, viewer, { requireExisting: false });
      checkCohortCap(query, viewer, opts.scope, cohort);
      checkBoardCap(query, viewer, opts.scope, boardId);
      if (runId !== null) {
        const dup = query("SELECT 1 FROM league_match_runs WHERE run_id=?", runId);
        check(dup.length === 0, "Match run already recorded.", 409);
        query(
          "INSERT INTO league_match_runs(run_id, player_id, scope, board_id, created_at) VALUES(?,?,?,?,?)",
          runId,
          viewer,
          opts.scope,
          boardId,
          now,
        );
      }
      const prev = query(
        `SELECT wins, losses, draws, kills, deaths, assists, elo, matches, streak, best_streak
         FROM league_match_stats
         WHERE player_id=? AND scope=? AND board_id=? AND cohort=? AND verification_tier=? AND offline=?`,
        viewer,
        opts.scope,
        boardId,
        cohort,
        verificationTier,
        storedOffline,
      )[0] ?? {
        wins: 0,
        losses: 0,
        draws: 0,
        kills: 0,
        deaths: 0,
        assists: 0,
        elo: DEFAULT_ELO_RATING,
        matches: 0,
        streak: 0,
        best_streak: 0,
      };
      let oppElo = isVerifiedWrite ? attestedOpponentElo : explicitOppElo;
      const effectiveOpponentId = isVerifiedWrite ? attestedOpponentId : opponentId;
      if (oppElo === null && effectiveOpponentId !== null) {
        const oppRow = query(
          `SELECT elo FROM league_match_stats
           WHERE player_id=? AND scope=? AND board_id=? AND cohort=? AND verification_tier=? AND offline=?`,
          effectiveOpponentId,
          opts.scope,
          boardId,
          cohort,
          verificationTier,
          storedOffline,
        )[0];
        if (oppRow && Number.isFinite(oppRow.elo)) oppElo = oppRow.elo;
      }
      if (oppElo === null) oppElo = DEFAULT_ELO_RATING;

      const eloUpdate = computeEloUpdate({ ratingA: prev.elo, ratingB: oppElo, outcomeA: outcome });
      const nextWins = prev.wins + (outcome === "win" ? 1 : 0);
      const nextLosses = prev.losses + (outcome === "loss" ? 1 : 0);
      const nextDraws = prev.draws + (outcome === "draw" ? 1 : 0);
      const nextKills = prev.kills + kills;
      const nextDeaths = prev.deaths + deaths;
      const nextAssists = prev.assists + assists;
      const nextMatches = prev.matches + 1;
      const nextStreak =
        outcome === "win" ? (prev.streak >= 0 ? prev.streak + 1 : 1) :
        outcome === "loss" ? (prev.streak <= 0 ? prev.streak - 1 : -1) :
        0;
      const nextBestStreak = Math.max(prev.best_streak, nextStreak > 0 ? nextStreak : 0);

      query(
        `INSERT INTO league_match_stats(
           player_id, scope, board_id, cohort, verification_tier, offline,
           wins, losses, draws, kills, deaths, assists, elo, matches, streak, best_streak, updated_at
         ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
         ON CONFLICT(player_id, scope, board_id, cohort, verification_tier, offline)
         DO UPDATE SET
           wins=excluded.wins,
           losses=excluded.losses,
           draws=excluded.draws,
           kills=excluded.kills,
           deaths=excluded.deaths,
           assists=excluded.assists,
           elo=excluded.elo,
           matches=excluded.matches,
           streak=excluded.streak,
           best_streak=excluded.best_streak,
           updated_at=excluded.updated_at`,
        viewer,
        opts.scope,
        boardId,
        cohort,
        verificationTier,
        storedOffline,
        nextWins,
        nextLosses,
        nextDraws,
        nextKills,
        nextDeaths,
        nextAssists,
        eloUpdate.ratingA,
        nextMatches,
        nextStreak,
        nextBestStreak,
        now,
      );

      const kda = Math.round(computeKda(nextKills, nextDeaths, nextAssists) * 100) / 100;
      const winRate = Math.round(computeWinRate(nextWins, nextLosses, nextDraws) * 10000) / 10000;
      matchStatsOut = {
        boardId,
        cohort,
        verificationTier,
        offline: storedOffline === 1,
        wins: nextWins,
        losses: nextLosses,
        draws: nextDraws,
        kills: nextKills,
        deaths: nextDeaths,
        assists: nextAssists,
        kda,
        elo: eloUpdate.ratingA,
        eloDelta: eloUpdate.deltaA,
        winRate,
        matches: nextMatches,
        streak: nextStreak,
        bestStreak: nextBestStreak,
      };
    });
    return { matchStats: matchStatsOut };
  }

  storage.transactionSync(() => {
    switch (verb) {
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
  return null;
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
      let postExtra = null;
      if (write) {
        check(request.headers.get("origin") === origin, "Same-origin posting required.", 403);
        check(viewer, "Sign in at Launchpad first.", 401);
        check(admit(viewer), "Too many updates. Try again in a minute.", 429);
        checkPageAccess(query, opts.scope, viewer, true);
        const message = await command(request, GENERALIZED_BODY_LIMIT, { allowOp: true });
        const verb = message.action ?? message.op;
        check(!host || ["profile", "follow", "withdraw"].includes(verb),
          "Only verified runs can enter this board.");
        postExtra = await applyGeneralizedPost(storage, query, env, viewer, opts, message);
        invalidateLeagueCache(storage);
        committed = true;
      } else {
        checkPageAccess(query, opts.scope, viewer, false);
      }
      if (opts.history) {
        check(!write, "Leaderboard histories are read-only.", 405);
        const historyBody = buildLeaderboardHistory(query, opts);
        return Response.json(historyBody, { headers });
      }
      if (!host && (opts.boardId === "global" || opts.mode === "global")) {
        check(!write, "Global projection is read-only.", 405);
        const globalBody = buildGlobalBoardResponse(query, viewer, opts);
        return Response.json(globalBody, { headers });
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
            board: boardId, scope: opts.scope, defaultIncludeSelfReported: false, rows: [], viewerRank: null }, { headers });
        }
      }
      if (committed) {
        try {
          const body = await generalizedStandings(query, env, viewer, opts);
          return Response.json(postExtra ? { ...body, ...postExtra } : body, { headers });
        } catch (err) {
          console.error("League post-commit standings read failed", err?.name);
          const hasEntries =
            query("SELECT 1 FROM league_entries WHERE scope=? LIMIT 1", opts.scope).length > 0 ||
            query("SELECT 1 FROM league_board_entries WHERE scope=? LIMIT 1", opts.scope).length > 0 ||
            query("SELECT 1 FROM league_match_stats WHERE scope=? LIMIT 1", opts.scope).length > 0;
          return Response.json(
            {
              format: "id.leaderboard/v1",
              ok: true,
              standingsUnavailable: true,
              scope: opts.scope,
              boardId: opts.boardId,
              verificationTiers: VERIFICATION_TIERS,
              selfReportedAvailable: true,
              defaultIncludeSelfReported: Boolean(computeDefaultIncludeSelfReported(opts.scope, env)),
              cohort: opts.cohort,
              filter: opts.filter,
              includeOffline: opts.includeOffline,
              includeSelfReported: opts.includeSelfReported,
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
              ...(postExtra ?? {}),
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

/**
 * Projects `league_board_entries` across `main`, `diff:*`, and `aspect:*:scale:*`
 * boards for a given `scope` into a single comparable global ranking using
 * `buildGlobalProjection()`. Separate per-difficulty and per-aspect/scale boards
 * remain independently queryable via their exact `board_id`.
 */
export function projectGlobalBoardEntries(query, scope, options = {}) {
  if (!scope || !isValidAppScope(scope) || isPoolExcluded(scope)) return [];
  if (typeof query !== "function" || !tableExists(query, "league_board_entries")) return [];
  const rows = query(
    `SELECT id, scope, board_id, cohort, score, metric, sort_direction, metrics_json, trust,
            verification_tier, next_tick_assisted, adjusted, offline, run_id, updated_at
     FROM league_board_entries
     WHERE scope = ?`,
    scope,
  );
  if (!Array.isArray(rows) || rows.length === 0) return [];
  const specsByBoardId = new Map();
  for (const spec of listBoardSpecs(scope)) {
    specsByBoardId.set(spec.boardId, spec);
  }
  if (options?.specsByBoardId instanceof Map) {
    for (const [k, v] of options.specsByBoardId.entries()) specsByBoardId.set(k, v);
  } else if (options?.specsByBoardId && typeof options.specsByBoardId === "object") {
    for (const [k, v] of Object.entries(options.specsByBoardId)) specsByBoardId.set(k, v);
  }
  const filtered = rows
    .filter((r) => options?.includeOffline === true || !r.offline)
    .filter((r) => options?.includeSelfReported === true || normalizeVerificationTier(r.verification_tier, r.trust) !== "self_reported")
    .filter((r) => {
      if (!options?.difficulty) return true;
      const dims = parseBoardDimensions(r.board_id);
      return dims.difficulty === String(options.difficulty).toLowerCase();
    })
    .filter((r) => {
      if (!options?.aspect && !options?.scale) return true;
      const dims = parseBoardDimensions(r.board_id);
      if (options?.aspect && dims.aspect !== String(options.aspect).toLowerCase().replace(/:/g, "x")) return false;
      if (options?.scale && dims.scale !== String(options.scale).toLowerCase()) return false;
      return true;
    })
    .map((r) => ({
      playerId: r.id,
      scope: r.scope,
      boardId: r.board_id,
      cohort: r.cohort,
      score: r.score,
      metric: r.metric,
      sortDirection: r.sort_direction,
      trust: r.trust,
      verificationTier: r.verification_tier,
      runId: r.run_id,
      updatedAt: r.updated_at,
    }));
  const mainSpec = specsByBoardId.get(DEFAULT_BOARD_ID) ?? getBoardSpec(scope, DEFAULT_BOARD_ID);
  return buildGlobalProjection(filtered, specsByBoardId, {
    direction: options?.direction ?? mainSpec?.direction ?? "desc",
    dedupeByPlayer: options?.dedupeByPlayer !== false,
  });
}

function isoWeekPeriod(tsMs) {
  const ms = Number(tsMs);
  if (!Number.isFinite(ms) || ms <= 0) return "unknown";
  const d = new Date(ms);
  if (Number.isNaN(d.getTime())) return "unknown";
  const utc = new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate()));
  const day = utc.getUTCDay() || 7;
  utc.setUTCDate(utc.getUTCDate() + 4 - day);
  const yearStart = new Date(Date.UTC(utc.getUTCFullYear(), 0, 1));
  const weekNo = Math.ceil((((utc - yearStart) / 86400000) + 1) / 7);
  return `${utc.getUTCFullYear()}-W${String(weekNo).padStart(2, "0")}`;
}

function loadDisplayProfilesMap(query, playerIds) {
  const map = new Map();
  if (!Array.isArray(playerIds) || playerIds.length === 0) return map;
  if (!tableExists(query, "display_profiles")) return map;
  const unique = [...new Set(playerIds.filter((id) => typeof id === "string" && id))];
  if (!unique.length) return map;
  const placeholders = unique.map(() => "?").join(",");
  for (const row of query(`SELECT id, alias, hue FROM display_profiles WHERE id IN (${placeholders})`, ...unique)) {
    map.set(row.id, { alias: row.alias || "", hue: row.hue ?? null });
  }
  return map;
}

function buildGlobalBoardResponse(query, viewer, opts) {
  const projected = projectGlobalBoardEntries(query, opts.scope, {
    includeOffline: opts.includeOffline,
    includeSelfReported: opts.includeSelfReported,
  });
  const profiles = loadDisplayProfilesMap(query, projected.map((r) => r.playerId));
  const allRows = projected.map((r) => {
    const prof = profiles.get(r.playerId);
    return {
      rank: r.rank,
      id: r.playerId,
      playerId: r.playerId,
      alias: prof?.alias ?? "",
      hue: prof?.hue ?? null,
      score: r.globalScore,
      rawScore: r.rawScore,
      globalScore: r.globalScore,
      scoreMultiplier: r.scoreMultiplier,
      sourceBoardId: r.sourceBoardId,
      scoringMode: r.scoringMode,
      difficulty: r.difficulty,
      aspect: r.aspect,
      scale: r.scale,
      cohort: r.cohort,
      trust: r.trust,
      verificationTier: r.verificationTier,
      runId: r.runId,
      updatedAt: r.updatedAt,
    };
  });
  const sliced = allRows.slice(opts.offset, opts.offset + opts.limit);
  const hasMore = opts.offset + opts.limit < allRows.length;
  return {
    format: "id.leaderboard/v1",
    scope: opts.scope,
    boardId: "global",
    mode: "global",
    cohort: opts.cohort,
    filter: opts.filter,
    includeOffline: opts.includeOffline,
    includeSelfReported: opts.includeSelfReported,
    trustFilter: opts.trustFilter,
    viewer,
    totalPlayers: allRows.length,
    offset: opts.offset,
    hasMore,
    nextCursor: hasMore ? String(opts.offset + opts.limit) : null,
    viewerRank: viewer ? (allRows.find((r) => r.playerId === viewer)?.rank ?? null) : null,
    rows: sliced,
  };
}

function buildLeaderboardHistory(query, opts) {
  const rawRows = [];
  if (tableExists(query, "league_board_entries")) {
    const boardFilter = opts.boardIdProvided && opts.boardId !== "global";
    const rows = boardFilter
      ? query(
        `SELECT id, board_id, score, sort_direction, trust, verification_tier, offline, updated_at
         FROM league_board_entries
         WHERE scope = ? AND board_id = ?`,
        opts.scope,
        opts.boardId,
      )
      : query(
        `SELECT id, board_id, score, sort_direction, trust, verification_tier, offline, updated_at
         FROM league_board_entries
         WHERE scope = ?`,
        opts.scope,
      );
    for (const r of rows) {
      if (!opts.includeOffline && r.offline) continue;
      if (!opts.includeSelfReported && normalizeVerificationTier(r.verification_tier, r.trust) === "self_reported") continue;
      rawRows.push({
        playerId: r.id,
        boardId: r.board_id,
        score: Number(r.score ?? 0),
        direction: r.sort_direction === "asc" ? "asc" : "desc",
        updatedAt: Number(r.updated_at ?? 0),
      });
    }
  }
  if (rawRows.length === 0 && tableExists(query, "league_entries")) {
    const rows = query(
      `SELECT id, score, trust, offline, updated_at
       FROM league_entries
       WHERE scope = ?`,
      opts.scope,
    );
    for (const r of rows) {
      if (!opts.includeOffline && r.offline) continue;
      if (!opts.includeSelfReported && normalizeVerificationTier(null, r.trust) === "self_reported") continue;
      rawRows.push({
        playerId: r.id,
        boardId: DEFAULT_BOARD_ID,
        score: Number(r.score ?? 0),
        direction: "desc",
        updatedAt: Number(r.updated_at ?? 0),
      });
    }
  }

  const profiles = loadDisplayProfilesMap(query, rawRows.map((r) => r.playerId));
  const byPeriod = new Map();
  for (const row of rawRows) {
    const period = isoWeekPeriod(row.updatedAt);
    if (!byPeriod.has(period)) byPeriod.set(period, []);
    byPeriod.get(period).push(row);
  }
  const sortedPeriodIds = [...byPeriod.keys()].sort();
  const prevRanks = new Map();
  const periodsAsc = [];
  for (const periodId of sortedPeriodIds) {
    const entries = byPeriod.get(periodId);
    const direction = entries[0]?.direction === "asc" ? "asc" : "desc";
    const bestByPlayer = new Map();
    for (const e of entries) {
      const prev = bestByPlayer.get(e.playerId);
      const isBetter = !prev || (direction === "asc" ? e.score < prev.score : e.score > prev.score);
      if (isBetter) bestByPlayer.set(e.playerId, e);
    }
    const ranked = [...bestByPlayer.values()]
      .sort((a, b) => (direction === "asc" ? a.score - b.score : b.score - a.score) || a.updatedAt - b.updatedAt)
      .slice(0, 25)
      .map((e, idx) => {
        const rank = idx + 1;
        const previousRank = prevRanks.get(e.playerId) ?? null;
        const rankDelta = previousRank === null ? null : previousRank - rank;
        const prof = profiles.get(e.playerId);
        return {
          rank,
          previousRank,
          rankDelta,
          playerId: e.playerId,
          alias: prof?.alias ?? "",
          score: e.score,
          boardId: e.boardId,
          updatedAt: e.updatedAt,
        };
      });
    for (const item of ranked) prevRanks.set(item.playerId, item.rank);
    periodsAsc.push({
      period: periodId,
      totalEntries: entries.length,
      totalPlayers: bestByPlayer.size,
      rows: ranked,
    });
  }
  return {
    format: "id.leaderboard-history/v1",
    scope: opts.scope,
    boardId: opts.boardId,
    periods: periodsAsc.reverse(),
  };
}


