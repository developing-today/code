import test from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import {
  BOARD_CATEGORIES,
  BOARD_ID_RE,
  BOARD_SPEC_SCHEMA,
  BUILTIN_APP_BOARD_SPECS,
  DEFAULT_BOARD_ID,
  DEFAULT_ELO_K_FACTOR,
  DEFAULT_ELO_RATING,
  DEFAULT_VERIFIED_TIERS,
  GENRE_PRESETS,
  KNOWN_VM_SYSTEM_IDS,
  MAX_APP_SCOPE_LENGTH,
  MAX_ELO_RATING,
  MAX_SCORE_VALUE,
  METRIC_UNITS,
  MIN_ELO_RATING,
  SORT_DIRECTIONS,
  VERIFICATION_TIERS,
  VERIFICATION_TIER_RANK,
  VM_BOARD_TEMPLATES,
  adaptWatchBoardToSpec,
  compareBoardEntries,
  computeEloUpdate,
  computeKda,
  computeWinRate,
  extractPrimaryScore,
  formatMetricValue,
  getBoardSpec,
  isBetterScore,
  isPoolExcludedScope,
  isValidAppScope,
  isValidBoardId,
  isVerifiedTier,
  listBoardSpecs,
  normalizeVerificationTier,
  resolveAppBoardSpecs,
  validateBoardSpec,
  validateMetrics,
  verificationTierRank,
  verificationTierToLegacyTrust,
} from "../src/board-specs.mjs";
import { BUILTIN_SYSTEMS } from "../platforms/system-registry.mjs";
import { POOL_EXCLUDED_IDS } from "../src/pool-id.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "../../..");

function rngFrom(seed) {
  let state = seed >>> 0;
  return () => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return state / 0x100000000;
  };
}

test("oracle: board-specs.mjs is zero-import pure ESM and deep-freezes exported constants", () => {
  const src = readFileSync(resolve(here, "../src/board-specs.mjs"), "utf8");
  assert.equal(/^\s*import\s/m.test(src), false, "board-specs.mjs must have zero imports for direct browser staging");
  assert.equal(BOARD_SPEC_SCHEMA, "id.board-spec/v1");
  assert.equal(DEFAULT_BOARD_ID, "main");
  assert.equal(MAX_SCORE_VALUE, 1e9);
  assert.equal(DEFAULT_ELO_RATING, 1200);
  assert.equal(DEFAULT_ELO_K_FACTOR, 32);
  assert.equal(MIN_ELO_RATING, 100);
  assert.equal(MAX_ELO_RATING, 4000);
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
  assert.deepEqual(SORT_DIRECTIONS, ["desc", "asc"]);
  assert.ok(BOARD_CATEGORIES.includes("time_trial"));
  assert.ok(BOARD_CATEGORIES.includes("level_progress"));
  assert.ok(BOARD_CATEGORIES.includes("match_competitive"));
  assert.ok(METRIC_UNITS.includes("ms") && METRIC_UNITS.includes("elo") && METRIC_UNITS.includes("kda"));
  assert.equal(Object.isFrozen(VERIFICATION_TIERS), true);
  assert.equal(Object.isFrozen(DEFAULT_VERIFIED_TIERS), true);
  assert.equal(Object.isFrozen(VERIFICATION_TIER_RANK), true);
  assert.equal(Object.isFrozen(GENRE_PRESETS), true);
  assert.equal(Object.isFrozen(GENRE_PRESETS.time_trial.primaryMetric), true);
  assert.equal(Object.isFrozen(BUILTIN_APP_BOARD_SPECS), true);
  assert.equal(Object.isFrozen(VM_BOARD_TEMPLATES), true);
  assert.equal(Object.isFrozen(KNOWN_VM_SYSTEM_IDS), true);
  assert.ok(BOARD_ID_RE instanceof RegExp);
});

test("oracle: verification tier classification, normalization, ranking, and legacy trust mapping fail closed", () => {
  for (const tier of DEFAULT_VERIFIED_TIERS) {
    assert.equal(isVerifiedTier(tier), true);
    assert.equal(normalizeVerificationTier(tier), tier);
  }
  assert.equal(isVerifiedTier("self_reported"), false);
  assert.equal(isVerifiedTier("offline"), false);
  assert.equal(isVerifiedTier("audited"), false);
  assert.equal(isVerifiedTier("verified"), false);
  assert.equal(isVerifiedTier(null), false);
  assert.equal(isVerifiedTier(undefined), false);
  assert.equal(isVerifiedTier("__proto__"), false);
  assert.equal(isVerifiedTier({}), false);

  assert.equal(normalizeVerificationTier(null, "audited"), "verified_roc");
  assert.equal(normalizeVerificationTier(null, "verified"), "verified_roc");
  assert.equal(normalizeVerificationTier(null, "verified", { isVm: true }), "verified_replay");
  assert.equal(normalizeVerificationTier(null, "self_reported"), "self_reported");
  assert.equal(normalizeVerificationTier(null, "offline"), "self_reported");
  assert.equal(normalizeVerificationTier("  VERIFIED_RAM_WATCH  "), "verified_ram_watch");
  assert.equal(normalizeVerificationTier("bogus_tier", "also_bogus"), "self_reported");
  assert.equal(normalizeVerificationTier("__proto__"), "self_reported");
  assert.equal(normalizeVerificationTier(123, null), "self_reported");

  assert.equal(verificationTierRank("verified_roc"), 0);
  assert.equal(verificationTierRank("verified_replay"), 1);
  assert.equal(verificationTierRank("verified_ram_watch"), 2);
  assert.equal(verificationTierRank("verified_host_abi"), 3);
  assert.equal(verificationTierRank("self_reported"), 4);
  assert.equal(verificationTierRank("unknown"), 99);
  assert.equal(verificationTierRank("__proto__"), 99);

  assert.equal(verificationTierToLegacyTrust("verified_roc", { live: true }), "audited");
  assert.equal(verificationTierToLegacyTrust("verified_roc", { live: false }), "verified");
  assert.equal(verificationTierToLegacyTrust("verified_replay"), "verified");
  assert.equal(verificationTierToLegacyTrust("verified_ram_watch"), "verified");
  assert.equal(verificationTierToLegacyTrust("verified_host_abi"), "verified");
  assert.equal(verificationTierToLegacyTrust("self_reported"), "self_reported");
  assert.equal(verificationTierToLegacyTrust("self_reported", { offline: true }), "offline");
  assert.equal(verificationTierToLegacyTrust("unknown"), "self_reported");
});

test("oracle: BUILTIN_APP_BOARD_SPECS only references real apps, covers all 25 VMs, and hard-excludes Pool", () => {
  const bundledOrSuperIds = new Set(["wake-rush", "driftline", "lanterns", "rally"]);
  assert.ok(BUILTIN_APP_BOARD_SPECS.size >= 40, "expected >=40 real built-in multi-board specs");
  for (const [appId, boards] of BUILTIN_APP_BOARD_SPECS.entries()) {
    if (!bundledOrSuperIds.has(appId)) {
      const manifestPath = resolve(repoRoot, "pkgs/id/apps", appId, "app.toml");
      assert.equal(existsSync(manifestPath), true, `BUILTIN_APP_BOARD_SPECS entry "${appId}" must exist at ${manifestPath}`);
    }
    assert.ok(Array.isArray(boards) && boards.length >= 1, `boards non-empty for ${appId}`);
    for (const b of boards) {
      const res = validateBoardSpec(b);
      assert.equal(res.ok, true, `invalid built-in spec ${appId}/${b.boardId}: ${res.errors?.join(", ")}`);
    }
  }

  // Exact 1-to-1 match with all 25 VMs in platforms/system-registry.mjs
  const registryIds = BUILTIN_SYSTEMS.map((s) => s.systemId).sort();
  assert.deepEqual([...KNOWN_VM_SYSTEM_IDS].sort(), registryIds);
  assert.equal(KNOWN_VM_SYSTEM_IDS.length, 25);
  for (const sysId of KNOWN_VM_SYSTEM_IDS) {
    const resolved = resolveAppBoardSpecs(`${sysId}/sample-cart`, { systemId: sysId });
    assert.equal(resolved.excluded, false);
    assert.ok(resolved.boards.length >= 2, `expected multi-board template for VM ${sysId}`);
    for (const b of resolved.boards) {
      assert.equal(validateBoardSpec(b).ok, true, `VM template board invalid for ${sysId}/${b.boardId}`);
    }
  }
  assert.equal(VM_BOARD_TEMPLATES.size, 7);

  // Hard Pool exclusion parity with src/pool-id.mjs
  const obfuscatedPool = [
    ...POOL_EXCLUDED_IDS,
    "POOL",
    "Super-Backroom-Pool",
    "p%6f%6fl",
    "pool\u200b",
    "super_backroom_pool",
    "bad%ZZencoding",
  ];
  for (const p of obfuscatedPool) {
    assert.equal(isPoolExcludedScope(p), true, `expected Pool excluded for ${JSON.stringify(p)}`);
    const res = resolveAppBoardSpecs(p);
    assert.equal(res.excluded, true);
    assert.equal(res.reason, "pool_has_no_score");
    assert.deepEqual(res.boards, []);
    assert.deepEqual(listBoardSpecs(p), []);
    assert.equal(getBoardSpec(p, "main"), null);
  }
  // Pool-chemistry is NOT Pool!
  assert.equal(isPoolExcludedScope("pool-chemistry"), false);
  assert.equal(resolveAppBoardSpecs("pool-chemistry").excluded, false);
});

test("oracle: boardId validation, dynamic synthesis, prototype-pollution & TOCTOU rejection", () => {
  const validIds = [
    "main",
    "any_percent",
    "min-moves",
    "level:1",
    "level:1-1",
    "level:signal-bell",
    "track:oval:lap",
    "track:oval:race",
    "track:bay-1:race",
    "mode:pacifism",
    "mode:shepard",
    "match:elo",
    "match:kda",
    "match:wl",
    "a:b:c:d:e",
    "diff:hard:aspect:16x9:scale:large",
  ];
  for (const id of validIds) {
    assert.equal(isValidBoardId(id), true, `expected valid boardId: ${id}`);
  }

  const invalidIds = [
    "",
    null,
    undefined,
    123,
    "../main",
    "level:..",
    "__proto__",
    "level:__proto__",
    "track:constructor:lap",
    "track:prototype:race",
    "Main",
    "a".repeat(65),
    "a:b:c:d:e:f:g",
    "level:",
    ":main",
    "bad space",
  ];
  for (const id of invalidIds) {
    assert.equal(isValidBoardId(id), false, `expected invalid boardId: ${String(id)}`);
    if (id === "" || id === null || id === undefined) {
      assert.equal(getBoardSpec("stunt-bike-trials", id)?.boardId, "main");
    } else {
      assert.equal(getBoardSpec("stunt-bike-trials", id), null);
    }
  }

  // Dynamic synthesis for arbitrary apps
  const lapSpec = getBoardSpec("any-custom-app", "track:monza:lap");
  assert.equal(lapSpec.direction, "asc");
  assert.equal(lapSpec.primaryMetric.key, "bestLapMs");
  const lvlSpec = getBoardSpec("any-custom-app", "level:3-2");
  assert.equal(lvlSpec.boardId, "level:3-2");
  assert.equal(lvlSpec.category, "level_progress");
  const kdaSpec = getBoardSpec("any-custom-app", "match:kda");
  assert.equal(kdaSpec.primaryMetric.key, "kda");
  assert.equal(getBoardSpec("any-custom-app", "unknown-unregistered"), null);
  assert.equal(getBoardSpec("any-custom-app", "unknown-unregistered", { allowCustomBoardId: true }).boardId, "unknown-unregistered");

  // Prototype pollution & TOCTOU accessor attacks rejected
  const protoPayload = JSON.parse('{"__proto__":{"polluted":true},"score":100}');
  assert.equal(validateMetrics(protoPayload, getBoardSpec("bricks", "main")).ok, false);
  assert.equal(validateBoardSpec(JSON.parse('{"boardId":"main","label":"X","primaryMetric":{"key":"score","unit":"points","direction":"desc"},"__proto__":{"x":1}}')).ok, false);

  let flips = 0;
  const toctouMetrics = {};
  Object.defineProperty(toctouMetrics, "score", {
    enumerable: true,
    get() {
      return flips++ === 0 ? 10 : 999999999999;
    },
  });
  assert.equal(validateMetrics(toctouMetrics, getBoardSpec("bricks", "main")).ok, false);

  const raceSpec = getBoardSpec("lantern-karts", "main");
  assert.equal(validateMetrics({ timeMs: 42150, bestLapMs: 13800, splitsMs: [14200, 13800, 14150], topSpeed: 185.5 }, raceSpec).ok, true);
  assert.equal(validateMetrics({ timeMs: NaN }, raceSpec).ok, false);
  assert.equal(validateMetrics({ timeMs: 100, splitsMs: new Array(65).fill(100) }, raceSpec).ok, false);
  assert.equal(validateMetrics({ timeMs: 100, unknownMetric: 1 }, raceSpec).ok, false);
  assert.equal(validateMetrics({ timeMs: 100, extraOk: 42 }, raceSpec, { allowExtra: true }).ok, true);

  // Auto-derivation of kda and winRate
  const matchSpec = getBoardSpec("vector-tank", "match:kda");
  const mVal = validateMetrics({ kills: 10, deaths: 2, assists: 4, wins: 3, losses: 1 }, matchSpec);
  assert.equal(mVal.ok, true);
  assert.equal(mVal.metrics.kda, 7);
  assert.equal(mVal.metrics.winRate, 0.75);
  assert.equal(extractPrimaryScore({ kills: 9, deaths: 3, assists: 3 }, matchSpec), 4);

  // Formatters
  assert.equal(formatMetricValue(65432, { unit: "ms" }), "1:05.432");
  assert.equal(formatMetricValue(42150, { unit: "ms" }), "42.150s");
  assert.equal(formatMetricValue(87.5, { unit: "pct", precision: 1 }), "87.5%");
  assert.equal(formatMetricValue(0.75, { unit: "ratio" }), "75.0%");
  assert.equal(formatMetricValue(2.333, { unit: "kda", precision: 2 }), "2.33");
  assert.equal(formatMetricValue(1216.4, { unit: "elo" }), "1216");
  assert.equal(formatMetricValue(142, { unit: "moves" }), "142 moves");
});

test("PBT oracle: compareBoardEntries strict weak ordering & isBetterScore antisymmetry over 250 random triples", () => {
  const rand = rngFrom(20261228);
  const specs = [
    getBoardSpec("stunt-bike-trials", "main"), // ASC timeMs + deaths ASC + bestLapMs ASC
    getBoardSpec("echo-spire", "main"), // DESC levelsCompleted + deaths ASC + timeMs ASC
    getBoardSpec("vector-tank", "match:kda"), // DESC kda + kills DESC + deaths ASC + wins DESC
    getBoardSpec("bricks", "main"), // DESC score + level DESC + timeMs ASC
  ];

  const makeEntry = (idx) => {
    const pickNull = () => rand() < 0.15;
    const score = pickNull() ? null : Math.floor(rand() * 12) * 10 + 10;
    const deaths = pickNull() ? undefined : Math.floor(rand() * 4);
    const timeMs = pickNull() ? undefined : (Math.floor(rand() * 8) + 1) * 1000;
    const bestLapMs = pickNull() ? undefined : (Math.floor(rand() * 6) + 1) * 500;
    const kills = Math.floor(rand() * 10);
    const wins = Math.floor(rand() * 5);
    const levelsCompleted = Math.floor(rand() * 12);
    const level = Math.floor(rand() * 10);
    return {
      playerId: `u-${String(idx % 7).padStart(64, "0")}`,
      cohort: "default",
      runId: `run_${idx}`,
      scope: "test",
      boardId: "main",
      updatedAt: Math.floor(rand() * 5) * 100,
      score,
      metrics: {
        ...(score !== null ? { score } : {}),
        ...(deaths !== undefined ? { deaths } : {}),
        ...(timeMs !== undefined ? { timeMs } : {}),
        ...(bestLapMs !== undefined ? { bestLapMs } : {}),
        kills,
        wins,
        levelsCompleted,
        level,
        kda: computeKda(kills, deaths ?? 1, 0),
      },
    };
  };

  for (const spec of specs) {
    const entries = Array.from({ length: 40 }, (_, i) => makeEntry(i));
    // Irreflexivity + isBetterScore strictness
    for (const a of entries) {
      assert.equal(compareBoardEntries(a, a, spec), 0);
      assert.equal(isBetterScore(a, a, spec), false);
    }
    // 250 random triples: antisymmetry + transitivity + isBetterScore antisymmetry
    for (let i = 0; i < 250; i++) {
      const a = entries[Math.floor(rand() * entries.length)];
      const b = entries[Math.floor(rand() * entries.length)];
      const c = entries[Math.floor(rand() * entries.length)];
      const ab = compareBoardEntries(a, b, spec);
      const ba = compareBoardEntries(b, a, spec);
      if (ab === 0) {
        assert.equal(ba, 0, `antisymmetry (0) failed on ${spec.boardId}`);
      } else {
        assert.equal(Math.sign(ab), -Math.sign(ba), `antisymmetry failed on ${spec.boardId}`);
      }
      if (ab <= 0 && compareBoardEntries(b, c, spec) <= 0) {
        assert.ok(compareBoardEntries(a, c, spec) <= 0, `transitivity failed on ${spec.boardId}`);
      }
      if (isBetterScore(a, b, spec)) {
        assert.equal(isBetterScore(b, a, spec), false, `isBetterScore antisymmetry failed on ${spec.boardId}`);
      }
    }
  }

  // Raw numeric isBetterScore checks
  const raceSpec = getBoardSpec("lantern-karts", "main");
  assert.equal(isBetterScore(12500, 14000, raceSpec), true);
  assert.equal(isBetterScore(15000, 14000, raceSpec), false);
  assert.equal(isBetterScore(14000, 14000, raceSpec), false);
  const scoreSpec = getBoardSpec("bricks", "main");
  assert.equal(isBetterScore(500, 400, scoreSpec), true);
  assert.equal(isBetterScore(300, 400, scoreSpec), false);
});

test("PBT oracle: Elo zero-sum conservation, symmetry, monotonicity & KDA/winRate bounds", () => {
  const rand = rngFrom(884422);
  // Equal draw => 0 delta
  const eqDraw = computeEloUpdate({ ratingA: 1200, ratingB: 1200, outcomeA: "draw" });
  assert.equal(eqDraw.deltaA, 0);
  assert.equal(eqDraw.deltaB, 0);
  assert.equal(eqDraw.ratingA, 1200);
  assert.equal(eqDraw.ratingB, 1200);

  for (let i = 0; i < 200; i++) {
    const rA = MIN_ELO_RATING + Math.floor(rand() * (MAX_ELO_RATING - MIN_ELO_RATING - 200)) + 100;
    const rB = MIN_ELO_RATING + Math.floor(rand() * (MAX_ELO_RATING - MIN_ELO_RATING - 200)) + 100;
    const outcome = [0, 0.5, 1][Math.floor(rand() * 3)];
    const u1 = computeEloUpdate({ ratingA: rA, ratingB: rB, outcomeA: outcome });
    const u2 = computeEloUpdate({ ratingA: rB, ratingB: rA, outcomeA: 1 - outcome });
    assert.equal(u1.deltaA + u1.deltaB, 0, "Elo delta must be zero-sum");
    assert.equal(u1.deltaA, u2.deltaB, "Elo must be symmetric under swap + flip");
    assert.ok(u1.ratingA >= MIN_ELO_RATING && u1.ratingA <= MAX_ELO_RATING);
    assert.ok(u1.ratingB >= MIN_ELO_RATING && u1.ratingB <= MAX_ELO_RATING);

    // Beating higher-rated opponent yields strictly more Elo than beating lower-rated opponent
    const beatLow = computeEloUpdate({ ratingA: 1500, ratingB: 1200, outcomeA: "win" });
    const beatHigh = computeEloUpdate({ ratingA: 1500, ratingB: 1800, outcomeA: "win" });
    assert.ok(beatHigh.deltaA > beatLow.deltaA);
  }

  // Clamp bounds
  assert.equal(computeEloUpdate({ ratingA: 100, ratingB: 1200, outcomeA: "loss" }).ratingA, MIN_ELO_RATING);
  assert.equal(computeEloUpdate({ ratingA: 4000, ratingB: 1200, outcomeA: "win" }).ratingA, MAX_ELO_RATING);

  // KDA & WinRate edge cases
  assert.equal(computeKda(5, 0, 3), 8);
  assert.equal(computeKda(0, 0, 0), 0);
  assert.equal(computeKda(10, 4, 2), 3);
  assert.throws(() => computeKda(-1, 1, 0), RangeError);
  assert.throws(() => computeKda(1, NaN, 0), RangeError);

  assert.equal(computeWinRate(0, 0, 0), 0);
  assert.equal(computeWinRate(3, 1, 0), 0.75);
  assert.equal(computeWinRate(1, 1, 2), 0.25);
  assert.throws(() => computeWinRate(-1, 0, 0), RangeError);
});

test("oracle: adaptWatchBoardToSpec bridges M1 id.vm-watch/v1 boards into validated frozen id.board-spec/v1 specs", () => {
  const zmScore = adaptWatchBoardToSpec({
    boardId: "main-score",
    label: "Zork Score",
    kind: "score",
    metric: "points",
    sort: "desc",
    tieBreakers: [{ ref: "moves", sort: "asc" }],
  });
  assert.equal(zmScore.schema, BOARD_SPEC_SCHEMA);
  assert.equal(zmScore.direction, "desc");
  assert.deepEqual(zmScore.tiebreakers, [{ key: "moves", direction: "asc" }]);
  assert.equal(Object.isFrozen(zmScore), true);

  const zmMoves = adaptWatchBoardToSpec({
    boardId: "min-moves-win",
    label: "Fewest Moves",
    kind: "completion",
    metric: "moves",
    sort: "asc",
    tieBreakers: [{ ref: "score", sort: "desc" }],
  });
  assert.equal(zmMoves.direction, "asc");
  assert.equal(zmMoves.primaryMetric.key, "moves");

  const lap = adaptWatchBoardToSpec({
    boardId: "track:oval:lap",
    label: "Oval Best Lap",
    kind: "lap_time",
    metric: "ms",
    sort: "asc",
  });
  assert.equal(lap.category, "time_trial");
  assert.equal(lap.direction, "asc");
  assert.equal(lap.primaryMetric.key, "bestLapMs");

  const combat = adaptWatchBoardToSpec({
    boardId: "match:kda",
    label: "Arena KDA",
    kind: "kda",
    metric: "kda",
    sort: "desc",
  });
  assert.equal(combat.category, "match_competitive");
  assert.equal(combat.primaryMetric.key, "kda");

  const merged = resolveAppBoardSpecs("zmachine/zork1", {
    systemId: "zmachine",
    watchBoards: [zmScore, zmMoves],
  });
  assert.ok(merged.boards.some((b) => b.boardId === "main-score"));
  assert.ok(merged.boards.some((b) => b.boardId === "min-moves-win"));
});

test("oracle (M2 iter2 F9/F10/F11/F12 + M6 T5-B1): validateMetrics extra-field canonical non-negative guard, array-element getter TOCTOU, precision clamping, and extractPrimaryScore explicit NaN", () => {
  // F9 + T5-B1: negative/non-numeric canonical combat/count extra metrics (kills/deaths/assists/wins/losses/draws)
  // are rejected fail-closed without throwing uncaught RangeError, preventing client-side computeKda DoS.
  const trialsSpec = getBoardSpec("stunt-bike-trials", "main");
  const bricksSpec = getBoardSpec("bricks", "main");
  for (const payload of [
    { kills: -5, deaths: 1 },
    { kills: "ten", deaths: 1 },
    { kills: 5, deaths: 1, assists: -2 },
    { wins: -1, losses: 1 },
    { wins: "two", losses: 1 },
    { wins: 1, losses: 1, draws: -1 },
  ]) {
    const r1 = validateMetrics(payload, trialsSpec, { allowExtra: true });
    assert.equal(r1.ok, false);
  }
  for (const payload of [
    { wins: -1, losses: 1 },
    { wins: "two", losses: 1 },
    { wins: 1, losses: 1, draws: -1 },
  ]) {
    const r2 = validateMetrics(payload, bricksSpec, { allowExtra: true });
    assert.equal(r2.ok, false);
  }
  // Benign non-canonical extra fields remain allowed under allowExtra:true.
  const benignExtra = validateMetrics({ customTag: "clean", customBonus: 42 }, trialsSpec, { allowExtra: true });
  assert.equal(benignExtra.ok, true);
  assert.equal(benignExtra.metrics.customBonus, 42);
  // Declared min:0 fields reject cleanly without throwing.
  assert.equal(validateMetrics({ kills: -5, deaths: 1 }, bricksSpec, { allowExtra: true }).ok, false);
  assert.equal(validateMetrics({ kills: 5, deaths: -1 }, trialsSpec, { allowExtra: true }).ok, false);

  // F10: array-element getter TOCTOU rejected without invoking getter (hits === 0).
  let splitHits = 0;
  const evilSplits = [];
  Object.defineProperty(evilSplits, "0", {
    enumerable: true,
    get() {
      splitHits++;
      return 12000;
    },
  });
  const splitRes = validateMetrics({ timeMs: 36000, splitsMs: evilSplits }, getBoardSpec("lantern-karts", "main"));
  assert.equal(splitRes.ok, false);
  assert.equal(splitHits, 0);

  let tbHits = 0;
  const evilTbs = [];
  Object.defineProperty(evilTbs, "0", {
    enumerable: true,
    get() {
      tbHits++;
      return { key: "deaths", direction: "asc" };
    },
  });
  const tbRes = validateBoardSpec({
    boardId: "main",
    label: "Main",
    primaryMetric: { key: "score", unit: "points", direction: "desc" },
    tiebreakers: evilTbs,
  });
  assert.equal(tbRes.ok, false);
  assert.equal(tbHits, 0);

  // Array subclass & symbol key on array rejected.
  class SubArray extends Array {}
  const subSplits = new SubArray(12000);
  assert.equal(validateMetrics({ timeMs: 36000, splitsMs: subSplits }, getBoardSpec("lantern-karts", "main")).ok, false);
  const symArr = [12000];
  symArr[Symbol("x")] = 1;
  assert.equal(validateMetrics({ timeMs: 36000, splitsMs: symArr }, getBoardSpec("lantern-karts", "main")).ok, false);

  // F11: validateBoardSpec validates metricsSchema[k].precision (0..6) & formatMetricValue clamps safely.
  for (const badPrec of [-5, -1, 7, 1.5, "2"]) {
    const res = validateBoardSpec({
      boardId: "main",
      label: "Main",
      primaryMetric: { key: "score", unit: "points", direction: "desc" },
      metricsSchema: { score: { type: "number", unit: "pct", precision: badPrec } },
    });
    assert.equal(res.ok, false, `expected precision=${badPrec} to fail`);
  }
  assert.equal(formatMetricValue(50, { unit: "pct", precision: -5 }), "50.0%");
  assert.equal(formatMetricValue(50, { unit: "pct", precision: 99 }), "50.000000%");
  assert.equal(formatMetricValue(12.34, { unit: "points", precision: -10 }), "12");
  assert.equal(formatMetricValue(12.34, { unit: "points", precision: 50 }), "12.340000");

  // F12: extractPrimaryScore does NOT fall back to entry.score when owned metrics[key] is explicitly invalid/NaN.
  assert.equal(extractPrimaryScore({ score: 500, metrics: { timeMs: NaN } }, trialsSpec), null);
  assert.equal(extractPrimaryScore({ score: 500, metrics: { timeMs: Infinity } }, trialsSpec), null);
  assert.equal(extractPrimaryScore({ score: 500, metrics: { timeMs: "fast" } }, trialsSpec), null);
  // Missing timeMs key still falls back to score cleanly.
  assert.equal(extractPrimaryScore({ score: 42000, metrics: { deaths: 1 } }, trialsSpec), 42000);
});

test("oracle (M2 iter2 H1/H4): isValidAppScope single-slash VM scopes & slash/colon Pool exclusion", () => {
  assert.equal(MAX_APP_SCOPE_LENGTH, 80);
  // Valid flat & all 25 <knownVm>/<slug> scopes accepted.
  assert.equal(isValidAppScope("bricks"), true);
  assert.equal(isValidAppScope("zmachine/zork1"), true);
  assert.equal(isValidAppScope("nes/falling"), true);
  assert.equal(isValidAppScope("makecode-arcade/space-invaders"), true);
  for (const vm of KNOWN_VM_SYSTEM_IDS) {
    assert.equal(isValidAppScope(`${vm}/demo-cart_1`), true, `expected ${vm}/demo-cart_1 valid`);
  }

  // Invalid / traversal / unknown-prefix / multi-slash scopes rejected.
  for (const bad of [
    "",
    "foo/bar",
    "a/b",
    "bricks/foo",
    "../etc",
    "../../etc/passwd",
    "nes/../etc",
    "nes/..",
    "nes/.",
    "nes/%2e%2e",
    "/private",
    "/nes/falling",
    "nes/falling/",
    "nes/a/b",
    "NES/falling",
    "nes/Falling",
    "nes/" + "a".repeat(77),
  ]) {
    assert.equal(isValidAppScope(bad), false, `expected ${bad} invalid`);
  }

  // H4: slash/colon/backslash/encoded/NFKC Pool IDs hard-excluded.
  for (const blocked of [
    "nes/pool",
    "zmachine/super-backroom-pool",
    "nes%2Fpool",
    "nes%252Fsuper%252Dbackroom%252Dpool",
    "nes/pool\u200b",
    "nes/\uff50\uff4f\uff4f\uff4c",
    "nes:pool",
    "nes:super-backroom-pool",
    "nes/backroom-pool-table",
    "nes/pool/table",
    "nes\\pool",
    "nes\uff0fpool",
    "nes\uff1apool",
    "chip8/super_backroom_pool",
  ]) {
    assert.equal(isPoolExcludedScope(blocked), true, `expected Pool-excluded: ${blocked}`);
  }
  assert.equal(resolveAppBoardSpecs("nes/pool").excluded, true);
  assert.equal(resolveAppBoardSpecs("zmachine/super-backroom-pool").excluded, true);

  // Zero false positives on legitimate scopes & fast 500KB ZWSP performance.
  for (const allowed of ["genesis/basics-pools", "nes/pool-party", "pool-chemistry", "zmachine/zork1"]) {
    assert.equal(isPoolExcludedScope(allowed), false, `unexpected false positive: ${allowed}`);
  }
  const t0 = performance.now();
  assert.equal(isPoolExcludedScope("\u200b".repeat(500_000) + "nes/pool"), true);
  assert.ok(performance.now() - t0 < 100, "500KB ZWSP Pool check exceeded latency budget");
});

