// Public leaderboards (`id.leaderboard/v1`) and legacy Midway / Pacifism / Wake Rush boards.
// Strict trust provenance: client POST claims are ALWAYS `self_reported` (or `offline`).
// Only server-replayed `runs_public` rows (`trust='verified', replayed=1, offline=0,
// next_tick_assisted=0, settings_changed=0, restarted=0, status='ended'`) emit `verified`.
// Local saves, match inputs, private names, other seats and block lists stay private.
import { initializeWake, wakeBoard, submitWake, wakeStandings } from "./wake-league.mjs";
import { midway } from "../../id/examples/roc-web-wasm/web/midway.mjs";
import { defaultAlias, personID, trueColor } from "../player/club/identity.mjs";
import { encodePortrait, portraitFor, validPortrait } from "../community/portraits.mjs";

const headers = { "cache-control": "private, no-store", "x-content-type-options": "nosniff" };
const ready = new WeakSet();
const publisher = id => personID(id);
const LEGACY_AVATARS = new Set(["fox", "owl", "cat", "frog"]);
const POOL_IDS = new Set([
  "pool",
  "super-backroom-pool",
  "backroom-pool",
  "super-pool",
  "pool-table",
  "super-backroom-pool-table",
]);
export const POOL_EXCLUDED_IDS = Object.freeze([...POOL_IDS]);
const POOL_IDS_FLAT = new Set(POOL_EXCLUDED_IDS.map(id => id.replace(/-/g, "")));
export const TRUST_LEVELS = Object.freeze(["audited", "verified", "self_reported", "offline"]);
const TRUST_SET = new Set(TRUST_LEVELS);
const TRUST_ORDER = Object.freeze({ audited: 0, verified: 1, self_reported: 2, offline: 3 });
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
const RUN_ID_RE = /^[a-zA-Z0-9_-]{8,128}$/;
const IN_CHUNK = 80;
const GLOBAL_LIMIT = 100;
const PRIVATE_LIMIT = 250;
const LEGACY_BODY_LIMIT = 1024;
const GENERALIZED_BODY_LIMIT = 2048;

export function normalizeScopeToken(value) {
  if (typeof value !== "string") return "";
  let text = value;
  for (let i = 0; i < 2 && text.includes("%"); i++) {
    try {
      const decoded = decodeURIComponent(text);
      if (decoded === text) break;
      text = decoded;
    } catch {
      break;
    }
  }
  return text
    .normalize("NFKC")
    .replace(/\p{Cf}/gu, "")
    .trim()
    .toLowerCase()
    .replace(/[\s_/-]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

export function isPoolExcluded(value) {
  const norm = normalizeScopeToken(value);
  return POOL_IDS.has(norm) || POOL_IDS_FLAT.has(norm.replace(/-/g, ""));
}

export function compareLeaderboardRows(a, b) {
  const ta = TRUST_ORDER[a?.trust] ?? 99;
  const tb = TRUST_ORDER[b?.trust] ?? 99;
  if (ta !== tb) return ta - tb;
  const scoreDiff = Number(b?.score ?? 0) - Number(a?.score ?? 0);
  if (scoreDiff !== 0) return scoreDiff;
  const timeDiff = Number(a?.updatedAt ?? 0) - Number(b?.updatedAt ?? 0);
  if (timeDiff !== 0) return timeDiff;
  const pa = String(a?.playerId ?? "");
  const pb = String(b?.playerId ?? "");
  if (pa !== pb) return pa < pb ? -1 : 1;
  const sa = String(a?.scope ?? "");
  const sb = String(b?.scope ?? "");
  if (sa !== sb) return sa < sb ? -1 : 1;
  const ra = String(a?.runId ?? "");
  const rb = String(b?.runId ?? "");
  return ra < rb ? -1 : ra > rb ? 1 : 0;
}

function assignCompetitionRanks(rows, { groupByTrust = false } = {}) {
  for (let i = 0; i < rows.length; i++) {
    const prev = i > 0 ? rows[i - 1] : null;
    const tied = prev && prev.score === rows[i].score && (!groupByTrust || prev.trust === rows[i].trust);
    rows[i].rank = tied ? prev.rank : i + 1;
  }
  return rows;
}

// Pure deterministic shard merge (S13.11):
// `topN(mergeShardStandings(perGameShards)) === topN(global)` with ties,
// trust ordering, and hard Pool exclusion.
export function mergeShardStandings(shards, { limit = GLOBAL_LIMIT, includeOffline = false, trust = null, mode = null } = {}) {
  if (!Array.isArray(shards)) return [];
  const cap = Number.isInteger(limit) && limit > 0 ? Math.min(limit, 1000) : GLOBAL_LIMIT;
  const bestByKey = new Map();
  for (const shard of shards) {
    if (!Array.isArray(shard)) continue;
    for (const raw of shard) {
      if (!raw || typeof raw !== "object") continue;
      if (isPoolExcluded(raw.scope) || isPoolExcluded(raw.appId) || isPoolExcluded(raw.game)) continue;
      if (!TRUST_SET.has(raw.trust)) continue;
      if (typeof raw.score !== "number" || !Number.isFinite(raw.score)) continue;
      if (typeof raw.playerId !== "string" || !raw.playerId) continue;
      const offline = raw.offline === true || raw.trust === "offline";
      const nextTickAssisted = raw.nextTickAssisted === true;
      const adjusted = raw.adjusted === true;
      if (offline && !includeOffline) continue;
      if (mode === "next_tick" || trust === "step_assisted") {
        if (!nextTickAssisted) continue;
      } else if (trust && trust !== "all") {
        if (trust === "verified_tier") {
          if ((raw.trust !== "audited" && raw.trust !== "verified") || nextTickAssisted || offline || adjusted) continue;
        } else if (trust === "verified" || trust === "audited") {
          if (raw.trust !== trust || nextTickAssisted || offline || adjusted) continue;
        } else if (trust === "self_reported") {
          if (raw.trust !== "self_reported" || nextTickAssisted || offline) continue;
        } else if (trust === "offline") {
          if (!offline) continue;
        }
      }
      const key = `${raw.playerId}\0${raw.scope ?? ""}\0${raw.cohort ?? "default"}\0${raw.trust}\0${nextTickAssisted ? 1 : 0}\0${adjusted ? 1 : 0}\0${offline ? 1 : 0}`;
      const existing = bestByKey.get(key);
      if (!existing || compareLeaderboardRows(raw, existing) < 0) {
        bestByKey.set(key, { ...raw, offline, nextTickAssisted, adjusted });
      }
    }
  }
  const merged = [...bestByKey.values()].sort(compareLeaderboardRows).slice(0, cap);
  return assignCompetitionRanks(merged, { groupByTrust: !trust || trust === "all" });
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
  if (/[\p{Cc}\p{Cs}\p{Bidi_Control}\p{Zl}\p{Zp}]/u.test(text)) return "";
  if (!/[^\s\p{Cf}]/u.test(text)) return "";
  return text;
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
    query(`CREATE TABLE IF NOT EXISTS league_moderation(
      target_key TEXT PRIMARY KEY, kind TEXT NOT NULL, scope TEXT, reason TEXT, created_at INTEGER NOT NULL)`);
    initializeWake(query);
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

async function d1TableExists(db, name) {
  if (!db || typeof db.prepare !== "function") return false;
  try {
    const rows = await d1All(db, "SELECT 1 AS ok FROM sqlite_master WHERE type='table' AND name=?", name);
    return rows.length > 0;
  } catch {
    return false;
  }
}

async function command(request, maxBytes = LEGACY_BODY_LIMIT) {
  check(request.headers.get("content-type")?.split(";")[0] === "application/json", "Expected JSON.", 415);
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
  query("DELETE FROM league_follows WHERE viewer=? OR player=?", viewer, viewer);
  query("DELETE FROM wake_rankings WHERE id=?", viewer);
  query("DELETE FROM league_scores WHERE id=?", viewer);
  query("DELETE FROM league_entries WHERE id=?", viewer);
  query("DELETE FROM league_players WHERE id=?", viewer);
  query(
    `INSERT INTO league_optout(id, withdrawn_at) VALUES(?,?)
     ON CONFLICT(id) DO UPDATE SET withdrawn_at=excluded.withdrawn_at`,
    viewer,
    Date.now(),
  );
}

function update(query, viewer, game, difficulty, message) {
  const only = (...fields) => check(Object.keys(message).every(k => k === "action" || fields.includes(k)),
    "Unexpected league fields.");
  switch (message.action) {
    case "profile": {
      only("name", "avatar");
      const name = validText(message.name, 24);
      check(name, "Use a display name of 1–24 characters.");
      check(LEGACY_AVATARS.has(message.avatar), "Select a player avatar.");
      query(`INSERT INTO league_players VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET
        name=excluded.name, avatar=excluded.avatar`, viewer, name, message.avatar);
      query("DELETE FROM league_optout WHERE id=?", viewer);
      break;
    }
    case "score": {
      only("score");
      const { score } = message;
      check(Number.isSafeInteger(score) && score >= 0 && score <= 1e9, "Invalid score.");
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
  const profile = viewer && query("SELECT id,name,avatar FROM league_players WHERE id=?", viewer)[0] || null;
  const following = !viewer ? [] : query(`SELECT id,name,avatar FROM league_follows f
    JOIN league_players p ON f.player=p.id WHERE viewer=? ORDER BY name,id`, viewer);
  const best = profile ? query("SELECT score FROM league_scores WHERE id=? AND game=? AND difficulty=?",
    viewer, game, difficulty)[0]?.score ?? null : null;
  // Filter *before* taking the top 100 so friends below the global cutoff still appear.
  const rows = friends
    ? query(`SELECT id,name,avatar,score FROM
        (SELECT player AS id FROM league_follows WHERE viewer=? UNION ALL SELECT ?)
        JOIN league_scores USING(id) JOIN league_players USING(id)
        WHERE game=? AND difficulty=? ORDER BY score DESC,id`, viewer, viewer, game, difficulty)
    : query(`SELECT id,name,avatar,score FROM league_scores JOIN league_players USING(id)
        WHERE game=? AND difficulty=? ORDER BY score DESC,id LIMIT 100`, game, difficulty);
  for (const [i, row] of rows.entries()) {
    row.rank = i && rows[i-1].score === row.score ? rows[i-1].rank : i + 1;
  }
  return { viewer, profile, following, rows, best, selfReported: true };
}

function checkPageAccess(query, scope, filter, viewer) {
  const match = PAGE_SCOPE_RE.exec(scope);
  if (!match) return;
  const pageId = match[1];
  if (!tableExists(query, "pages")) throw new LeagueError("Page not found.", 404);
  const page = query("SELECT id,owner,scope FROM pages WHERE id=?", pageId)[0];
  if (!page) throw new LeagueError("Page not found.", 404);
  if (page.scope === "public") return;
  if (filter === "mine" && viewer && page.owner === viewer) return;
  throw new LeagueError("Page not found.", viewer ? 403 : 404);
}

function parseBoolParam(raw, fallback = false) {
  if (raw == null) return fallback;
  if (raw === "true" || raw === "1") return true;
  if (raw === "false" || raw === "0") return false;
  throw new LeagueError("Invalid includeOffline parameter.", 400);
}

function parseGeneralizedParams(params) {
  const allowed = new Set(["scope", "cohort", "filter", "includeOffline", "trust", "mode"]);
  for (const key of params.keys()) {
    check(allowed.has(key) && params.getAll(key).length === 1, "Unexpected league parameters.");
  }
  const scope = params.get("scope");
  check(typeof scope === "string" && (SCOPE_RE.test(scope) || PAGE_SCOPE_RE.test(scope)), "Select a valid scope.");
  const cohortRaw = params.get("cohort");
  const cohort = cohortRaw == null ? "default" : cohortRaw;
  check(cohort === "all" || COHORT_RE.test(cohort), "Invalid cohort.");
  const filter = params.get("filter") ?? "global";
  check(FILTERS.has(filter), "Invalid filter.");
  const includeOffline = parseBoolParam(params.get("includeOffline"), false);
  const mode = params.get("mode") ?? "continuous";
  check(MODES.has(mode), "Invalid mode.");
  const trustParam = params.get("trust");
  const trustFilter = trustParam ?? (mode === "next_tick" ? "step_assisted" : "verified_tier");
  check(TRUST_FILTERS.has(trustFilter), "Invalid trust filter.");
  return { scope, cohort, cohortProvided: cohortRaw != null, filter, includeOffline, mode, trustFilter };
}

function loadModeration(query, scope) {
  const players = new Set();
  const runs = new Set();
  const rows = query("SELECT target_key, kind, scope FROM league_moderation WHERE scope IS NULL OR scope='' OR scope=?", scope);
  for (const row of rows) {
    if (row.kind === "player") players.add(row.target_key);
    else if (row.kind === "run") runs.add(row.target_key);
  }
  const isBlocked = (playerId, runId) =>
    players.has(playerId) ||
    players.has(`${scope}:${playerId}`) ||
    Boolean(runId && (runs.has(runId) || runs.has(`${scope}:${runId}`)));
  return { isBlocked };
}

function loadOptout(query) {
  const set = new Set();
  for (const row of query("SELECT id FROM league_optout")) set.add(row.id);
  return set;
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

function classifyRunRow(row) {
  const offline = Number(row.offline) === 1;
  const nextTickAssisted = Number(row.next_tick_assisted) === 1;
  const adjusted = Number(row.settings_changed) === 1 || Number(row.restarted) === 1;
  const replayed = Number(row.replayed) === 1;
  // Never emit `audited` from `runs_public`. Only cleanly replayed rows become `verified`.
  if (offline) {
    return { trust: "offline", offline: true, nextTickAssisted, adjusted, badge: "offline *", offlineMarker: "*" };
  }
  if (row.trust === "verified" && replayed && !nextTickAssisted && !adjusted) {
    return { trust: "verified", offline: false, nextTickAssisted: false, adjusted: false, badge: "verified" };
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
  const cohortSql = cohort !== "all" && cohort !== "default" ? " AND settings_hash=?" : "";
  const cohortArgs = cohort !== "all" && cohort !== "default" ? [cohort] : [];
  const offlineSql = includeOffline ? "" : " AND offline=0";
  const results = [];
  const groups = ownerList ? chunk(ownerList, IN_CHUNK) : [null];
  for (const owners of groups) {
    const ownerSql = owners ? ` AND owner IN (${owners.map(() => "?").join(",")})` : "";
    const ownerArgs = owners ?? [];
    const sql = `SELECT run_id, owner, app_id, settings_hash, score, metric, trust, replayed,
        offline, next_tick_assisted, settings_changed, restarted, updated_at
      FROM runs_public
      WHERE app_id=? AND status='ended' AND score IS NOT NULL${cohortSql}${offlineSql}${ownerSql}`;
    const rows = await d1All(db, sql, scope, ...cohortArgs, ...ownerArgs);
    results.push(...rows);
  }
  return results;
}

function pushBest(map, row) {
  const prev = map.get(row.playerId);
  if (!prev || compareLeaderboardRows(row, prev) < 0) map.set(row.playerId, row);
}

function finalizeBucket(map, cap) {
  const rows = [...map.values()].sort(compareLeaderboardRows).slice(0, cap);
  return assignCompetitionRanks(rows, { groupByTrust: false });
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
      row.avatarP2 = validPortrait(pc?.avatar)
        ? pc.avatar
        : validPortrait(lp?.avatar)
          ? lp.avatar
          : encodePortrait(portraitFor(row.playerId));
      row.displayName = lp?.name || dp?.alias || defaultAlias(trueColor(row.playerId));
    }
  }
}

async function generalizedStandings(query, env, viewer, opts) {
  const { scope, cohort, filter, includeOffline, trustFilter, mode } = opts;
  const limit = filter === "global" ? GLOBAL_LIMIT : PRIVATE_LIMIT;
  const optout = loadOptout(query);
  const moderation = loadModeration(query, scope);
  const allowedPlayers = filter === "friends" ? resolveFriendsSet(query, viewer) : filter === "mine" ? new Set([viewer]) : null;
  const allowRow = (playerId, runId) =>
    publisher(playerId) &&
    !optout.has(playerId) &&
    !moderation.isBlocked(playerId, runId) &&
    (!allowedPlayers || allowedPlayers.has(playerId));

  const verifiedMap = new Map();
  const selfMap = new Map();
  const stepMap = new Map();
  const offlineMap = new Map();

  let runsPublicUsed = false;
  let entriesUsed = false;
  let legacyUsed = false;

  const insertClassified = (row) => {
    if (row.offline) {
      if (includeOffline) pushBest(offlineMap, row);
    } else if (row.nextTickAssisted) {
      pushBest(stepMap, row);
    } else if ((row.trust === "verified" || row.trust === "audited") && !row.adjusted) {
      pushBest(verifiedMap, row);
    } else {
      pushBest(selfMap, row);
    }
  };

  // 1. D1 `runs_public` (fail closed when `!env?.GRAPH` or table missing).
  const hasRunsTable = await d1TableExists(env?.GRAPH, "runs_public");
  if (hasRunsTable) {
    runsPublicUsed = true;
    const ownerList = filter === "mine" ? [viewer] : filter === "friends" ? [...allowedPlayers] : null;
    if (!ownerList || ownerList.length > 0) {
      const batch = await readRunsPublicRows(env.GRAPH, scope, cohort, includeOffline, ownerList);
      for (const r of batch) {
        if (isPoolExcluded(r.app_id)) continue;
        if (!allowRow(r.owner, r.run_id)) continue;
        const score = Number(r.score);
        if (r.score === null || r.score === "" || typeof r.score === "boolean" || !Number.isFinite(score)) continue;
        const cls = classifyRunRow(r);
        if (cls.offline && !includeOffline) continue;
        const row = {
          playerId: r.owner,
          avatarP2: "",
          displayName: "",
          score,
          metric: typeof r.metric === "string" && r.metric ? r.metric.slice(0, 64) : "points",
          trust: cls.trust,
          nextTickAssisted: cls.nextTickAssisted,
          adjusted: cls.adjusted,
          offline: cls.offline,
          cohort: String(r.settings_hash || "default"),
          badge: cls.badge,
          ...(cls.offline ? { offlineMarker: "*" } : {}),
          ...(r.run_id ? { runId: String(r.run_id) } : {}),
          updatedAt: Number(r.updated_at) || 0,
        };
        if (cls.offline) {
          if (includeOffline) pushBest(offlineMap, row);
          if (includeOffline && cls.nextTickAssisted) pushBest(stepMap, row);
        } else {
          insertClassified(row);
        }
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
    if (isPoolExcluded(r.scope)) continue;
    if (!allowRow(r.id, r.run_id)) continue;
    const score = Number(r.score);
    if (!Number.isFinite(score)) continue;
    const offline = Number(r.offline) === 1;
    if (offline && !includeOffline) continue;
    const nextTickAssisted = Number(r.next_tick_assisted) === 1;
    const adjusted = Number(r.adjusted) === 1;
    const row = {
      playerId: r.id,
      avatarP2: "",
      displayName: "",
      score,
      metric: typeof r.metric === "string" && r.metric ? r.metric.slice(0, 64) : "points",
      trust: offline ? "offline" : "self_reported",
      nextTickAssisted,
      adjusted,
      offline,
      cohort: String(r.cohort || "default"),
      badge: offline ? "offline *" : nextTickAssisted ? "step-assisted" : "self-reported",
      ...(offline ? { offlineMarker: "*" } : {}),
      ...(r.run_id ? { runId: String(r.run_id) } : {}),
      updatedAt: Number(r.updated_at) || 0,
    };
    if (offline) {
      pushBest(offlineMap, row);
      if (nextTickAssisted) pushBest(stepMap, row);
    } else {
      insertClassified(row);
    }
  }

  // 3. Legacy DO `league_scores` (Midway / Pacifism -> `self_reported`).
  if (scope === "pacifism" || midway.has(scope)) {
    const filterDiff = cohort !== "all" && cohort !== "default" && /^(0|[1-9]\d{0,4})$/.test(cohort) ? Number(cohort) : null;
    const legacyRows = filterDiff !== null
      ? query("SELECT id, game, difficulty, score FROM league_scores WHERE game=? AND difficulty=?", scope, filterDiff)
      : cohort === "all" || cohort === "default"
        ? query("SELECT id, game, difficulty, score FROM league_scores WHERE game=?", scope)
        : [];
    if (legacyRows.length) legacyUsed = true;
    for (const r of legacyRows) {
      if (isPoolExcluded(r.game)) continue;
      if (!allowRow(r.id, null)) continue;
      const score = Number(r.score);
      if (!Number.isFinite(score)) continue;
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

  // 4. Legacy DO `wake_rankings` (`wake-rush` best/all -> `self_reported`).
  if (scope === "wake-rush") {
    const filterDiff = cohort !== "all" && cohort !== "default" && /^[0-2]$/.test(cohort) ? Number(cohort) : null;
    const wakeRows = filterDiff !== null
      ? query("SELECT id, difficulty, score, posted FROM wake_rankings WHERE category='best' AND bucket='all' AND difficulty=?", filterDiff)
      : cohort === "all" || cohort === "default"
        ? query("SELECT id, difficulty, score, posted FROM wake_rankings WHERE category='best' AND bucket='all'")
        : [];
    if (wakeRows.length) legacyUsed = true;
    for (const r of wakeRows) {
      if (!allowRow(r.id, null)) continue;
      const score = Number(r.score);
      if (!Number.isFinite(score)) continue;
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
        updatedAt: Number(r.posted) || 0,
      });
    }
  }

  const verifiedRows = finalizeBucket(verifiedMap, limit);
  const selfReportedRows = finalizeBucket(selfMap, limit);
  const stepAssistedRows = finalizeBucket(stepMap, limit);
  const offlineRows = includeOffline ? finalizeBucket(offlineMap, limit) : [];

  enrichIdentity(query, [verifiedRows, selfReportedRows, stepAssistedRows, offlineRows]);

  let rows;
  if (mode === "next_tick" || trustFilter === "step_assisted") {
    rows = stepAssistedRows;
  } else if (trustFilter === "verified_tier") {
    rows = verifiedRows;
  } else if (trustFilter === "verified") {
    rows = assignCompetitionRanks(verifiedRows.filter(r => r.trust === "verified").map(r => ({ ...r })));
  } else if (trustFilter === "audited") {
    rows = assignCompetitionRanks(verifiedRows.filter(r => r.trust === "audited").map(r => ({ ...r })));
  } else if (trustFilter === "self_reported") {
    rows = selfReportedRows;
  } else if (trustFilter === "offline") {
    rows = offlineRows;
  } else {
    // `trust === "all"`: merge strictly ordered by TRUST_ORDER -> score DESC -> updatedAt ASC -> playerId ASC
    // so forged `self_reported` 999999999 can never outrank `verified` 50.
    const combined = [...verifiedRows, ...selfReportedRows, ...stepAssistedRows, ...offlineRows]
      .map(r => ({ ...r }))
      .sort(compareLeaderboardRows)
      .slice(0, limit);
    rows = assignCompetitionRanks(combined, { groupByTrust: true });
  }

  return {
    format: "id.leaderboard/v1",
    scope,
    cohort,
    filter,
    includeOffline,
    trustFilter,
    mode,
    viewer,
    disabled: false,
    sources: { runsPublic: runsPublicUsed, entries: entriesUsed, legacy: legacyUsed },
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
    const { score } = message;
    check(typeof score === "number" && Number.isFinite(score) && score >= 0 && score <= 1e9, "Invalid score.");
    const bodyCohort = message.cohort;
    if (bodyCohort !== undefined) {
      check(typeof bodyCohort === "string" && bodyCohort !== "all" && COHORT_RE.test(bodyCohort), "Invalid cohort.");
    }
    if (opts.cohortProvided && bodyCohort !== undefined) {
      check(opts.cohort === bodyCohort, "Cohort mismatch.");
    }
    const cohort = bodyCohort ?? (opts.cohortProvided ? opts.cohort : "default");
    check(cohort !== "all", "Cannot post to wildcard cohort.");
    let metric = "points";
    if (message.metric !== undefined) {
      metric = validText(message.metric, 64);
      check(metric, "Invalid metric.");
    }
    const offline = message.offline ?? false;
    const nextTickAssisted = message.nextTickAssisted ?? false;
    const adjusted = message.adjusted ?? false;
    check(typeof offline === "boolean" && typeof nextTickAssisted === "boolean" && typeof adjusted === "boolean",
      "Invalid score flags.");
    let runId = null;
    if (message.runId !== undefined) {
      check(typeof message.runId === "string" && RUN_ID_RE.test(message.runId), "Invalid runId.");
      runId = message.runId;
      if (await d1TableExists(env?.GRAPH, "runs_public")) {
        const rows = await d1All(env.GRAPH, "SELECT owner, app_id FROM runs_public WHERE run_id=?", runId);
        check(rows.length > 0, "Unknown runId.", 404);
        check(rows[0].owner === viewer, "Run belongs to another player.", 403);
        check(rows[0].app_id === opts.scope, "Run belongs to a different app.", 400);
      }
    }
    const trust = offline ? "offline" : "self_reported";
    storage.transactionSync(() => {
      check(query("SELECT 1 FROM league_players WHERE id=?", viewer).length,
        "Publish your profile before posting a score.", 409);
      query(
        `INSERT INTO league_entries(id, scope, cohort, score, metric, trust, next_tick_assisted, adjusted, offline, run_id, updated_at)
         VALUES(?,?,?,?,?,?,?,?,?,?,?)
         ON CONFLICT(id, scope, cohort, trust, next_tick_assisted, adjusted, offline)
         DO UPDATE SET score=excluded.score, metric=excluded.metric, run_id=excluded.run_id, updated_at=excluded.updated_at
         WHERE excluded.score > league_entries.score`,
        viewer,
        opts.scope,
        cohort,
        score,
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
        const name = validText(message.name, 24);
        check(name, "Use a display name of 1–24 characters.");
        check(LEGACY_AVATARS.has(message.avatar) || validPortrait(message.avatar), "Select a player avatar.");
        query(`INSERT INTO league_players VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET
          name=excluded.name, avatar=excluded.avatar`, viewer, name, message.avatar);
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
      const opts = parseGeneralizedParams(params);
      if (opts.filter === "friends" || opts.filter === "mine") {
        check(viewer, "Sign in to see this leaderboard.", 401);
      }
      const query = database(storage);
      checkPageAccess(query, opts.scope, opts.filter, viewer);
      if (write) {
        check(request.headers.get("origin") === origin, "Same-origin posting required.", 403);
        check(viewer, "Sign in at Launchpad first.", 401);
        check(admit(viewer), "Too many updates. Try again in a minute.", 429);
        const message = await command(request, GENERALIZED_BODY_LIMIT);
        await applyGeneralizedPost(storage, query, env, viewer, opts, message);
      }
      return Response.json(await generalizedStandings(query, env, viewer, opts), { headers });
    }

    // Strict legacy mode (`?game=...` without `?scope=`).
    const game = params.get("game"), level = params.get("difficulty"), filter = params.get("following");
    const wake = game === "wake-rush" ? wakeBoard(params, check) : null;
    if (!wake) check([...params.keys()].every(k => ["game", "difficulty", "following"].includes(k) && params.getAll(k).length === 1),
      "Unexpected league parameters.");
    check(wake || game === "pacifism" || midway.has(game), "Select a Midway game.");
    const validBoard = wake ? true : game === "pacifism" ? /^2[1-8]$/.test(level ?? "") :
      level === "2" || (midway.get(game).playhouse && ["1", "3"].includes(level));
    check(validBoard, "Select a league board.");
    check(filter == null || filter === "1" || filter === "0", "Invalid following filter.");
    const difficulty = Number(level);
    if (filter === "1") check(viewer, "Sign in to see followed players.", 401);
    if (write) {
      check(request.headers.get("origin") === origin, "Same-origin posting required.", 403);
      check(viewer, "Sign in at Launchpad first.", 401);
      check(admit(viewer), "Too many updates. Try again in a minute.", 429);
      const message = await command(request, LEGACY_BODY_LIMIT);
      const query = database(storage);
      if (wake) check(["profile", "withdraw", "result"].includes(message.action), "Select a Wake Rush action.");
      storage.transactionSync(() => wake && message.action === "result"
        ? submitWake(query, viewer, wake, message, check) : update(query, viewer, game, difficulty, message));
    }
    if (wake) return Response.json(wakeStandings(database(storage), viewer, wake), { headers });
    return Response.json(standings(database(storage), viewer, game, difficulty, filter === "1"), { headers });
  } catch (error) {
    if (error instanceof LeagueError) return Response.json({ error: error.message }, { status: error.status, headers });
    console.error("League request failed", error.name);
    return Response.json({ error: "Rankings temporarily unavailable." }, { status: 503, headers });
  }
}
