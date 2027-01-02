// Declarative multi-board, multi-metric, and 5-tier verification registry (`id.board-spec/v1`).
// Pure standalone ESM with zero imports: safe on Node, Cloudflare Workers (`workerd`),
// and direct browser staging without bundler or relative-path dependencies.

export const BOARD_SPEC_SCHEMA = "id.board-spec/v1";
export const DEFAULT_BOARD_ID = "main";
export const MAX_SCORE_VALUE = 1e9;
export const DEFAULT_ELO_RATING = 1200;
export const DEFAULT_ELO_K_FACTOR = 32;
export const MIN_ELO_RATING = 100;
export const MAX_ELO_RATING = 4000;
export const MAX_BOARD_ID_LENGTH = 64;

export const BOARD_ID_RE = /^[a-z0-9][a-z0-9_-]{0,31}(?::[a-z0-9][a-z0-9_.-]{0,31}){0,5}$/;
const METRIC_KEY_RE = /^[a-zA-Z][a-zA-Z0-9_]{0,31}$/;
const INVALID_TEXT_RE = /[\p{Cc}\p{Cs}\p{Cf}\p{Bidi_Control}\p{Zl}\p{Zp}\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u2800\u3164\uffa0]/u;
const HTML_ANGLE_RE = /[<>]/;

const DANGEROUS_KEYS = new Set([
  "__proto__",
  "constructor",
  "prototype",
  "tostring",
  "valueof",
  "hasownproperty",
]);

// Canonical backroom Pool exclusion (parity with `src/pool-id.mjs`).
const POOL_EXCLUDED_IDS = Object.freeze([
  "pool",
  "super-backroom-pool",
  "backroom-pool",
  "super-pool",
  "pool-table",
  "backroom-pool-table",
  "super-pool-table",
  "super-backroom-pool-table",
]);
const POOL_IDS = new Set(POOL_EXCLUDED_IDS);
const POOL_IDS_FLAT = new Set(POOL_EXCLUDED_IDS.map((id) => id.replace(/-/g, "")));
const POOL_FAST_STRIP_RE = /[\u0000-\u001f\u007f-\u009f\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u200b-\u200f\u202a-\u202e\u2060-\u2069\u2800\u3164\ufeff\uffa0]+/g;
const POOL_STRIP_RE = /[\p{M}\p{Cc}\p{Cf}\u00ad\u061c\u115f\u1160\u17b4\u17b5\u2800\u3164\uffa0]+/gu;
const POOL_SEP_RE = /[\s_./\\:\-+\p{Pd}\u2043\u2212\u3002\uff61]+/gu;
const MAX_PERCENT_DECODE_ROUNDS = 16;

export const VERIFICATION_TIERS = Object.freeze([
  "verified_roc",
  "verified_replay",
  "verified_ram_watch",
  "verified_host_abi",
  "self_reported",
]);

export const DEFAULT_VERIFIED_TIERS = Object.freeze([
  "verified_roc",
  "verified_replay",
  "verified_ram_watch",
  "verified_host_abi",
]);

const VERIFICATION_TIER_SET = new Set(VERIFICATION_TIERS);
const DEFAULT_VERIFIED_TIER_SET = new Set(DEFAULT_VERIFIED_TIERS);

export const VERIFICATION_TIER_RANK = Object.freeze(
  Object.assign(Object.create(null), {
    verified_roc: 0,
    verified_replay: 1,
    verified_ram_watch: 2,
    verified_host_abi: 3,
    self_reported: 4,
  }),
);

export const BOARD_CATEGORIES = Object.freeze([
  "score",
  "time_trial",
  "level_progress",
  "completion",
  "match_competitive",
  "custom",
]);
const BOARD_CATEGORY_SET = new Set(BOARD_CATEGORIES);

export const SORT_DIRECTIONS = Object.freeze(["desc", "asc"]);
const SORT_DIRECTION_SET = new Set(SORT_DIRECTIONS);

export const METRIC_UNITS = Object.freeze([
  "points",
  "ms",
  "frames",
  "level",
  "pct",
  "elo",
  "kda",
  "wins",
  "moves",
  "count",
  "speed",
  "ratio",
]);
const METRIC_UNIT_SET = new Set(METRIC_UNITS);
const METRIC_FIELD_TYPES = new Set(["number", "integer", "boolean", "string", "number_array"]);

export const KNOWN_VM_SYSTEM_IDS = Object.freeze([
  "wasm4",
  "chip8",
  "superchip",
  "xochip",
  "tic80",
  "uxn",
  "zmachine",
  "glulx",
  "pico8",
  "microw8",
  "pyxel",
  "vircon32",
  "liko12",
  "zzt",
  "makecode-arcade",
  "lowres-nx",
  "nes",
  "gb",
  "gbc",
  "gba",
  "dos",
  "snes",
  "genesis",
  "psx",
  "n64",
]);
const KNOWN_VM_SYSTEM_SET = new Set(KNOWN_VM_SYSTEM_IDS);

function deepFreeze(root) {
  if (root === null || (typeof root !== "object" && typeof root !== "function")) return root;
  const seen = new Set();
  const stack = [root];
  while (stack.length > 0) {
    const cur = stack.pop();
    if (cur === null || (typeof cur !== "object" && typeof cur !== "function") || seen.has(cur)) continue;
    seen.add(cur);
    if (cur instanceof Map) {
      for (const [k, v] of cur.entries()) {
        if (k && typeof k === "object") stack.push(k);
        if (v && typeof v === "object") stack.push(v);
      }
    } else if (cur instanceof Set) {
      for (const v of cur.values()) {
        if (v && typeof v === "object") stack.push(v);
      }
    } else {
      for (const key of Object.keys(cur)) {
        const val = cur[key];
        if (val && typeof val === "object") stack.push(val);
      }
    }
    Object.freeze(cur);
  }
  return root;
}

function isDangerousKey(key) {
  return typeof key !== "string" || DANGEROUS_KEYS.has(key.toLowerCase());
}

function isPlainRecord(value) {
  if (value === null || typeof value !== "object" || Array.isArray(value)) return false;
  const proto = Object.getPrototypeOf(value);
  return proto === Object.prototype || proto === null;
}

function isSafeLabel(value, maxLen = 80) {
  if (typeof value !== "string") return false;
  const trimmed = value.trim();
  if (!trimmed || trimmed.length > maxLen) return false;
  if (INVALID_TEXT_RE.test(trimmed) || HTML_ANGLE_RE.test(trimmed)) return false;
  return /\S/u.test(trimmed);
}

function snapshotPlainValue(input, maxDepth = 6, maxNodes = 256) {
  let nodes = 0;
  const active = new Set();

  function clone(val, depth) {
    if (val === null || typeof val === "boolean" || typeof val === "string") return val;
    if (typeof val === "number") return val;
    if (typeof val === "undefined") return undefined;
    if (typeof val === "symbol" || typeof val === "function" || typeof val === "bigint") {
      throw new TypeError("Unsupported value type in board specification.");
    }
    if (ArrayBuffer.isView(val) || val instanceof ArrayBuffer) {
      throw new TypeError("Binary views are not allowed in board specification.");
    }
    if (depth > maxDepth) throw new RangeError("Exceeded maximum nesting depth.");
    if (++nodes > maxNodes) throw new RangeError("Exceeded maximum object size.");
    if (active.has(val)) throw new TypeError("Circular reference detected.");
    active.add(val);
    try {
      if (Array.isArray(val)) {
        if (Object.getPrototypeOf(val) !== Array.prototype) {
          throw new TypeError("Array subclasses are not allowed.");
        }
        if (Object.getOwnPropertySymbols(val).length > 0) {
          throw new TypeError("Symbol keys are not allowed.");
        }
        const len = val.length;
        if (len > 128) throw new RangeError("Array exceeds maximum allowed length.");
        const ownKeys = Object.getOwnPropertyNames(val);
        for (let i = 0; i < ownKeys.length; i++) {
          const k = ownKeys[i];
          if (k === "length") continue;
          if (isDangerousKey(k)) {
            throw new TypeError(`Forbidden key "${k}".`);
          }
          const desc = Object.getOwnPropertyDescriptor(val, k);
          if (desc && (typeof desc.get === "function" || typeof desc.set === "function")) {
            throw new TypeError(`Accessor property "${k}" is not allowed.`);
          }
        }
        const out = [];
        for (let i = 0; i < len; i++) {
          const desc = Object.getOwnPropertyDescriptor(val, i);
          if (!desc) {
            out.push(undefined);
            continue;
          }
          if (typeof desc.get === "function" || typeof desc.set === "function") {
            throw new TypeError(`Accessor element [${i}] is not allowed.`);
          }
          out.push(clone(desc.value, depth + 1));
        }
        return out;
      }
      if (!isPlainRecord(val)) {
        throw new TypeError("Expected plain object.");
      }
      const keys = Object.getOwnPropertyNames(val);
      if (Object.getOwnPropertySymbols(val).length > 0) {
        throw new TypeError("Symbol keys are not allowed.");
      }
      const out = Object.create(null);
      for (let i = 0; i < keys.length; i++) {
        const k = keys[i];
        if (isDangerousKey(k)) {
          throw new TypeError(`Forbidden key "${k}".`);
        }
        const desc = Object.getOwnPropertyDescriptor(val, k);
        if (!desc) continue;
        if (typeof desc.get === "function" || typeof desc.set === "function") {
          throw new TypeError(`Accessor property "${k}" is not allowed.`);
        }
        out[k] = clone(desc.value, depth + 1);
      }
      return out;
    } finally {
      active.delete(val);
    }
  }

  return clone(input, 0);
}

function stripInvisible(text) {
  return text.replace(POOL_FAST_STRIP_RE, "").replace(POOL_STRIP_RE, "");
}

function normalizePoolTokenText(text) {
  return stripInvisible(stripInvisible(text.normalize("NFD")).normalize("NFKC"))
    .trim()
    .toLowerCase()
    .replace(POOL_SEP_RE, "-")
    .replace(/^-+|-+$/g, "");
}

function matchesPoolToken(norm) {
  return POOL_IDS.has(norm) || POOL_IDS_FLAT.has(norm.replace(/-/g, ""));
}

export function isPoolExcludedScope(scope, opts = { failClosedPercent: true }) {
  if (typeof scope !== "string") return false;
  const failClosedPercent = opts?.failClosedPercent !== false;
  if (typeof scope.isWellFormed === "function" && !scope.isWellFormed()) return true;
  let text = stripInvisible(scope);
  for (let i = 0; i < MAX_PERCENT_DECODE_ROUNDS && text.includes("%"); i++) {
    try {
      const decoded = decodeURIComponent(text);
      if (decoded === text) break;
      text = stripInvisible(decoded);
    } catch {
      break;
    }
  }
  if (failClosedPercent && text.includes("%")) return true;
  const fullNorm = normalizePoolTokenText(text.replace(POOL_SEP_RE, "-").replace(/^-+|-+$/g, ""));
  if (matchesPoolToken(fullNorm)) return true;
  const canonical = stripInvisible(stripInvisible(text.normalize("NFD")).normalize("NFKC"));
  if (/[/:\\]/.test(canonical)) {
    const parts = canonical.split(/[/:\\]+/).filter(Boolean);
    for (const seg of parts) {
      if (matchesPoolToken(normalizePoolTokenText(seg))) return true;
    }
    if (parts.length >= 2) {
      if (matchesPoolToken(normalizePoolTokenText(parts[parts.length - 1]))) return true;
      if (matchesPoolToken(normalizePoolTokenText(parts.slice(1).join("-")))) return true;
    }
  }
  return false;
}

export const MAX_APP_SCOPE_LENGTH = 80;
const FLAT_APP_SCOPE_RE = /^[a-z0-9][a-z0-9_-]{0,79}$/;
const VM_CART_SLUG_RE = /^[a-z0-9][a-z0-9_-]{0,63}$/;

export function isValidAppScope(scope) {
  if (typeof scope !== "string" || !scope || scope.length > MAX_APP_SCOPE_LENGTH) return false;
  if (FLAT_APP_SCOPE_RE.test(scope)) return true;
  const slash = scope.indexOf("/");
  if (slash <= 0 || scope.indexOf("/", slash + 1) !== -1) return false;
  const sysPrefix = scope.slice(0, slash);
  const slug = scope.slice(slash + 1);
  return KNOWN_VM_SYSTEM_SET.has(sysPrefix) && VM_CART_SLUG_RE.test(slug);
}

export function isValidBoardId(boardId) {
  if (typeof boardId !== "string") return false;
  if (!boardId || boardId.length > MAX_BOARD_ID_LENGTH) return false;
  if (boardId === "." || boardId === ".." || boardId.includes("..")) return false;
  if (!BOARD_ID_RE.test(boardId)) return false;
  const segments = boardId.split(":");
  for (let i = 0; i < segments.length; i++) {
    if (isDangerousKey(segments[i])) return false;
  }
  return true;
}

export function isVerifiedTier(tier) {
  return typeof tier === "string" && DEFAULT_VERIFIED_TIER_SET.has(tier);
}

function mapTierToken(val, isVm = false) {
  if (typeof val !== "string") return null;
  const v = val.trim().toLowerCase();
  if (!v || isDangerousKey(v)) return null;
  if (VERIFICATION_TIER_SET.has(v)) return v;
  if (v === "audited") return "verified_roc";
  if (v === "verified") return isVm ? "verified_replay" : "verified_roc";
  if (v === "self_reported" || v === "offline") return "self_reported";
  return null;
}

export function normalizeVerificationTier(tier, legacyTrust = null, opts = null) {
  const isVm = Boolean(opts?.isVm);
  return mapTierToken(tier, isVm) ?? mapTierToken(legacyTrust, isVm) ?? "self_reported";
}

export function verificationTierRank(tier) {
  return typeof tier === "string" && Object.hasOwn(VERIFICATION_TIER_RANK, tier)
    ? VERIFICATION_TIER_RANK[tier]
    : 99;
}

export function verificationTierToLegacyTrust(tier, { live = false, offline = false } = {}) {
  if (tier === "verified_roc") return live ? "audited" : "verified";
  if (tier === "verified_replay" || tier === "verified_ram_watch" || tier === "verified_host_abi") {
    return "verified";
  }
  return offline ? "offline" : "self_reported";
}

function makeMetricsSchema(fields) {
  const out = Object.create(null);
  for (const [key, def] of Object.entries(fields)) {
    out[key] = { ...def };
  }
  return out;
}

const SCORE_METRICS_SCHEMA = makeMetricsSchema({
  score: { type: "number", unit: "points", min: 0, max: MAX_SCORE_VALUE, precision: 0, direction: "desc", label: "Score" },
  level: { type: "integer", unit: "level", min: 0, max: 10000, direction: "desc", label: "Level" },
  stage: { type: "integer", unit: "level", min: 0, max: 10000, direction: "desc", label: "Stage" },
  wave: { type: "integer", unit: "count", min: 0, max: 10000, direction: "desc", label: "Wave" },
  lives: { type: "integer", unit: "count", min: 0, max: 999, direction: "desc", label: "Lives" },
  combo: { type: "integer", unit: "count", min: 0, max: 1e6, direction: "desc", label: "Best Combo" },
  timeMs: { type: "number", unit: "ms", min: 0, max: 86400000, precision: 0, direction: "asc", label: "Time" },
  frames: { type: "integer", unit: "frames", min: 0, max: 1e8, direction: "asc", label: "Frames" },
  coins: { type: "integer", unit: "count", min: 0, max: MAX_SCORE_VALUE, direction: "desc", label: "Coins" },
  levelReached: { type: "integer", unit: "level", min: 0, max: 10000, direction: "desc", label: "Level Reached" },
  levelsCompleted: { type: "integer", unit: "count", min: 0, max: 10000, direction: "desc", label: "Levels Completed" },
  deaths: { type: "integer", unit: "count", min: 0, max: 1e6, direction: "asc", label: "Deaths" },
  moves: { type: "integer", unit: "moves", min: 0, max: 1e7, direction: "asc", label: "Moves" },
  kills: { type: "integer", unit: "count", min: 0, max: 1e8, direction: "desc", label: "Kills" },
  assists: { type: "integer", unit: "count", min: 0, max: 1e8, direction: "desc", label: "Assists" },
  kda: { type: "number", unit: "kda", min: 0, max: 1e6, precision: 2, direction: "desc", label: "KDA" },
});

const TIME_TRIAL_METRICS_SCHEMA = makeMetricsSchema({
  timeMs: { type: "number", unit: "ms", min: 1, max: 86400000, precision: 0, direction: "asc", label: "Race Time" },
  laps: { type: "integer", unit: "count", min: 0, max: 1000, direction: "desc", label: "Laps" },
  bestLapMs: { type: "number", unit: "ms", min: 1, max: 86400000, precision: 0, direction: "asc", label: "Best Lap" },
  splitsMs: { type: "number_array", unit: "ms", min: 0, max: 86400000, maxLength: 64, label: "Splits" },
  topSpeed: { type: "number", unit: "speed", min: 0, max: 1e6, precision: 1, direction: "desc", label: "Top Speed" },
  frames: { type: "integer", unit: "frames", min: 1, max: 1e8, direction: "asc", label: "Frames" },
  deaths: { type: "integer", unit: "count", min: 0, max: 1e6, direction: "asc", label: "Crashes / Deaths" },
  score: { type: "number", unit: "points", min: 0, max: MAX_SCORE_VALUE, precision: 0, direction: "desc", label: "Score" },
});

const LEVEL_PROGRESS_METRICS_SCHEMA = makeMetricsSchema({
  level: { type: "integer", unit: "level", min: 0, max: 10000, direction: "desc", label: "Level" },
  stage: { type: "integer", unit: "level", min: 0, max: 10000, direction: "desc", label: "Stage" },
  levelReached: { type: "integer", unit: "level", min: 0, max: 10000, direction: "desc", label: "Level Reached" },
  levelsCompleted: { type: "integer", unit: "count", min: 0, max: 10000, direction: "desc", label: "Levels Completed" },
  completionPct: { type: "number", unit: "pct", min: 0, max: 100, precision: 1, direction: "desc", label: "Completion %" },
  completed: { type: "boolean", label: "Completed" },
  deaths: { type: "integer", unit: "count", min: 0, max: 1e6, direction: "asc", label: "Deaths" },
  coins: { type: "integer", unit: "count", min: 0, max: MAX_SCORE_VALUE, direction: "desc", label: "Coins" },
  timeMs: { type: "number", unit: "ms", min: 0, max: 86400000, precision: 0, direction: "asc", label: "Time" },
  score: { type: "number", unit: "points", min: 0, max: MAX_SCORE_VALUE, precision: 0, direction: "desc", label: "Score" },
});

const COMPLETION_METRICS_SCHEMA = makeMetricsSchema({
  ...LEVEL_PROGRESS_METRICS_SCHEMA,
  moves: { type: "integer", unit: "moves", min: 0, max: 1e7, direction: "asc", label: "Moves" },
  room: { type: "integer", unit: "count", min: 0, max: 65535, label: "Room" },
});

const MATCH_COMPETITIVE_METRICS_SCHEMA = makeMetricsSchema({
  wins: { type: "integer", unit: "wins", min: 0, max: 1e7, direction: "desc", label: "Wins" },
  losses: { type: "integer", unit: "count", min: 0, max: 1e7, direction: "asc", label: "Losses" },
  draws: { type: "integer", unit: "count", min: 0, max: 1e7, direction: "desc", label: "Draws" },
  kills: { type: "integer", unit: "count", min: 0, max: 1e8, direction: "desc", label: "Kills" },
  deaths: { type: "integer", unit: "count", min: 0, max: 1e8, direction: "asc", label: "Deaths" },
  assists: { type: "integer", unit: "count", min: 0, max: 1e8, direction: "desc", label: "Assists" },
  kda: { type: "number", unit: "kda", min: 0, max: 1e6, precision: 2, direction: "desc", label: "KDA" },
  winRate: { type: "number", unit: "ratio", min: 0, max: 1, precision: 4, direction: "desc", label: "Win Rate" },
  elo: { type: "number", unit: "elo", min: 0, max: 10000, precision: 2, direction: "desc", label: "Elo" },
  streak: { type: "integer", unit: "count", min: -1e6, max: 1e6, direction: "desc", label: "Streak" },
  score: { type: "number", unit: "points", min: 0, max: MAX_SCORE_VALUE, precision: 0, direction: "desc", label: "Score" },
});

const ZZT_EXTRA_METRICS_SCHEMA = makeMetricsSchema({
  ...SCORE_METRICS_SCHEMA,
  health: { type: "integer", unit: "count", min: 0, max: 65535, direction: "desc", label: "Health" },
  gems: { type: "integer", unit: "count", min: 0, max: 65535, direction: "desc", label: "Gems" },
  ammo: { type: "integer", unit: "count", min: 0, max: 65535, direction: "desc", label: "Ammo" },
  torches: { type: "integer", unit: "count", min: 0, max: 65535, direction: "desc", label: "Torches" },
});

export const GENRE_PRESETS = deepFreeze(
  Object.assign(Object.create(null), {
    score: {
      category: "score",
      primaryMetric: { key: "score", label: "Score", unit: "points", direction: "desc", min: 0, max: MAX_SCORE_VALUE, precision: 0 },
      direction: "desc",
      tiebreakers: [
        { key: "level", direction: "desc" },
        { key: "timeMs", direction: "asc" },
      ],
      metricsSchema: SCORE_METRICS_SCHEMA,
    },
    time_trial: {
      category: "time_trial",
      primaryMetric: { key: "timeMs", label: "Time", unit: "ms", direction: "asc", min: 1, max: 86400000, precision: 0 },
      direction: "asc",
      tiebreakers: [
        { key: "bestLapMs", direction: "asc" },
        { key: "topSpeed", direction: "desc" },
        { key: "score", direction: "desc" },
      ],
      metricsSchema: TIME_TRIAL_METRICS_SCHEMA,
    },
    level_progress: {
      category: "level_progress",
      primaryMetric: { key: "levelReached", label: "Level Reached", unit: "level", direction: "desc", min: 0, max: 10000, precision: 0 },
      direction: "desc",
      tiebreakers: [
        { key: "levelsCompleted", direction: "desc" },
        { key: "completionPct", direction: "desc" },
        { key: "deaths", direction: "asc" },
        { key: "timeMs", direction: "asc" },
        { key: "score", direction: "desc" },
      ],
      metricsSchema: LEVEL_PROGRESS_METRICS_SCHEMA,
    },
    completion: {
      category: "completion",
      primaryMetric: { key: "completionPct", label: "Completion %", unit: "pct", direction: "desc", min: 0, max: 100, precision: 1 },
      direction: "desc",
      tiebreakers: [
        { key: "completed", direction: "desc" },
        { key: "deaths", direction: "asc" },
        { key: "timeMs", direction: "asc" },
        { key: "score", direction: "desc" },
      ],
      metricsSchema: COMPLETION_METRICS_SCHEMA,
    },
    match_competitive: {
      category: "match_competitive",
      primaryMetric: { key: "elo", label: "Elo Rating", unit: "elo", direction: "desc", min: 0, max: 10000, precision: 0 },
      direction: "desc",
      tiebreakers: [
        { key: "winRate", direction: "desc" },
        { key: "wins", direction: "desc" },
        { key: "kda", direction: "desc" },
        { key: "streak", direction: "desc" },
      ],
      metricsSchema: MATCH_COMPETITIVE_METRICS_SCHEMA,
    },
  }),
);

function buildBoard(boardId, label, presetName, overrides = {}) {
  const preset = GENRE_PRESETS[presetName] ?? GENRE_PRESETS.score;
  const primaryMetric = overrides.primaryMetric
    ? { ...preset.primaryMetric, ...overrides.primaryMetric }
    : { ...preset.primaryMetric };
  const direction = overrides.direction ?? primaryMetric.direction ?? preset.direction;
  primaryMetric.direction = direction;
  const tiebreakers = (overrides.tiebreakers ?? preset.tiebreakers).map((tb) => ({
    key: tb.key,
    direction: tb.direction ?? "desc",
  }));
  const metricsSchema = overrides.metricsSchema
    ? makeMetricsSchema({ ...preset.metricsSchema, ...overrides.metricsSchema })
    : makeMetricsSchema(preset.metricsSchema);
  const spec = {
    schema: BOARD_SPEC_SCHEMA,
    boardId,
    label,
    category: overrides.category ?? preset.category,
    metric: primaryMetric.key,
    primaryMetric,
    direction,
    tiebreakers,
    metricsSchema,
  };
  if (typeof overrides.globalComparable === "boolean") {
    spec.globalComparable = overrides.globalComparable;
  }
  if (typeof overrides.scoreMultiplier === "number" && Number.isFinite(overrides.scoreMultiplier) && overrides.scoreMultiplier > 0) {
    spec.scoreMultiplier = overrides.scoreMultiplier;
  }
  if (overrides.scoringMode === "faster_on_hard" || overrides.scoringMode === "multiplier") {
    spec.scoringMode = overrides.scoringMode;
  }
  return spec;
}

function makeRangeLevels(count, labelPrefix, presetName, overrides = {}) {
  const out = [];
  for (let i = 1; i <= count; i++) {
    out.push(buildBoard(`level:${i}`, `${labelPrefix} ${i}`, presetName, overrides));
  }
  return out;
}

const MATCH_ELO_BOARD = buildBoard("match:elo", "Ranked Elo", "match_competitive");
const MATCH_KDA_BOARD = buildBoard("match:kda", "Combat KDA", "match_competitive", {
  primaryMetric: { key: "kda", label: "KDA", unit: "kda", direction: "desc", min: 0, max: 1e6, precision: 2 },
  tiebreakers: [
    { key: "kills", direction: "desc" },
    { key: "deaths", direction: "asc" },
    { key: "wins", direction: "desc" },
  ],
});
const MATCH_WL_BOARD = buildBoard("match:wl", "Match Wins", "match_competitive", {
  primaryMetric: { key: "wins", label: "Wins", unit: "wins", direction: "desc", min: 0, max: 1e7, precision: 0 },
  tiebreakers: [
    { key: "winRate", direction: "desc" },
    { key: "losses", direction: "asc" },
    { key: "elo", direction: "desc" },
  ],
});
const ANY_PERCENT_BOARD = buildBoard("any_percent", "Any% Speedrun", "time_trial", {
  tiebreakers: [
    { key: "deaths", direction: "asc" },
    { key: "score", direction: "desc" },
  ],
});
const MIN_MOVES_BOARD = buildBoard("min-moves", "Fewest Moves", "completion", {
  primaryMetric: { key: "moves", label: "Moves", unit: "moves", direction: "asc", min: 1, max: 1e7, precision: 0 },
  tiebreakers: [
    { key: "score", direction: "desc" },
    { key: "timeMs", direction: "asc" },
  ],
});

function buildStandardMatchBoards() {
  return [
    buildBoard("main", "Ranked Elo", "match_competitive"),
    MATCH_ELO_BOARD,
    MATCH_WL_BOARD,
  ];
}

const BUILTIN_DIFFICULTY_MULTIPLIERS = Object.freeze(
  Object.assign(Object.create(null), {
    easy: 0.75,
    normal: 1,
    hard: 1.5,
    insane: 2,
  }),
);

function buildDifficultyBoards(presetName = "score") {
  return [
    buildBoard("diff:easy", "Easy", presetName, { globalComparable: true, scoreMultiplier: 0.75, scoringMode: "multiplier" }),
    buildBoard("diff:normal", "Normal", presetName, { globalComparable: true, scoreMultiplier: 1, scoringMode: "faster_on_hard" }),
    buildBoard("diff:hard", "Hard", presetName, { globalComparable: true, scoreMultiplier: 1.5, scoringMode: "multiplier" }),
    buildBoard("diff:insane", "Insane", presetName, { globalComparable: true, scoreMultiplier: 2, scoringMode: "multiplier" }),
  ];
}

function buildPacifismCohortBoards() {
  const aspects = ["3x2", "16x9", "9x16", "1x1"];
  const scales = ["compact", "standard", "large"];
  const out = [];
  for (const aspect of aspects) {
    for (const scale of scales) {
      const labelAspect = aspect.replace("x", ":");
      const labelScale = scale.charAt(0).toUpperCase() + scale.slice(1);
      out.push(buildBoard(`aspect:${aspect}:scale:${scale}`, `${labelAspect} · ${labelScale}`, "score", {
        globalComparable: true,
      }));
    }
  }
  return out;
}

// Built-in multi-board specifications for verified real Roc & bundled/Super apps.
const builtinEntries = [
  // Racing / Time Trial
  [
    "stunt-bike-trials",
    [
      buildBoard("main", "Best Course Time", "time_trial", {
        tiebreakers: [
          { key: "deaths", direction: "asc" },
          { key: "bestLapMs", direction: "asc" },
        ],
      }),
      buildBoard("track:course-1:race", "Course 1 — Race Time", "time_trial"),
      ANY_PERCENT_BOARD,
    ],
  ],
  [
    "lantern-karts",
    [
      buildBoard("main", "Race Time", "time_trial", {
        tiebreakers: [
          { key: "bestLapMs", direction: "asc" },
          { key: "topSpeed", direction: "desc" },
        ],
      }),
      buildBoard("track:circuit-1:lap", "Circuit 1 — Best Lap", "time_trial", {
        primaryMetric: { key: "bestLapMs", label: "Best Lap", unit: "ms", direction: "asc", min: 1, max: 86400000, precision: 0 },
        tiebreakers: [
          { key: "timeMs", direction: "asc" },
          { key: "topSpeed", direction: "desc" },
        ],
      }),
      buildBoard("track:circuit-1:race", "Circuit 1 — Race Time", "time_trial"),
      MATCH_ELO_BOARD,
    ],
  ],
  [
    "slipstream-sleds",
    [
      buildBoard("main", "Race Time", "time_trial", {
        tiebreakers: [
          { key: "bestLapMs", direction: "asc" },
          { key: "topSpeed", direction: "desc" },
        ],
      }),
      buildBoard("track:ridge:lap", "Ridge — Best Lap", "time_trial", {
        primaryMetric: { key: "bestLapMs", label: "Best Lap", unit: "ms", direction: "asc", min: 1, max: 86400000, precision: 0 },
        tiebreakers: [
          { key: "timeMs", direction: "asc" },
          { key: "topSpeed", direction: "desc" },
        ],
      }),
      MATCH_ELO_BOARD,
    ],
  ],
  [
    "comet-rally",
    [
      buildBoard("main", "High Score", "score"),
      buildBoard("track:belt:race", "Belt — Course Time", "time_trial", {
        tiebreakers: [
          { key: "score", direction: "desc" },
          { key: "topSpeed", direction: "desc" },
        ],
      }),
      buildBoard("track:belt:lap", "Belt — Best Lap", "time_trial", {
        primaryMetric: { key: "bestLapMs", label: "Best Lap", unit: "ms", direction: "asc", min: 1, max: 86400000, precision: 0 },
      }),
    ],
  ],
  [
    "marble-roll",
    [
      buildBoard("main", "Course Time", "time_trial", {
        tiebreakers: [
          { key: "deaths", direction: "asc" },
          { key: "score", direction: "desc" },
        ],
      }),
      buildBoard("completion", "Course Completion", "completion"),
    ],
  ],
  [
    "aurora-reach",
    [
      buildBoard("main", "High Score", "score"),
      buildBoard("track:bay-1:race", "Bay 1 — Race Time", "time_trial"),
      buildBoard("track:bay-2:race", "Bay 2 — Race Time", "time_trial"),
      buildBoard("track:bay-3:race", "Bay 3 — Race Time", "time_trial"),
      buildBoard("mode:last-rescue", "Last Rescue Completion", "completion"),
    ],
  ],
  [
    "wake-rush",
    [
      buildBoard("main", "Best Score", "score", {
        tiebreakers: [{ key: "frames", direction: "asc" }],
      }),
      buildBoard("track:bay-1:race", "Bay 1 — Fastest Frames", "time_trial", {
        primaryMetric: { key: "frames", label: "Frames", unit: "frames", direction: "asc", min: 1, max: 1e8, precision: 0 },
        tiebreakers: [{ key: "score", direction: "desc" }],
      }),
      buildBoard("track:bay-2:race", "Bay 2 — Fastest Frames", "time_trial", {
        primaryMetric: { key: "frames", label: "Frames", unit: "frames", direction: "asc", min: 1, max: 1e8, precision: 0 },
        tiebreakers: [{ key: "score", direction: "desc" }],
      }),
      buildBoard("track:bay-3:race", "Bay 3 — Fastest Frames", "time_trial", {
        primaryMetric: { key: "frames", label: "Frames", unit: "frames", direction: "asc", min: 1, max: 1e8, precision: 0 },
        tiebreakers: [{ key: "score", direction: "desc" }],
      }),
      buildBoard("track:full:race", "Full Course — Fastest Frames", "time_trial", {
        primaryMetric: { key: "frames", label: "Frames", unit: "frames", direction: "asc", min: 1, max: 1e8, precision: 0 },
        tiebreakers: [{ key: "score", direction: "desc" }],
      }),
    ],
  ],
  [
    "dockyard-dash",
    [
      buildBoard("main", "Harbor Time", "time_trial"),
      MATCH_ELO_BOARD,
    ],
  ],
  [
    "gravity-slalom",
    [
      buildBoard("main", "Gate Score", "score", {
        tiebreakers: [{ key: "timeMs", direction: "asc" }],
      }),
      ANY_PERCENT_BOARD,
    ],
  ],
  [
    "driftline",
    [
      buildBoard("main", "River Score", "score", {
        tiebreakers: [{ key: "timeMs", direction: "asc" }],
      }),
      ANY_PERCENT_BOARD,
    ],
  ],

  // Platformer / Multi-Level Progression
  [
    "echo-spire",
    [
      buildBoard("main", "Rooms Cleared", "level_progress", {
        primaryMetric: { key: "levelsCompleted", label: "Rooms Cleared", unit: "count", direction: "desc", min: 0, max: 12, precision: 0 },
        tiebreakers: [
          { key: "deaths", direction: "asc" },
          { key: "timeMs", direction: "asc" },
        ],
      }),
      ANY_PERCENT_BOARD,
      ...makeRangeLevels(12, "Room", "time_trial", {
        tiebreakers: [{ key: "deaths", direction: "asc" }],
      }),
    ],
  ],
  [
    "bubble-keep",
    [
      buildBoard("main", "High Score", "score", {
        tiebreakers: [{ key: "levelReached", direction: "desc" }],
      }),
      ...makeRangeLevels(5, "Stage", "score"),
      ANY_PERCENT_BOARD,
    ],
  ],
  [
    "girder-climb",
    [
      buildBoard("main", "High Score", "score", {
        tiebreakers: [{ key: "levelReached", direction: "desc" }],
      }),
      buildBoard("level:1", "Stage 1 — Barrels", "score"),
      buildBoard("level:2", "Stage 2 — Conveyor Factory", "score"),
      buildBoard("level:3", "Stage 3 — Elevator Shafts", "score"),
      buildBoard("level:4", "Stage 4 — Rivet Summit", "score"),
      ANY_PERCENT_BOARD,
    ],
  ],
  [
    "cloud-cobbler",
    [
      buildBoard("main", "Sky Completion", "completion", {
        tiebreakers: [
          { key: "coins", direction: "desc" },
          { key: "timeMs", direction: "asc" },
        ],
      }),
      ...makeRangeLevels(12, "Sky", "level_progress", {
        primaryMetric: { key: "score", label: "Score", unit: "points", direction: "desc", min: 0, max: MAX_SCORE_VALUE, precision: 0 },
      }),
      ANY_PERCENT_BOARD,
    ],
  ],
  [
    "volt-vault",
    [
      buildBoard("main", "Tower Progress", "level_progress", {
        tiebreakers: [
          { key: "deaths", direction: "asc" },
          { key: "timeMs", direction: "asc" },
        ],
      }),
      ANY_PERCENT_BOARD,
    ],
  ],
  [
    "cart-runner",
    [
      buildBoard("main", "High Score", "score", {
        tiebreakers: [{ key: "coins", direction: "desc" }],
      }),
      buildBoard("mode:coins", "Coins Collected", "score", {
        primaryMetric: { key: "coins", label: "Coins", unit: "count", direction: "desc", min: 0, max: MAX_SCORE_VALUE, precision: 0 },
      }),
    ],
  ],
  [
    "ribbon-rush",
    [
      buildBoard("main", "High Score", "score", {
        tiebreakers: [{ key: "levelReached", direction: "desc" }],
      }),
      ...makeRangeLevels(3, "Stage", "score"),
      ANY_PERCENT_BOARD,
    ],
  ],

  // Classic Verified Arcade / Score
  [
    "bricks",
    [
      buildBoard("main", "High Score", "score"),
      buildBoard("mode:classic", "Classic Mode", "score", {
        primaryMetric: { key: "score", label: "Score", unit: "points", direction: "desc", min: 0, max: 400, precision: 0 },
      }),
      buildBoard("mode:campaign", "Combo Campaign", "score", {
        tiebreakers: [{ key: "combo", direction: "desc" }],
      }),
      ...makeRangeLevels(5, "Level", "score"),
    ],
  ],
  [
    "pacifism",
    [
      buildBoard("main", "High Score", "score", { globalComparable: true }),
      buildBoard("mode:pacifism", "Pacifism Mode", "score", { globalComparable: true }),
      buildBoard("mode:shepard", "Shepard Mode", "score", { globalComparable: true }),
      ...buildDifficultyBoards(),
      ...buildPacifismCohortBoards(),
    ],
  ],
  [
    "asteroids",
    [
      buildBoard("main", "High Score", "score", {
        tiebreakers: [{ key: "wave", direction: "desc" }],
      }),
      buildBoard("mode:survival", "Survival Time", "score", {
        primaryMetric: { key: "timeMs", label: "Survival Time", unit: "ms", direction: "desc", min: 0, max: 86400000, precision: 0 },
      }),
    ],
  ],
  [
    "space-invaders",
    [
      buildBoard("main", "High Score", "score", {
        tiebreakers: [{ key: "wave", direction: "desc" }],
      }),
    ],
  ],
  [
    "trio-drop",
    [
      buildBoard("main", "High Score", "score", {
        primaryMetric: { key: "score", label: "Score", unit: "points", direction: "desc", min: 0, max: 999999, precision: 0 },
      }),
    ],
  ],
  [
    "yacht",
    [
      buildBoard("main", "High Score", "score", {
        primaryMetric: { key: "score", label: "Score", unit: "points", direction: "desc", min: 0, max: 375, precision: 0 },
      }),
    ],
  ],
  [
    "lanterns",
    [
      buildBoard("main", "High Score", "score", {
        primaryMetric: { key: "score", label: "Score", unit: "points", direction: "desc", min: 0, max: 5575, precision: 0 },
      }),
    ],
  ],
  [
    "rally",
    [
      buildBoard("main", "High Score", "score", {
        primaryMetric: { key: "score", label: "Score", unit: "points", direction: "desc", min: 0, max: 9999, precision: 0 },
      }),
    ],
  ],

  // Combat / Arena / Match / Win-Loss / KDA / Elo
  [
    "street-brawler",
    [
      buildBoard("main", "High Score", "score", {
        tiebreakers: [
          { key: "kda", direction: "desc" },
          { key: "timeMs", direction: "asc" },
        ],
      }),
      MATCH_KDA_BOARD,
      ANY_PERCENT_BOARD,
    ],
  ],
  [
    "twinstick-arena",
    [
      buildBoard("main", "Arena Score", "score", {
        tiebreakers: [{ key: "kda", direction: "desc" }],
      }),
      MATCH_KDA_BOARD,
      ...makeRangeLevels(5, "Wave", "score"),
    ],
  ],
  [
    "vector-tank",
    [
      buildBoard("main", "Duel Score", "score", {
        tiebreakers: [{ key: "kda", direction: "desc" }],
      }),
      MATCH_KDA_BOARD,
      MATCH_ELO_BOARD,
    ],
  ],
  ["bomber-arena", [buildBoard("main", "Ranked Elo", "match_competitive"), MATCH_ELO_BOARD, MATCH_KDA_BOARD]],
  ["snake-arena", [buildBoard("main", "High Score", "score"), MATCH_ELO_BOARD, MATCH_KDA_BOARD]],
  ["ghost-armada", [buildBoard("main", "Ranked Elo", "match_competitive"), MATCH_ELO_BOARD, MATCH_KDA_BOARD]],
  ["core-arena", [buildBoard("main", "Ranked Elo", "match_competitive"), MATCH_ELO_BOARD, MATCH_KDA_BOARD]],
  ["hex-tactics", [buildBoard("main", "Ranked Elo", "match_competitive"), MATCH_ELO_BOARD, MATCH_KDA_BOARD]],
  [
    "horde-vanguard",
    [
      buildBoard("main", "High Score", "score", {
        tiebreakers: [{ key: "kills", direction: "desc" }],
      }),
      MATCH_KDA_BOARD,
      buildBoard("mode:survival", "Survival Time", "score", {
        primaryMetric: { key: "timeMs", label: "Survival Time", unit: "ms", direction: "desc", min: 0, max: 86400000, precision: 0 },
      }),
    ],
  ],
  [
    "horde-survival",
    [
      buildBoard("main", "High Score", "score", {
        tiebreakers: [{ key: "kills", direction: "desc" }],
      }),
      MATCH_KDA_BOARD,
    ],
  ],
  ["chess", buildStandardMatchBoards()],
  ["checkers", buildStandardMatchBoards()],
  ["go", buildStandardMatchBoards()],
  ["reversi", buildStandardMatchBoards()],
  ["shogi", buildStandardMatchBoards()],
  ["connect-four", buildStandardMatchBoards()],
  ["paddle-ball", buildStandardMatchBoards()],
  ["light-trails", buildStandardMatchBoards()],
  ["battleship", buildStandardMatchBoards()],
  ["backgammon", buildStandardMatchBoards()],
  ["territory", buildStandardMatchBoards()],

  // Interactive Fiction (Roc)
  [
    "brass-lantern-if",
    [
      buildBoard("main", "Story Score", "score", {
        tiebreakers: [{ key: "moves", direction: "asc" }],
      }),
      MIN_MOVES_BOARD,
      buildBoard("level:signal-bell", "Episode — Signal Bell", "score", {
        tiebreakers: [{ key: "moves", direction: "asc" }],
      }),
      buildBoard("level:floodgate", "Episode — Floodgate", "score", {
        tiebreakers: [{ key: "moves", direction: "asc" }],
      }),
      buildBoard("level:harbor", "Episode — Harbor", "score", {
        tiebreakers: [{ key: "moves", direction: "asc" }],
      }),
    ],
  ],
];

export const BUILTIN_APP_BOARD_SPECS = deepFreeze(new Map(builtinEntries));

// Reusable VM cartridge board templates covering all 25 VM profiles.
const vmTemplateEntries = [
  [
    "zmachine",
    [
      buildBoard("main", "Story Score", "score", {
        tiebreakers: [{ key: "moves", direction: "asc" }],
        metricsSchema: COMPLETION_METRICS_SCHEMA,
      }),
      MIN_MOVES_BOARD,
      buildBoard("completion", "Story Completion", "completion"),
    ],
  ],
  [
    "glulx",
    [
      buildBoard("main", "Story Score", "score", {
        tiebreakers: [{ key: "moves", direction: "asc" }],
        metricsSchema: COMPLETION_METRICS_SCHEMA,
      }),
      MIN_MOVES_BOARD,
    ],
  ],
  [
    "zzt",
    [
      buildBoard("main", "World Score", "score", {
        tiebreakers: [
          { key: "levelsCompleted", direction: "desc" },
          { key: "timeMs", direction: "asc" },
        ],
        metricsSchema: ZZT_EXTRA_METRICS_SCHEMA,
      }),
      buildBoard("level:boards", "Boards Explored", "level_progress", {
        primaryMetric: { key: "levelsCompleted", label: "Boards Explored", unit: "count", direction: "desc", min: 0, max: 1000, precision: 0 },
        tiebreakers: [{ key: "score", direction: "desc" }],
        metricsSchema: ZZT_EXTRA_METRICS_SCHEMA,
      }),
      ANY_PERCENT_BOARD,
    ],
  ],
  [
    "racing_cartridge",
    [
      buildBoard("main", "Race Time", "time_trial", {
        tiebreakers: [
          { key: "bestLapMs", direction: "asc" },
          { key: "topSpeed", direction: "desc" },
        ],
      }),
      buildBoard("track:1:lap", "Track 1 — Best Lap", "time_trial", {
        primaryMetric: { key: "bestLapMs", label: "Best Lap", unit: "ms", direction: "asc", min: 1, max: 86400000, precision: 0 },
        tiebreakers: [
          { key: "timeMs", direction: "asc" },
          { key: "topSpeed", direction: "desc" },
        ],
      }),
      buildBoard("track:1:race", "Track 1 — Race Time", "time_trial"),
    ],
  ],
  [
    "platformer_cartridge",
    [
      buildBoard("main", "High Score", "score", {
        tiebreakers: [
          { key: "levelReached", direction: "desc" },
          { key: "deaths", direction: "asc" },
        ],
        metricsSchema: LEVEL_PROGRESS_METRICS_SCHEMA,
      }),
      buildBoard("level:progress", "Level Progress", "level_progress", {
        tiebreakers: [
          { key: "deaths", direction: "asc" },
          { key: "timeMs", direction: "asc" },
        ],
      }),
      ANY_PERCENT_BOARD,
    ],
  ],
  [
    "match_cartridge",
    [
      buildBoard("main", "Arena Score", "score", {
        tiebreakers: [{ key: "kda", direction: "desc" }],
        metricsSchema: MATCH_COMPETITIVE_METRICS_SCHEMA,
      }),
      MATCH_ELO_BOARD,
      MATCH_KDA_BOARD,
    ],
  ],
  [
    "generic_cartridge",
    [
      buildBoard("main", "High Score", "score", {
        tiebreakers: [
          { key: "levelReached", direction: "desc" },
          { key: "timeMs", direction: "asc" },
        ],
      }),
      ANY_PERCENT_BOARD,
    ],
  ],
];

export const VM_BOARD_TEMPLATES = deepFreeze(new Map(vmTemplateEntries));

const DEFAULT_MAIN_BOARD = deepFreeze(buildBoard(DEFAULT_BOARD_ID, "High Score", "score"));

function normalizeScopeString(scope) {
  return typeof scope === "string" ? scope.trim().toLowerCase() : "";
}

function detectSystemIdFromScope(normScope, explicitSystemId) {
  if (typeof explicitSystemId === "string") {
    const clean = explicitSystemId.trim().toLowerCase();
    if (KNOWN_VM_SYSTEM_SET.has(clean)) return clean;
  }
  const slash = normScope.indexOf("/");
  if (slash > 0) {
    const prefix = normScope.slice(0, slash);
    if (KNOWN_VM_SYSTEM_SET.has(prefix)) return prefix;
  }
  const colon = normScope.indexOf(":");
  if (colon > 0) {
    const prefix = normScope.slice(0, colon);
    if (KNOWN_VM_SYSTEM_SET.has(prefix)) return prefix;
  }
  return null;
}

function templateForGenre(genreOrKind) {
  if (typeof genreOrKind !== "string") return null;
  const g = genreOrKind.trim().toLowerCase();
  if (!g) return null;
  if (g === "time_trial" || g === "racing" || g === "speedrun") return "racing";
  if (g === "platformer" || g === "precision-platformer" || g === "level_progress") return "platformer";
  if (g === "completion") return "completion";
  if (g === "match" || g === "match_competitive" || g === "fighting" || g === "combat" || g === "board") return "match";
  return null;
}

export function adaptWatchBoardToSpec(watchBoard) {
  let snap;
  try {
    snap = snapshotPlainValue(watchBoard, 5, 128);
  } catch (err) {
    throw new TypeError(`Invalid watch board: ${err.message}`);
  }
  if (!snap || typeof snap !== "object") {
    throw new TypeError("Watch board must be a plain object.");
  }
  const rawBoardId = typeof snap.boardId === "string" ? snap.boardId.trim().toLowerCase() : "";
  if (!isValidBoardId(rawBoardId)) {
    throw new RangeError(`Invalid watch boardId "${snap.boardId}".`);
  }
  const kind = typeof snap.kind === "string" ? snap.kind.trim().toLowerCase() : "score";
  let category = "custom";
  let presetName = "score";
  if (kind === "score" || kind === "level_score") {
    category = "score";
    presetName = "score";
  } else if (kind === "level_time" || kind === "lap_time" || kind === "speedrun") {
    category = "time_trial";
    presetName = "time_trial";
  } else if (kind === "survival_time") {
    category = "score";
    presetName = "score";
  } else if (kind === "win_loss" || kind === "kda") {
    category = "match_competitive";
    presetName = "match_competitive";
  } else if (kind === "level_progress") {
    category = "level_progress";
    presetName = "level_progress";
  } else if (kind === "completion") {
    category = "completion";
    presetName = "completion";
  }

  const rawMetric = typeof snap.metric === "string" ? snap.metric.trim().toLowerCase() : "";
  let metricKey = "score";
  let metricUnit = "points";
  let defaultDir = "desc";
  if (kind === "survival_time") {
    metricKey = "timeMs";
    metricUnit = "ms";
    defaultDir = "desc";
  } else if (rawMetric === "moves") {
    metricKey = "moves";
    metricUnit = "moves";
    defaultDir = "asc";
  } else if (kind === "lap_time" || rawMetric === "bestlapms") {
    metricKey = "bestLapMs";
    metricUnit = "ms";
    defaultDir = "asc";
  } else if (rawMetric === "ms" || rawMetric === "timems" || kind === "level_time" || kind === "speedrun") {
    metricKey = "timeMs";
    metricUnit = "ms";
    defaultDir = "asc";
  } else if (rawMetric === "frames") {
    metricKey = "frames";
    metricUnit = "frames";
    defaultDir = "asc";
  } else if (rawMetric === "kda" || kind === "kda") {
    metricKey = "kda";
    metricUnit = "kda";
    defaultDir = "desc";
  } else if (rawMetric === "wins" || kind === "win_loss") {
    metricKey = "wins";
    metricUnit = "wins";
    defaultDir = "desc";
  } else if (rawMetric === "elo") {
    metricKey = "elo";
    metricUnit = "elo";
    defaultDir = "desc";
  } else if (rawMetric === "pct" || rawMetric === "completionpct") {
    metricKey = "completionPct";
    metricUnit = "pct";
    defaultDir = "desc";
  } else if (rawMetric === "level" || rawMetric === "levels") {
    metricKey = "levelReached";
    metricUnit = "level";
    defaultDir = "desc";
  }

  const rawSort = typeof snap.sort === "string" ? snap.sort.trim().toLowerCase()
    : typeof snap.direction === "string" ? snap.direction.trim().toLowerCase() : "";
  const direction = SORT_DIRECTION_SET.has(rawSort) ? rawSort : defaultDir;

  const rawTbs = Array.isArray(snap.tieBreakers)
    ? snap.tieBreakers
    : Array.isArray(snap.tiebreakers)
      ? snap.tiebreakers
      : [];
  const tiebreakers = [];
  for (let i = 0; i < Math.min(rawTbs.length, 8); i++) {
    const tb = rawTbs[i];
    if (!tb || typeof tb !== "object") continue;
    const rawKey = typeof tb.key === "string" ? tb.key : typeof tb.ref === "string" ? tb.ref : "";
    const tbKey = rawKey.trim();
    if (!tbKey || !METRIC_KEY_RE.test(tbKey) || isDangerousKey(tbKey)) continue;
    const tbDirRaw = typeof tb.direction === "string" ? tb.direction.trim().toLowerCase()
      : typeof tb.sort === "string" ? tb.sort.trim().toLowerCase() : "desc";
    const tbDir = SORT_DIRECTION_SET.has(tbDirRaw) ? tbDirRaw : "desc";
    tiebreakers.push({ key: tbKey, direction: tbDir });
  }

  const label = isSafeLabel(snap.label, 80) ? snap.label.trim() : rawBoardId;
  const spec = buildBoard(rawBoardId, label, presetName, {
    category,
    direction,
    primaryMetric: {
      key: metricKey,
      label,
      unit: metricUnit,
      direction,
      min: 0,
      max: metricUnit === "pct" ? 100 : MAX_SCORE_VALUE,
      precision: metricUnit === "kda" ? 2 : metricUnit === "pct" ? 1 : 0,
    },
    tiebreakers,
  });
  return deepFreeze(spec);
}

export function validateBoardSpec(spec) {
  const errors = [];
  let snap;
  try {
    snap = snapshotPlainValue(spec, 6, 256);
  } catch (err) {
    return { ok: false, errors: [err.message] };
  }
  if (!snap || typeof snap !== "object") {
    return { ok: false, errors: ["Board spec must be a plain object."] };
  }
  if (snap.schema !== undefined && snap.schema !== BOARD_SPEC_SCHEMA) {
    errors.push(`schema must be "${BOARD_SPEC_SCHEMA}".`);
  }
  if (!isValidBoardId(snap.boardId)) {
    errors.push("Invalid boardId.");
  }
  if (!isSafeLabel(snap.label, 80)) {
    errors.push("label must be 1..80 safe characters.");
  }
  const category = snap.category ?? "score";
  if (typeof category !== "string" || !BOARD_CATEGORY_SET.has(category)) {
    errors.push("Invalid category.");
  }
  const pm = snap.primaryMetric;
  if (!pm || typeof pm !== "object") {
    errors.push("primaryMetric must be a plain object.");
  } else {
    if (typeof pm.key !== "string" || !METRIC_KEY_RE.test(pm.key) || isDangerousKey(pm.key)) {
      errors.push("primaryMetric.key is invalid.");
    }
    if (typeof pm.unit !== "string" || !METRIC_UNIT_SET.has(pm.unit)) {
      errors.push("primaryMetric.unit is invalid.");
    }
    if (typeof pm.direction !== "string" || !SORT_DIRECTION_SET.has(pm.direction)) {
      errors.push("primaryMetric.direction must be 'asc' or 'desc'.");
    }
    if (pm.min !== undefined && (typeof pm.min !== "number" || !Number.isFinite(pm.min))) {
      errors.push("primaryMetric.min must be a finite number.");
    }
    if (pm.max !== undefined && (typeof pm.max !== "number" || !Number.isFinite(pm.max))) {
      errors.push("primaryMetric.max must be a finite number.");
    }
    if (typeof pm.min === "number" && typeof pm.max === "number" && pm.min > pm.max) {
      errors.push("primaryMetric.min must be <= primaryMetric.max.");
    }
    if (
      pm.precision !== undefined &&
      (!Number.isInteger(pm.precision) || pm.precision < 0 || pm.precision > 6)
    ) {
      errors.push("primaryMetric.precision must be an integer 0..6.");
    }
    if (pm.label !== undefined && !isSafeLabel(pm.label, 80)) {
      errors.push("primaryMetric.label is invalid.");
    }
  }

  const direction = snap.direction ?? pm?.direction;
  if (typeof direction !== "string" || !SORT_DIRECTION_SET.has(direction)) {
    errors.push("direction must be 'asc' or 'desc'.");
  } else if (pm?.direction && direction !== pm.direction) {
    errors.push("direction must match primaryMetric.direction.");
  }

  const tiebreakers = [];
  if (snap.tiebreakers !== undefined) {
    if (!Array.isArray(snap.tiebreakers) || snap.tiebreakers.length > 8) {
      errors.push("tiebreakers must be an array of at most 8 entries.");
    } else {
      for (let i = 0; i < snap.tiebreakers.length; i++) {
        const tb = snap.tiebreakers[i];
        if (!tb || typeof tb !== "object") {
          errors.push(`tiebreakers[${i}] must be a plain object.`);
          continue;
        }
        if (typeof tb.key !== "string" || !METRIC_KEY_RE.test(tb.key) || isDangerousKey(tb.key)) {
          errors.push(`tiebreakers[${i}].key is invalid.`);
          continue;
        }
        const tbDir = tb.direction ?? "desc";
        if (!SORT_DIRECTION_SET.has(tbDir)) {
          errors.push(`tiebreakers[${i}].direction must be 'asc' or 'desc'.`);
          continue;
        }
        tiebreakers.push({ key: tb.key, direction: tbDir });
      }
    }
  }

  const metricsSchema = Object.create(null);
  if (snap.metricsSchema !== undefined) {
    if (!snap.metricsSchema || typeof snap.metricsSchema !== "object" || Array.isArray(snap.metricsSchema)) {
      errors.push("metricsSchema must be a plain object.");
    } else {
      const mKeys = Object.keys(snap.metricsSchema);
      if (mKeys.length > 32) {
        errors.push("metricsSchema may declare at most 32 fields.");
      } else {
        for (const k of mKeys) {
          if (!METRIC_KEY_RE.test(k) || isDangerousKey(k)) {
            errors.push(`Invalid metricsSchema key "${k}".`);
            continue;
          }
          const fd = snap.metricsSchema[k];
          if (!fd || typeof fd !== "object" || Array.isArray(fd)) {
            errors.push(`metricsSchema.${k} must be an object.`);
            continue;
          }
          if (typeof fd.type !== "string" || !METRIC_FIELD_TYPES.has(fd.type)) {
            errors.push(`metricsSchema.${k}.type is invalid.`);
            continue;
          }
          if (fd.unit !== undefined && !METRIC_UNIT_SET.has(fd.unit)) {
            errors.push(`metricsSchema.${k}.unit is invalid.`);
            continue;
          }
          if (fd.direction !== undefined && !SORT_DIRECTION_SET.has(fd.direction)) {
            errors.push(`metricsSchema.${k}.direction is invalid.`);
            continue;
          }
          if (fd.min !== undefined && (typeof fd.min !== "number" || !Number.isFinite(fd.min))) {
            errors.push(`metricsSchema.${k}.min must be finite.`);
            continue;
          }
          if (fd.max !== undefined && (typeof fd.max !== "number" || !Number.isFinite(fd.max))) {
            errors.push(`metricsSchema.${k}.max must be finite.`);
            continue;
          }
          if (typeof fd.min === "number" && typeof fd.max === "number" && fd.min > fd.max) {
            errors.push(`metricsSchema.${k}.min must be <= max.`);
            continue;
          }
          if (fd.maxLength !== undefined && (!Number.isInteger(fd.maxLength) || fd.maxLength < 1 || fd.maxLength > 128)) {
            errors.push(`metricsSchema.${k}.maxLength must be 1..128.`);
            continue;
          }
          if (
            fd.precision !== undefined &&
            (!Number.isInteger(fd.precision) || fd.precision < 0 || fd.precision > 6)
          ) {
            errors.push(`metricsSchema.${k}.precision must be an integer 0..6.`);
            continue;
          }
          metricsSchema[k] = {
            type: fd.type,
            ...(fd.unit !== undefined ? { unit: fd.unit } : {}),
            ...(fd.min !== undefined ? { min: fd.min } : {}),
            ...(fd.max !== undefined ? { max: fd.max } : {}),
            ...(fd.precision !== undefined ? { precision: fd.precision } : {}),
            ...(fd.direction !== undefined ? { direction: fd.direction } : {}),
            ...(fd.maxLength !== undefined ? { maxLength: fd.maxLength } : {}),
            ...(isSafeLabel(fd.label, 80) ? { label: fd.label.trim() } : {}),
          };
        }
      }
    }
  }

  if (errors.length > 0) {
    return { ok: false, errors: Object.freeze(errors) };
  }

  const normalized = {
    schema: BOARD_SPEC_SCHEMA,
    boardId: snap.boardId,
    label: snap.label.trim(),
    category,
    metric: pm.key,
    primaryMetric: {
      key: pm.key,
      label: isSafeLabel(pm.label, 80) ? pm.label.trim() : snap.label.trim(),
      unit: pm.unit,
      direction,
      min: pm.min ?? 0,
      max: pm.max ?? MAX_SCORE_VALUE,
      precision: pm.precision ?? 0,
    },
    direction,
    tiebreakers,
    metricsSchema,
  };
  return { ok: true, value: deepFreeze(normalized) };
}

export function resolveAppBoardSpecs(scope, options = {}) {
  const normScope = normalizeScopeString(scope);
  if (isPoolExcludedScope(scope)) {
    return deepFreeze({
      schema: BOARD_SPEC_SCHEMA,
      scope: normScope || "pool",
      excluded: true,
      reason: "pool_has_no_score",
      defaultBoardId: null,
      templateId: null,
      boards: [],
    });
  }

  let baseBoards = null;
  let templateId = null;

  if (BUILTIN_APP_BOARD_SPECS.has(normScope)) {
    baseBoards = BUILTIN_APP_BOARD_SPECS.get(normScope);
    templateId = `builtin:${normScope}`;
  } else if (typeof options?.template === "string" && VM_BOARD_TEMPLATES.has(options.template)) {
    templateId = options.template;
    baseBoards = VM_BOARD_TEMPLATES.get(templateId);
  } else {
    const sysId = detectSystemIdFromScope(normScope, options?.systemId);
    const genreKey =
      templateForGenre(options?.resultKind) ??
      templateForGenre(options?.primaryGenre) ??
      templateForGenre(options?.genre);
    if (sysId) {
      if (sysId === "zmachine") {
        templateId = "zmachine";
      } else if (sysId === "glulx") {
        templateId = "glulx";
      } else if (sysId === "zzt") {
        templateId = "zzt";
      } else if (genreKey === "racing") {
        templateId = "racing_cartridge";
      } else if (genreKey === "platformer") {
        templateId = "platformer_cartridge";
      } else if (genreKey === "match") {
        templateId = "match_cartridge";
      } else {
        templateId = "generic_cartridge";
      }
      baseBoards = VM_BOARD_TEMPLATES.get(templateId);
    } else if (genreKey === "racing") {
      templateId = "genre:time_trial";
      baseBoards = [buildBoard("main", "Best Time", "time_trial"), ANY_PERCENT_BOARD];
    } else if (genreKey === "platformer") {
      templateId = "genre:level_progress";
      baseBoards = [buildBoard("main", "Level Progress", "level_progress"), ANY_PERCENT_BOARD];
    } else if (genreKey === "completion") {
      templateId = "genre:completion";
      baseBoards = [buildBoard("main", "Completion %", "completion"), ANY_PERCENT_BOARD];
    } else if (genreKey === "match") {
      templateId = "genre:match_competitive";
      baseBoards = buildStandardMatchBoards();
    } else {
      templateId = "default";
      baseBoards = [DEFAULT_MAIN_BOARD];
    }
  }

  const byId = new Map();
  for (const b of baseBoards) {
    byId.set(b.boardId, b);
  }

  const watchList = Array.isArray(options?.watchDescriptor?.boards)
    ? options.watchDescriptor.boards
    : Array.isArray(options?.watchBoards)
      ? options.watchBoards
      : [];
  for (const wb of watchList) {
    try {
      const adapted = adaptWatchBoardToSpec(wb);
      byId.set(adapted.boardId, adapted);
    } catch {
      // Ignore malformed watch entries when merging defaults; explicit validation uses adaptWatchBoardToSpec.
    }
  }

  if (Array.isArray(options?.customBoards)) {
    for (const cb of options.customBoards) {
      const checked = validateBoardSpec(cb);
      if (checked.ok) byId.set(checked.value.boardId, checked.value);
    }
  }

  const boards = [...byId.values()];
  return deepFreeze({
    schema: BOARD_SPEC_SCHEMA,
    scope: normScope,
    excluded: false,
    defaultBoardId: boards[0]?.boardId ?? DEFAULT_BOARD_ID,
    templateId,
    boards,
  });
}

export function listBoardSpecs(scope, options = {}) {
  return resolveAppBoardSpecs(scope, options).boards;
}

function synthesizeDynamicBoard(boardId, mainBoard) {
  if (boardId === "any_percent" || boardId === "speedrun") {
    return deepFreeze(buildBoard(boardId, "Any% Speedrun", "time_trial", {
      tiebreakers: [
        { key: "deaths", direction: "asc" },
        { key: "score", direction: "desc" },
      ],
    }));
  }
  if (boardId === "min-moves" || boardId === "min_moves" || boardId === "min-moves-win") {
    return deepFreeze(buildBoard(boardId, "Fewest Moves", "completion", {
      primaryMetric: { key: "moves", label: "Moves", unit: "moves", direction: "asc", min: 1, max: 1e7, precision: 0 },
      tiebreakers: [
        { key: "score", direction: "desc" },
        { key: "timeMs", direction: "asc" },
      ],
    }));
  }
  if (boardId === "match:elo") return deepFreeze(MATCH_ELO_BOARD);
  if (boardId === "match:kda") return deepFreeze(MATCH_KDA_BOARD);
  if (boardId === "match:wl" || boardId === "match:wins") {
    return deepFreeze(buildBoard(boardId, "Match Wins", "match_competitive", {
      primaryMetric: { key: "wins", label: "Wins", unit: "wins", direction: "desc", min: 0, max: 1e7, precision: 0 },
      tiebreakers: [
        { key: "winRate", direction: "desc" },
        { key: "losses", direction: "asc" },
        { key: "elo", direction: "desc" },
      ],
    }));
  }
  if (boardId === "completion" || boardId === "hundred_percent") {
    return deepFreeze(buildBoard(boardId, "Completion %", "completion"));
  }
  const parts = boardId.split(":");
  if (parts[0] === "level" && parts.length === 2) {
    const id = parts[1];
    if (mainBoard?.category === "time_trial") {
      return deepFreeze(buildBoard(boardId, `Level ${id}`, "time_trial", {
        tiebreakers: [{ key: "deaths", direction: "asc" }],
      }));
    }
    return deepFreeze(buildBoard(boardId, `Level ${id}`, "level_progress", {
      primaryMetric: { key: "score", label: "Score", unit: "points", direction: "desc", min: 0, max: MAX_SCORE_VALUE, precision: 0 },
      tiebreakers: [
        { key: "deaths", direction: "asc" },
        { key: "timeMs", direction: "asc" },
      ],
    }));
  }
  if (parts[0] === "track" && parts.length === 3 && parts[2] === "lap") {
    const id = parts[1];
    return deepFreeze(buildBoard(boardId, `Track ${id} — Best Lap`, "time_trial", {
      primaryMetric: { key: "bestLapMs", label: "Best Lap", unit: "ms", direction: "asc", min: 1, max: 86400000, precision: 0 },
      tiebreakers: [
        { key: "timeMs", direction: "asc" },
        { key: "topSpeed", direction: "desc" },
      ],
    }));
  }
  if (parts[0] === "track" && parts.length === 3 && parts[2] === "race") {
    const id = parts[1];
    return deepFreeze(buildBoard(boardId, `Track ${id} — Race Time`, "time_trial"));
  }
  if (parts[0] === "mode" && parts.length === 2) {
    const id = parts[1];
    const base = mainBoard ?? DEFAULT_MAIN_BOARD;
    return deepFreeze({
      ...base,
      boardId,
      label: `Mode: ${id}`,
    });
  }
  if (parts[0] === "diff" && parts.length === 2) {
    const diff = parts[1].toLowerCase();
    const base = mainBoard ?? DEFAULT_MAIN_BOARD;
    const mult = BUILTIN_DIFFICULTY_MULTIPLIERS[diff] ?? 1;
    return deepFreeze({
      ...base,
      boardId,
      label: `Difficulty: ${diff.charAt(0).toUpperCase() + diff.slice(1)}`,
      globalComparable: true,
      scoreMultiplier: mult,
      scoringMode: mult !== 1 ? "multiplier" : "faster_on_hard",
    });
  }
  if (parts[0] === "aspect" && parts.length === 4 && parts[2] === "scale") {
    const aspect = parts[1];
    const scale = parts[3];
    const base = mainBoard ?? DEFAULT_MAIN_BOARD;
    return deepFreeze({
      ...base,
      boardId,
      label: `${aspect.replace("x", ":")} · ${scale.charAt(0).toUpperCase() + scale.slice(1)}`,
      globalComparable: true,
    });
  }
  if (parts[0] === "diff" && parts.length === 6 && parts[2] === "aspect" && parts[4] === "scale") {
    const diff = parts[1].toLowerCase();
    const aspect = parts[3];
    const scale = parts[5];
    const base = mainBoard ?? DEFAULT_MAIN_BOARD;
    const mult = BUILTIN_DIFFICULTY_MULTIPLIERS[diff] ?? 1;
    return deepFreeze({
      ...base,
      boardId,
      label: `${diff.charAt(0).toUpperCase() + diff.slice(1)} · ${aspect.replace("x", ":")} · ${scale.charAt(0).toUpperCase() + scale.slice(1)}`,
      globalComparable: true,
      scoreMultiplier: mult,
      scoringMode: mult !== 1 ? "multiplier" : "faster_on_hard",
    });
  }
  return null;
}

export function getBoardSpec(scope, boardId = DEFAULT_BOARD_ID, options = {}) {
  const effectiveId = boardId === undefined || boardId === null || boardId === "" ? DEFAULT_BOARD_ID : boardId;
  if (!isValidBoardId(effectiveId)) return null;
  const resolved = resolveAppBoardSpecs(scope, options);
  if (resolved.excluded) return null;
  for (const b of resolved.boards) {
    if (b.boardId === effectiveId) return b;
  }
  if (options?.allowDynamic !== false) {
    const dynamic = synthesizeDynamicBoard(effectiveId, resolved.boards[0] ?? DEFAULT_MAIN_BOARD);
    if (dynamic) return dynamic;
  }
  if (options?.allowCustomBoardId === true) {
    const dir = options?.sortDirection === "asc" ? "asc" : "desc";
    return deepFreeze(
      buildBoard(effectiveId, effectiveId, dir === "asc" ? "time_trial" : "score", {
        category: "custom",
        direction: dir,
        primaryMetric: dir === "asc"
          ? { key: "score", label: "Score", unit: "points", direction: "asc", min: 0, max: MAX_SCORE_VALUE, precision: 0 }
          : { key: "score", label: "Score", unit: "points", direction: "desc", min: 0, max: MAX_SCORE_VALUE, precision: 0 },
      }),
    );
  }
  if (options?.fallbackToMain === true) {
    return resolved.boards[0] ?? null;
  }
  return null;
}

export function computeKda(kills, deaths, assists = 0) {
  if (
    typeof kills !== "number" || !Number.isFinite(kills) || kills < 0 ||
    typeof deaths !== "number" || !Number.isFinite(deaths) || deaths < 0 ||
    typeof assists !== "number" || !Number.isFinite(assists) || assists < 0
  ) {
    throw new RangeError("kills, deaths, and assists must be non-negative finite numbers.");
  }
  const value = (kills + assists) / Math.max(1, deaths);
  return value === 0 ? 0 : value;
}

export function computeWinRate(wins, losses, draws = 0) {
  if (
    typeof wins !== "number" || !Number.isFinite(wins) || wins < 0 ||
    typeof losses !== "number" || !Number.isFinite(losses) || losses < 0 ||
    typeof draws !== "number" || !Number.isFinite(draws) || draws < 0
  ) {
    throw new RangeError("wins, losses, and draws must be non-negative finite numbers.");
  }
  const total = wins + losses + draws;
  if (total === 0) return 0;
  const rate = wins / total;
  return rate === 0 ? 0 : rate;
}

export function computeEloUpdate({
  ratingA = DEFAULT_ELO_RATING,
  ratingB = DEFAULT_ELO_RATING,
  outcomeA,
  kFactor = DEFAULT_ELO_K_FACTOR,
} = {}) {
  if (typeof ratingA !== "number" || !Number.isFinite(ratingA) || ratingA < 0 || ratingA > 10000) {
    throw new RangeError("ratingA must be a finite number in [0, 10000].");
  }
  if (typeof ratingB !== "number" || !Number.isFinite(ratingB) || ratingB < 0 || ratingB > 10000) {
    throw new RangeError("ratingB must be a finite number in [0, 10000].");
  }
  if (typeof kFactor !== "number" || !Number.isFinite(kFactor) || kFactor <= 0 || kFactor > 256) {
    throw new RangeError("kFactor must be a finite number in (0, 256].");
  }
  let scoreA;
  if (outcomeA === "win") scoreA = 1;
  else if (outcomeA === "draw") scoreA = 0.5;
  else if (outcomeA === "loss") scoreA = 0;
  else if (typeof outcomeA === "number" && Number.isFinite(outcomeA) && outcomeA >= 0 && outcomeA <= 1) {
    scoreA = outcomeA;
  } else {
    throw new RangeError("outcomeA must be 'win', 'loss', 'draw', or a finite number in [0, 1].");
  }
  const expectedA = 1 / (1 + Math.pow(10, (ratingB - ratingA) / 400));
  const expectedB = 1 - expectedA;
  const rawDeltaA = Math.round(kFactor * (scoreA - expectedA) * 100) / 100;
  const deltaA = rawDeltaA === 0 ? 0 : rawDeltaA;
  const deltaB = deltaA === 0 ? 0 : -deltaA;
  const clampElo = (v) => {
    const rounded = Math.round(v * 100) / 100;
    const clamped = Math.max(MIN_ELO_RATING, Math.min(MAX_ELO_RATING, rounded));
    return clamped === 0 ? 0 : clamped;
  };
  return Object.freeze({
    ratingA: clampElo(ratingA + deltaA),
    ratingB: clampElo(ratingB + deltaB),
    deltaA,
    deltaB,
    expectedA,
    expectedB,
    outcomeA: scoreA,
    kFactor,
  });
}

function normalizeZero(n) {
  return n === 0 ? 0 : n;
}

const CANONICAL_NON_NEGATIVE_METRICS = new Set([
  "kills",
  "deaths",
  "assists",
  "wins",
  "losses",
  "draws",
  "kda",
  "winRate",
  "laps",
  "coins",
  "moves",
  "frames",
  "timeMs",
  "bestLapMs",
  "completionPct",
]);

export function validateMetrics(metrics, boardSpec = DEFAULT_MAIN_BOARD, options = {}) {
  const errors = [];
  let snap;
  try {
    snap = snapshotPlainValue(metrics, 3, 128);
  } catch (err) {
    return { ok: false, errors: Object.freeze([err.message]) };
  }
  if (!snap || typeof snap !== "object" || Array.isArray(snap)) {
    return { ok: false, errors: Object.freeze(["metrics must be a plain object."]) };
  }
  const keys = Object.keys(snap);
  if (keys.length > 32) {
    return { ok: false, errors: Object.freeze(["metrics may contain at most 32 keys."]) };
  }
  const maxBytes = typeof options?.maxBytes === "number" && options.maxBytes > 0 ? options.maxBytes : 4096;
  const schema = boardSpec?.metricsSchema && typeof boardSpec.metricsSchema === "object"
    ? boardSpec.metricsSchema
    : SCORE_METRICS_SCHEMA;
  const extraAllowed = new Set();
  if (typeof boardSpec?.primaryMetric?.key === "string") extraAllowed.add(boardSpec.primaryMetric.key);
  if (Array.isArray(boardSpec?.tiebreakers)) {
    for (const tb of boardSpec.tiebreakers) {
      if (typeof tb?.key === "string") extraAllowed.add(tb.key);
    }
  }

  const clean = Object.create(null);
  for (const key of keys) {
    if (!METRIC_KEY_RE.test(key) || isDangerousKey(key)) {
      errors.push(`Invalid metric key "${key}".`);
      continue;
    }
    const rawVal = snap[key];
    const hasFieldDef = Object.hasOwn(schema, key);
    if (!hasFieldDef && !extraAllowed.has(key) && options?.allowExtra !== true) {
      errors.push(`Unknown metric key "${key}".`);
      continue;
    }
    const def = hasFieldDef
      ? schema[key]
      : CANONICAL_NON_NEGATIVE_METRICS.has(key)
        ? {
            type: "number",
            min: 0,
            max: key === "completionPct" ? 100 : key === "winRate" ? 1 : MAX_SCORE_VALUE,
          }
        : {
            type: Array.isArray(rawVal) ? "number_array" : typeof rawVal === "boolean" ? "boolean" : typeof rawVal === "string" ? "string" : "number",
            min: -MAX_SCORE_VALUE,
            max: MAX_SCORE_VALUE,
            maxLength: 64,
          };

    if (def.type === "number" || def.type === "integer") {
      if (typeof rawVal !== "number" || !Number.isFinite(rawVal)) {
        errors.push(`Metric "${key}" must be a finite number.`);
        continue;
      }
      if (def.type === "integer" && !Number.isSafeInteger(rawVal)) {
        errors.push(`Metric "${key}" must be an integer.`);
        continue;
      }
      const min = def.min ?? -MAX_SCORE_VALUE;
      const max = def.max ?? MAX_SCORE_VALUE;
      if (rawVal < min || rawVal > max) {
        errors.push(`Metric "${key}" out of range [${min}, ${max}].`);
        continue;
      }
      clean[key] = normalizeZero(rawVal);
    } else if (def.type === "boolean") {
      if (typeof rawVal !== "boolean") {
        errors.push(`Metric "${key}" must be a boolean.`);
        continue;
      }
      clean[key] = rawVal;
    } else if (def.type === "string") {
      if (!isSafeLabel(rawVal, 64)) {
        errors.push(`Metric "${key}" must be a clean string (1..64 chars).`);
        continue;
      }
      clean[key] = rawVal.trim();
    } else if (def.type === "number_array") {
      const maxLen = def.maxLength ?? 64;
      if (!Array.isArray(rawVal) || rawVal.length > maxLen) {
        errors.push(`Metric "${key}" must be an array of at most ${maxLen} finite numbers.`);
        continue;
      }
      const min = def.min ?? 0;
      const max = def.max ?? MAX_SCORE_VALUE;
      const arr = [];
      let arrBad = false;
      for (let i = 0; i < rawVal.length; i++) {
        const el = rawVal[i];
        if (typeof el !== "number" || !Number.isFinite(el) || el < min || el > max) {
          errors.push(`Metric "${key}[${i}]" is invalid.`);
          arrBad = true;
          break;
        }
        arr.push(normalizeZero(el));
      }
      if (!arrBad) clean[key] = arr;
    }
  }

  if (errors.length > 0) {
    return { ok: false, errors: Object.freeze(errors) };
  }

  const isNonNegFinite = (v) => typeof v === "number" && Number.isFinite(v) && v >= 0;
  // Auto-derive KDA and winRate only when source fields are non-negative finite numbers.
  if (
    !Object.hasOwn(clean, "kda") &&
    Object.hasOwn(clean, "kills") &&
    Object.hasOwn(clean, "deaths") &&
    isNonNegFinite(clean.kills) &&
    isNonNegFinite(clean.deaths) &&
    (clean.assists === undefined || isNonNegFinite(clean.assists)) &&
    (Object.hasOwn(schema, "kda") || options?.allowExtra === true)
  ) {
    const kda = Math.round(computeKda(clean.kills, clean.deaths, clean.assists ?? 0) * 100) / 100;
    clean.kda = normalizeZero(kda);
  }
  if (
    !Object.hasOwn(clean, "winRate") &&
    Object.hasOwn(clean, "wins") &&
    Object.hasOwn(clean, "losses") &&
    isNonNegFinite(clean.wins) &&
    isNonNegFinite(clean.losses) &&
    (clean.draws === undefined || isNonNegFinite(clean.draws)) &&
    (Object.hasOwn(schema, "winRate") || options?.allowExtra === true)
  ) {
    const wr = Math.round(computeWinRate(clean.wins, clean.losses, clean.draws ?? 0) * 10000) / 10000;
    clean.winRate = normalizeZero(wr);
  }

  const plainOut = {};
  for (const k of Object.keys(clean)) plainOut[k] = clean[k];
  const serialized = JSON.stringify(plainOut);
  if (serialized.length > maxBytes) {
    return { ok: false, errors: Object.freeze([`metrics payload exceeds ${maxBytes} bytes.`]) };
  }

  return { ok: true, metrics: deepFreeze(plainOut) };
}

function readOwnNumericOrBool(obj, key) {
  if (!obj || typeof obj !== "object" || isDangerousKey(key)) return null;
  if (!Object.hasOwn(obj, key)) return null;
  const val = obj[key];
  if (typeof val === "number" && Number.isFinite(val)) return normalizeZero(val);
  if (typeof val === "boolean") return val ? 1 : 0;
  return null;
}

export function extractPrimaryScore(metricsOrEntry, boardSpec = DEFAULT_MAIN_BOARD) {
  const pm = boardSpec?.primaryMetric ?? DEFAULT_MAIN_BOARD.primaryMetric;
  const key = typeof pm?.key === "string" && !isDangerousKey(pm.key) ? pm.key : "score";
  const min = typeof pm?.min === "number" && Number.isFinite(pm.min) ? pm.min : 0;
  const max = typeof pm?.max === "number" && Number.isFinite(pm.max) ? pm.max : MAX_SCORE_VALUE;

  let value = null;
  if (typeof metricsOrEntry === "number") {
    value = Number.isFinite(metricsOrEntry) ? normalizeZero(metricsOrEntry) : null;
  } else if (metricsOrEntry && typeof metricsOrEntry === "object") {
    const hasExplicitOwned = (obj, k) =>
      Boolean(obj && typeof obj === "object" && !isDangerousKey(k) && Object.hasOwn(obj, k) && obj[k] !== undefined);
    const metricsObj =
      metricsOrEntry.metrics && typeof metricsOrEntry.metrics === "object"
        ? metricsOrEntry.metrics
        : metricsOrEntry;
    value = readOwnNumericOrBool(metricsObj, key);
    if (value === null && hasExplicitOwned(metricsObj, key)) {
      return null;
    }
    if (value === null && metricsObj !== metricsOrEntry) {
      value = readOwnNumericOrBool(metricsOrEntry, key);
      if (value === null && hasExplicitOwned(metricsOrEntry, key)) {
        return null;
      }
    }
    if (value === null && key === "kda") {
      const k = readOwnNumericOrBool(metricsObj, "kills");
      const d = readOwnNumericOrBool(metricsObj, "deaths");
      const a = readOwnNumericOrBool(metricsObj, "assists") ?? 0;
      if (k !== null && d !== null && k >= 0 && d >= 0 && a >= 0) {
        value = normalizeZero(computeKda(k, d, a));
      }
    }
    if (value === null && key === "winRate") {
      const w = readOwnNumericOrBool(metricsObj, "wins");
      const l = readOwnNumericOrBool(metricsObj, "losses");
      const dr = readOwnNumericOrBool(metricsObj, "draws") ?? 0;
      if (w !== null && l !== null && w >= 0 && l >= 0 && dr >= 0) {
        value = normalizeZero(computeWinRate(w, l, dr));
      }
    }
    if (value === null && Object.hasOwn(metricsOrEntry, "score") && typeof metricsOrEntry.score === "number" && Number.isFinite(metricsOrEntry.score)) {
      value = normalizeZero(metricsOrEntry.score);
    }
  }

  if (value === null || !Number.isFinite(value) || value < min || value > max) return null;
  return normalizeZero(value);
}

function readTiebreakerValue(entry, key) {
  if (!entry || typeof entry !== "object" || isDangerousKey(key)) return null;
  const fromMetrics = entry.metrics && typeof entry.metrics === "object"
    ? readOwnNumericOrBool(entry.metrics, key)
    : null;
  if (fromMetrics !== null) return fromMetrics;
  return readOwnNumericOrBool(entry, key);
}

function cmpStr(a, b) {
  return a < b ? -1 : a > b ? 1 : 0;
}

function normUpdatedAt(value) {
  return typeof value === "number" && Number.isFinite(value) && value >= 0
    ? normalizeZero(value)
    : Number.MAX_SAFE_INTEGER;
}

export function compareBoardEntries(a, b, boardSpec = DEFAULT_MAIN_BOARD, options = {}) {
  const dir = boardSpec?.direction === "asc" ? "asc" : "desc";
  if (options?.groupByTier === true) {
    const ta = verificationTierRank(normalizeVerificationTier(a?.verificationTier, a?.trust));
    const tb = verificationTierRank(normalizeVerificationTier(b?.verificationTier, b?.trust));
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
  }

  const sa = extractPrimaryScore(a, boardSpec);
  const sb = extractPrimaryScore(b, boardSpec);
  if (sa === null || sb === null) {
    if (sa !== sb) return sa !== null ? -1 : 1;
  } else if (sa !== sb) {
    return dir === "asc" ? sa - sb : sb - sa;
  }

  const tiebreakers = Array.isArray(boardSpec?.tiebreakers) ? boardSpec.tiebreakers : [];
  for (let i = 0; i < tiebreakers.length; i++) {
    const tb = tiebreakers[i];
    if (!tb || typeof tb.key !== "string") continue;
    const va = readTiebreakerValue(a, tb.key);
    const vb = readTiebreakerValue(b, tb.key);
    if (va === null && vb === null) continue;
    if (va === null) return 1;
    if (vb === null) return -1;
    if (va !== vb) return tb.direction === "asc" ? va - vb : vb - va;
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
  c = cmpStr(String(a?.scope ?? ""), String(b?.scope ?? ""));
  if (c !== 0) return c;
  return cmpStr(String(a?.boardId ?? DEFAULT_BOARD_ID), String(b?.boardId ?? DEFAULT_BOARD_ID));
}

export function isBetterScore(candidate, current, boardSpec = DEFAULT_MAIN_BOARD) {
  const dir = boardSpec?.direction === "asc" ? "asc" : "desc";
  const cVal = extractPrimaryScore(candidate, boardSpec);
  if (cVal === null) return false;
  if (current === null || current === undefined) return true;
  const pVal = extractPrimaryScore(current, boardSpec);
  if (pVal === null) return true;
  if (cVal !== pVal) {
    return dir === "asc" ? cVal < pVal : cVal > pVal;
  }
  const tiebreakers = Array.isArray(boardSpec?.tiebreakers) ? boardSpec.tiebreakers : [];
  for (let i = 0; i < tiebreakers.length; i++) {
    const tb = tiebreakers[i];
    if (!tb || typeof tb.key !== "string") continue;
    const va = readTiebreakerValue(candidate, tb.key);
    const vb = readTiebreakerValue(current, tb.key);
    if (va === null && vb === null) continue;
    if (va === null) return false;
    if (vb === null) return true;
    if (va !== vb) return tb.direction === "asc" ? va < vb : va > vb;
  }
  return false;
}

export function formatMetricValue(value, metricSpec = null) {
  if (typeof value !== "number" || !Number.isFinite(value)) return "—";
  const unit = metricSpec?.unit ?? "points";
  const rawPrecision = Number.isInteger(metricSpec?.precision) ? metricSpec.precision : 0;
  const precision = Math.max(0, Math.min(6, rawPrecision));
  if (unit === "ms") {
    const absMs = Math.max(0, Math.round(value));
    if (absMs >= 60000) {
      const mins = Math.floor(absMs / 60000);
      const secs = Math.floor((absMs % 60000) / 1000);
      const rem = absMs % 1000;
      return `${mins}:${String(secs).padStart(2, "0")}.${String(rem).padStart(3, "0")}`;
    }
    return `${(absMs / 1000).toFixed(3)}s`;
  }
  if (unit === "pct") return `${value.toFixed(precision || 1)}%`;
  if (unit === "ratio") return `${(value * 100).toFixed(1)}%`;
  if (unit === "kda") return value.toFixed(precision || 2);
  if (unit === "elo") return String(Math.round(value));
  if (unit === "frames") return `${Math.round(value)}f`;
  if (unit === "moves") return `${Math.round(value)} moves`;
  if (unit === "points") {
    return precision > 0
      ? value.toLocaleString("en-US", { minimumFractionDigits: precision, maximumFractionDigits: precision })
      : Math.round(value).toLocaleString("en-US");
  }
  return precision > 0 ? value.toFixed(precision) : String(Math.round(value));
}

// Per-difficulty, per-aspect/scale, and cross-difficulty global comparability helpers.
export const DIFFICULTY_BOARD_PREFIX = "diff:";
export const DEFAULT_DIFFICULTY_LEVELS = Object.freeze(["easy", "normal", "hard"]);
export const DEFAULT_ASPECT_PRESETS = Object.freeze(["1x1", "3x2", "16x9", "9x16"]);
export const DEFAULT_SCALE_PRESETS = Object.freeze(["compact", "standard", "large"]);

export const DEFAULT_DIFFICULTY_MULTIPLIERS = Object.freeze(
  Object.assign(Object.create(null), {
    easy: 1,
    normal: 1,
    hard: 1,
  }),
);

function normalizeSlugToken(raw, fallback) {
  if (typeof raw !== "string") return fallback;
  const cleaned = raw.trim().toLowerCase().replace(/:/g, "x").replace(/[^a-z0-9_.-]+/g, "-").replace(/^-+|-+$/g, "");
  return cleaned || fallback;
}

export function difficultyBoardId(difficulty = "normal") {
  const token = normalizeSlugToken(String(difficulty ?? "normal"), "normal");
  const candidate = `${DIFFICULTY_BOARD_PREFIX}${token}`;
  return isValidBoardId(candidate) ? candidate : `${DIFFICULTY_BOARD_PREFIX}normal`;
}

export function aspectScaleBoardId(aspect = "3x2", scale = "standard") {
  const a = normalizeSlugToken(String(aspect ?? "3x2"), "3x2");
  const s = normalizeSlugToken(String(scale ?? "standard"), "standard");
  const candidate = `aspect:${a}:scale:${s}`;
  return isValidBoardId(candidate) ? candidate : "aspect:3x2:scale:standard";
}

export function parseBoardDimensions(boardId) {
  if (typeof boardId !== "string" || !boardId) return { difficulty: null, aspect: null, scale: null };
  const combinedMatch = boardId.match(/^diff:([a-z0-9_.-]+):aspect:([a-z0-9_.-]+):scale:([a-z0-9_.-]+)$/i);
  if (combinedMatch) {
    return {
      difficulty: combinedMatch[1].toLowerCase(),
      aspect: combinedMatch[2].toLowerCase(),
      scale: combinedMatch[3].toLowerCase(),
    };
  }
  const diffMatch = boardId.match(/^diff:([a-z0-9_.-]+)$/i);
  if (diffMatch) return { difficulty: diffMatch[1].toLowerCase(), aspect: null, scale: null };
  const aspectMatch = boardId.match(/^aspect:([a-z0-9_.-]+):scale:([a-z0-9_.-]+)$/i);
  if (aspectMatch) return { difficulty: null, aspect: aspectMatch[1].toLowerCase(), scale: aspectMatch[2].toLowerCase() };
  return { difficulty: null, aspect: null, scale: null };
}

/**
 * Normalizes a raw score onto a global-comparable scale.
 * Defaults to multiplier = 1 (preferring games whose harder difficulties
 * naturally score faster via density/wave/combo bonuses). When a legacy board
 * spec provides `scoreMultiplier`, it is applied cleanly and clamped safely.
 */
export function normalizeGlobalScore(rawScore, boardSpecOrMultiplier = null) {
  if (typeof rawScore !== "number" || !Number.isFinite(rawScore)) return null;
  let multiplier = 1;
  if (typeof boardSpecOrMultiplier === "number" && Number.isFinite(boardSpecOrMultiplier) && boardSpecOrMultiplier > 0) {
    multiplier = boardSpecOrMultiplier;
  } else if (
    boardSpecOrMultiplier &&
    typeof boardSpecOrMultiplier === "object" &&
    typeof boardSpecOrMultiplier.scoreMultiplier === "number" &&
    Number.isFinite(boardSpecOrMultiplier.scoreMultiplier) &&
    boardSpecOrMultiplier.scoreMultiplier > 0
  ) {
    multiplier = boardSpecOrMultiplier.scoreMultiplier;
  }
  const clamped = Math.min(multiplier, 100);
  const scaled = Math.round(rawScore * clamped);
  return Number.isFinite(scaled) ? normalizeZero(scaled) : null;
}

/**
 * Projects entries from multiple per-difficulty / per-version / per-aspect boards
 * (e.g., `v1/easy` and `v42/hard`) into a single comparable global ranking array.
 * Entries whose board spec explicitly sets `globalComparable: false` are excluded.
 */
export function buildGlobalProjection(entries, specsByBoardId = null, options = {}) {
  const direction = options?.direction === "asc" ? "asc" : "desc";
  const lookupSpec = (boardId) => {
    if (!specsByBoardId || !boardId) return null;
    if (specsByBoardId instanceof Map) return specsByBoardId.get(boardId) ?? null;
    if (typeof specsByBoardId === "object" && Object.hasOwn(specsByBoardId, boardId)) {
      return specsByBoardId[boardId];
    }
    return null;
  };
  const dedupeByPlayer = options?.dedupeByPlayer !== false;
  const projected = [];

  for (const entry of Array.isArray(entries) ? entries : []) {
    if (!entry || typeof entry !== "object") continue;
    const sourceBoardId = String(entry.boardId ?? entry.board_id ?? DEFAULT_BOARD_ID);
    const spec = lookupSpec(sourceBoardId);
    if (spec && spec.globalComparable === false) continue;

    const rawScore = typeof entry.rawScore === "number" && Number.isFinite(entry.rawScore)
      ? entry.rawScore
      : typeof entry.score === "number" && Number.isFinite(entry.score)
        ? entry.score
        : null;
    if (rawScore === null) continue;

    const multiplier = typeof spec?.scoreMultiplier === "number" && Number.isFinite(spec.scoreMultiplier) && spec.scoreMultiplier > 0
      ? spec.scoreMultiplier
      : typeof entry.scoreMultiplier === "number" && Number.isFinite(entry.scoreMultiplier) && entry.scoreMultiplier > 0
        ? entry.scoreMultiplier
        : 1;
    const globalScore = normalizeGlobalScore(rawScore, multiplier);
    if (globalScore === null) continue;

    const dims = parseBoardDimensions(sourceBoardId);
    projected.push({
      ...entry,
      sourceBoardId,
      rawScore: normalizeZero(rawScore),
      scoreMultiplier: multiplier,
      globalScore,
      scoringMode: spec?.scoringMode ?? (multiplier !== 1 ? "multiplier" : "faster_on_hard"),
      difficulty: entry.difficulty ?? dims.difficulty ?? null,
      aspect: entry.aspect ?? dims.aspect ?? null,
      scale: entry.scale ?? dims.scale ?? null,
    });
  }

  projected.sort((a, b) => {
    if (a.globalScore !== b.globalScore) {
      return direction === "asc" ? a.globalScore - b.globalScore : b.globalScore - a.globalScore;
    }
    const ua = normUpdatedAt(a.updatedAt ?? a.updated_at);
    const ub = normUpdatedAt(b.updatedAt ?? b.updated_at);
    if (ua !== ub) return ua - ub;
    let c = cmpStr(String(a.playerId ?? a.id ?? ""), String(b.playerId ?? b.id ?? ""));
    if (c !== 0) return c;
    c = cmpStr(String(a.cohort ?? ""), String(b.cohort ?? ""));
    if (c !== 0) return c;
    return cmpStr(String(a.sourceBoardId), String(b.sourceBoardId));
  });

  if (!dedupeByPlayer) {
    return projected.map((row, idx) => ({ ...row, rank: idx + 1 }));
  }
  const seen = new Set();
  const out = [];
  for (const row of projected) {
    const pid = String(row.playerId ?? row.id ?? "");
    if (pid && seen.has(pid)) continue;
    if (pid) seen.add(pid);
    out.push({ ...row, rank: out.length + 1 });
  }
  return out;
}
