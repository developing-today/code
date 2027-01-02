// Universal fail-closed score & metric extractor for manifest-verified Roc apps
// (`verificationTier: "verified_roc"`). Zero `node:*` imports so it bundles cleanly
// for both Node and Cloudflare `workerd`.
import rocValidatorsManifest from "./roc-validators-manifest.json" with { type: "json" };

export const ROC_VALIDATORS_MANIFEST_SCHEMA = "id.roc-validators-manifest/v1";

const FORBIDDEN_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const DEFAULT_MAX_SCORE = 1_000_000_000;
const MAX_SPLITS_LENGTH = 256;
const MAX_METRIC_STRING_LENGTH = 64;

const NON_TERMINAL_OUTCOMES = new Set([
  "",
  "in_progress",
  "in-progress",
  "inprogress",
  "playing",
  "active",
  "paused",
  "refused",
  "pending",
  "aborted",
  "cancelled",
  "canceled",
  "practice",
  "demo",
  "unstarted",
  "ready",
  "title",
  "menu",
  "running",
  "ongoing",
]);

const DEFAULT_TERMINAL_OUTCOMES = new Set([
  "won",
  "win",
  "lost",
  "loss",
  "draw",
  "tie",
  "solved",
  "completed",
  "complete",
  "finished",
  "game_over",
  "cleared",
  "failed",
  "retired",
  "forfeited",
  "escaped",
  "bust",
  "defeated",
  "ew_wins",
  "ns_wins",
  "black_wins",
  "red_wins",
  "white_wins",
  "blue_wins",
  "o_wins",
  "x_wins",
  "attackers_wins",
  "defenders_wins",
]);

const METRIC_NORMALIZATION = Object.freeze({
  best_lap_ms: "bestLapMs",
  time_ms: "timeMs",
  total_time_ms: "timeMs",
  completion_pct: "completionPct",
  level_reached: "levelReached",
  levels_completed: "levelsCompleted",
});

function isPlainObject(value) {
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  const proto = Object.getPrototypeOf(value);
  return proto === Object.prototype || proto === null;
}

function hasForbiddenKeys(obj) {
  if (!isPlainObject(obj)) return false;
  for (const key of Object.getOwnPropertyNames(obj)) {
    if (FORBIDDEN_KEYS.has(key)) return true;
  }
  return false;
}

function ownProp(obj, key) {
  return isPlainObject(obj) && Object.hasOwn(obj, key) ? obj[key] : undefined;
}

function buildManifestIndex(raw) {
  const appsMap = Object.create(null);
  const scoringIds = [];
  if (raw && typeof raw === "object") {
    const source = raw.apps && typeof raw.apps === "object" && !Array.isArray(raw.apps)
      ? raw.apps
      : Array.isArray(raw.apps)
        ? Object.fromEntries(raw.apps.filter((e) => e && typeof (e.appId || e.id) === "string").map((e) => [e.appId || e.id, e]))
        : null;
    if (source) {
      for (const key of Object.keys(source)) {
        if (FORBIDDEN_KEYS.has(key)) continue;
        const val = source[key];
        if (!val || typeof val !== "object") continue;
        const appId = typeof val.appId === "string" && val.appId.length > 0 ? val.appId : key;
        const frozenEntry = Object.freeze({
          ...val,
          appId,
          scoring: val.scoring === true,
          terminalOutcomes: Object.freeze(
            Array.isArray(val.terminalOutcomes)
              ? val.terminalOutcomes.filter((o) => typeof o === "string" && o.trim().length > 0)
              : [],
          ),
          richMetrics: Object.freeze(
            Array.isArray(val.richMetrics)
              ? val.richMetrics.filter((m) => typeof m === "string" && m.trim().length > 0)
              : [],
          ),
        });
        appsMap[appId] = frozenEntry;
        if (frozenEntry.scoring) scoringIds.push(appId);
      }
    }
  }
  scoringIds.sort();
  return Object.freeze({
    schema: typeof raw?.schema === "string" ? raw.schema : ROC_VALIDATORS_MANIFEST_SCHEMA,
    summary: Object.freeze({ ...(raw?.summary && typeof raw.summary === "object" ? raw.summary : {}) }),
    apps: Object.freeze(appsMap),
    scoringAppIds: Object.freeze(scoringIds),
  });
}

const MANIFEST_INDEX = buildManifestIndex(rocValidatorsManifest);

export function loadRocValidatorsManifest() {
  return MANIFEST_INDEX;
}

export function getRocValidatorManifestEntry(appId) {
  if (typeof appId !== "string" || appId.length === 0 || appId.length > 128 || FORBIDDEN_KEYS.has(appId)) {
    return null;
  }
  return Object.hasOwn(MANIFEST_INDEX.apps, appId) ? MANIFEST_INDEX.apps[appId] : null;
}

export function isManifestScoringRocApp(appId) {
  return getRocValidatorManifestEntry(appId)?.scoring === true;
}

export function listManifestScoringRocApps() {
  return MANIFEST_INDEX.scoringAppIds;
}

export function normalizeRocSortDirection(direction) {
  if (typeof direction !== "string") return "desc";
  const norm = direction.trim().toLowerCase();
  if (norm === "asc" || norm === "lower_is_better" || norm === "lower-is-better") {
    return "asc";
  }
  return "desc";
}

export function normalizeRocMetricName(metric) {
  if (typeof metric !== "string" || !metric.trim()) return "score";
  const trimmed = metric.trim();
  return Object.hasOwn(METRIC_NORMALIZATION, trimmed) ? METRIC_NORMALIZATION[trimmed] : trimmed;
}

function readFiniteNonNegInt(...candidates) {
  for (const value of candidates) {
    if (typeof value === "number" && Number.isSafeInteger(value) && value >= 0 && value <= 1_000_000_000) {
      return value;
    }
  }
  return undefined;
}

function readFiniteNumber(min, max, ...candidates) {
  for (const value of candidates) {
    if (typeof value === "number" && Number.isFinite(value) && value >= min && value <= max) {
      return value;
    }
  }
  return undefined;
}

function parseSplitsMsCandidates(...candidates) {
  let firstValid = undefined;
  for (const value of candidates) {
    if (value === undefined || value === null) continue;
    if (!Array.isArray(value) || value.length === 0 || value.length > MAX_SPLITS_LENGTH) {
      return { ok: false, reason: "invalid_splits_ms" };
    }
    const clean = new Array(value.length);
    for (let i = 0; i < value.length; i++) {
      const n = value[i];
      if (!Object.hasOwn(value, i) || typeof n !== "number" || !Number.isFinite(n) || n <= 0 || n > 86_400_000) {
        return { ok: false, reason: "invalid_splits_ms" };
      }
      clean[i] = n;
    }
    if (firstValid === undefined) {
      firstValid = clean;
    }
  }
  return { ok: true, value: firstValid };
}

function fail(reason) {
  return { ok: false, reason };
}

function checkZeroCounter(value, reason) {
  if (value === undefined || value === null) return null;
  if (typeof value !== "number" || !Number.isFinite(value) || value !== 0) {
    return reason;
  }
  return null;
}

/**
 * Fail-closed extraction of verified score and structured metrics from a
 * deterministically replayed `roc-web-wasm` transcript's terminal `records`.
 */
export function extractVerifiedRocScore(appId, records, replay, header = null, manifestEntry = undefined) {
  if (typeof appId !== "string" || appId.trim().length === 0 || appId.length > 128 || FORBIDDEN_KEYS.has(appId)) {
    return fail("invalid_app_id");
  }

  const entry = manifestEntry !== undefined ? manifestEntry : getRocValidatorManifestEntry(appId);
  if (!entry || typeof entry !== "object" || entry.scoring !== true) {
    return fail("app_not_scoring_in_manifest");
  }
  if (typeof entry.appId === "string" && entry.appId.length > 0 && entry.appId !== appId) {
    return fail("manifest_app_id_mismatch");
  }

  if (header !== null && header !== undefined) {
    if (!isPlainObject(header) || hasForbiddenKeys(header)) {
      return fail("invalid_header");
    }
    if (header.appId !== undefined && header.appId !== appId) {
      return fail("header_app_id_mismatch");
    }
  }

  if (!isPlainObject(replay) || hasForbiddenKeys(replay)) {
    return fail("invalid_replay");
  }
  if (replay.ok === false) return fail("replay_failed");
  if (replay.verified === false) return fail("replay_unverified");
  if (replay.ended === false) return fail("replay_not_ended");
  if (replay.nextTickAssisted === true) return fail("next_tick_assisted");
  if (replay.settingsChanged === true) return fail("settings_changed");
  if (replay.restarted === true) return fail("restarted");

  if (!isPlainObject(records) || hasForbiddenKeys(records)) {
    return fail("invalid_records");
  }

  const debtErr =
    checkZeroCounter(ownProp(records, "debt"), "nonzero_debt") ??
    checkZeroCounter(ownProp(records, "hint_debt"), "nonzero_hint_debt");
  if (debtErr) return fail(debtErr);

  if (ownProp(records, "next_tick_assisted") === true) return fail("next_tick_assisted");
  if (ownProp(records, "adjusted") === true) return fail("settings_changed");
  if (ownProp(records, "paused") === true) return fail("run_paused");

  const appResult = ownProp(records, "app_result");
  if (!isPlainObject(appResult) || hasForbiddenKeys(appResult)) {
    return fail("missing_app_result");
  }

  if (ownProp(appResult, "app_id") !== appId) {
    return fail("app_id_mismatch");
  }

  const eligibleFlag = ownProp(appResult, "leaderboard_eligible");
  if (eligibleFlag === false) {
    return fail("leaderboard_ineligible");
  }
  if (eligibleFlag !== undefined && typeof eligibleFlag !== "boolean") {
    return fail("invalid_leaderboard_eligible");
  }

  const appResultDebtErr =
    checkZeroCounter(ownProp(appResult, "debt"), "nonzero_debt") ??
    checkZeroCounter(ownProp(appResult, "hint_debt"), "nonzero_hint_debt");
  if (appResultDebtErr) return fail(appResultDebtErr);

  const rawOutcome = ownProp(appResult, "outcome");
  if (typeof rawOutcome !== "string" || rawOutcome.trim().length === 0 || rawOutcome.length > MAX_METRIC_STRING_LENGTH) {
    return fail("missing_outcome");
  }
  const normOutcome = rawOutcome.trim().toLowerCase();
  if (NON_TERMINAL_OUTCOMES.has(normOutcome)) {
    return fail("non_terminal_outcome");
  }

  const allowedOutcomes = Array.isArray(entry.terminalOutcomes) && entry.terminalOutcomes.length > 0
    ? new Set(entry.terminalOutcomes.filter((o) => typeof o === "string").map((o) => o.trim().toLowerCase()))
    : DEFAULT_TERMINAL_OUTCOMES;
  if (!allowedOutcomes.has(normOutcome)) {
    return fail("non_terminal_outcome");
  }

  const sortDirection = normalizeRocSortDirection(entry.direction ?? entry.sortDirection);
  const rawMetric = typeof entry.metric === "string" && entry.metric.trim() ? entry.metric.trim() : "score";
  const metric = normalizeRocMetricName(rawMetric);
  const maxScore =
    typeof entry.maxScore === "number" && Number.isFinite(entry.maxScore) && entry.maxScore > 0
      ? entry.maxScore
      : DEFAULT_MAX_SCORE;

  let rawScore;
  if (Object.hasOwn(appResult, "score") && appResult.score !== undefined && appResult.score !== null) {
    rawScore = appResult.score;
  } else if (rawMetric === "best_lap_ms" || metric === "bestLapMs") {
    rawScore = ownProp(appResult, "bestLapMs") ?? ownProp(appResult, "best_lap_ms");
  } else if (Object.hasOwn(records, "score") && records.score !== undefined && records.score !== null) {
    rawScore = records.score;
  } else {
    return fail("missing_score");
  }

  if (typeof rawScore !== "number" || !Number.isFinite(rawScore)) {
    return fail("non_finite_score");
  }
  if (rawScore < 0 || rawScore > maxScore) {
    return fail("score_out_of_bounds");
  }
  if (sortDirection === "asc" && (metric === "bestLapMs" || metric === "timeMs") && rawScore <= 0) {
    return fail("non_positive_time_score");
  }

  const metrics = { outcome: normOutcome };
  const level = readFiniteNonNegInt(
    ownProp(appResult, "level"),
    ownProp(records, "level"),
    ownProp(appResult, "wave"),
    ownProp(records, "wave"),
  );
  if (level !== undefined) metrics.level = level;

  const wins = readFiniteNonNegInt(ownProp(appResult, "wins"), ownProp(records, "wins"));
  if (wins !== undefined) metrics.wins = wins;

  const losses = readFiniteNonNegInt(ownProp(appResult, "losses"), ownProp(records, "losses"));
  if (losses !== undefined) metrics.losses = losses;

  const draws = readFiniteNonNegInt(ownProp(appResult, "draws"), ownProp(records, "draws"));
  if (draws !== undefined) metrics.draws = draws;

  const laps = readFiniteNonNegInt(ownProp(appResult, "laps"), ownProp(records, "laps"));
  if (laps !== undefined) metrics.laps = laps;

  const bestLapMs = readFiniteNumber(
    0.001,
    86_400_000,
    ownProp(appResult, "bestLapMs"),
    ownProp(appResult, "best_lap_ms"),
    ownProp(records, "bestLapMs"),
    ownProp(records, "best_lap_ms"),
  );
  if (bestLapMs !== undefined) metrics.bestLapMs = bestLapMs;

  const splitsRes = parseSplitsMsCandidates(
    ownProp(appResult, "splitsMs"),
    ownProp(appResult, "splits_ms"),
    ownProp(records, "splitsMs"),
    ownProp(records, "splits_ms"),
  );
  if (!splitsRes.ok) return fail(splitsRes.reason);
  if (splitsRes.value !== undefined) metrics.splitsMs = splitsRes.value;

  const totalTimeMs = readFiniteNumber(
    0,
    86_400_000,
    ownProp(appResult, "totalTimeMs"),
    ownProp(appResult, "total_time_ms"),
    ownProp(records, "totalTimeMs"),
    ownProp(records, "total_time_ms"),
  );
  if (totalTimeMs !== undefined) metrics.totalTimeMs = totalTimeMs;

  const moves = readFiniteNonNegInt(
    ownProp(appResult, "moves"),
    ownProp(records, "moves"),
    ownProp(appResult, "turns"),
    ownProp(records, "turns"),
  );
  if (moves !== undefined) metrics.moves = moves;

  const ticks = readFiniteNonNegInt(
    ownProp(appResult, "ticks"),
    ownProp(records, "ticks"),
    ownProp(replay, "ticks"),
  );
  if (ticks !== undefined) metrics.ticks = ticks;

  const kills = readFiniteNonNegInt(ownProp(appResult, "kills"), ownProp(records, "kills"));
  if (kills !== undefined) metrics.kills = kills;

  const deaths = readFiniteNonNegInt(ownProp(appResult, "deaths"), ownProp(records, "deaths"));
  if (deaths !== undefined) metrics.deaths = deaths;

  const assists = readFiniteNonNegInt(ownProp(appResult, "assists"), ownProp(records, "assists"));
  if (assists !== undefined) metrics.assists = assists;

  const opponentElo = readFiniteNumber(
    0,
    10_000,
    ownProp(appResult, "opponentElo"),
    ownProp(appResult, "opponent_elo"),
    ownProp(records, "opponentElo"),
    ownProp(records, "opponent_elo"),
  );
  if (opponentElo !== undefined) metrics.opponentElo = opponentElo;

  const eloDelta = readFiniteNumber(
    -10_000,
    10_000,
    ownProp(appResult, "eloDelta"),
    ownProp(appResult, "elo_delta"),
    ownProp(records, "eloDelta"),
    ownProp(records, "elo_delta"),
  );
  if (eloDelta !== undefined) metrics.eloDelta = eloDelta;

  const rawGrade = ownProp(appResult, "grade") ?? ownProp(records, "grade");
  if (typeof rawGrade === "string" && rawGrade.trim().length > 0 && rawGrade.length <= 16) {
    metrics.grade = rawGrade.trim();
  }

  return {
    ok: true,
    appId,
    score: rawScore,
    metric,
    sortDirection,
    outcome: normOutcome,
    resultKind: typeof entry.resultKind === "string" && entry.resultKind ? entry.resultKind : "score",
    metrics,
  };
}
