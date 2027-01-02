import test from "node:test";
import assert from "node:assert/strict";
import {
  ROC_VALIDATORS_MANIFEST_SCHEMA,
  extractVerifiedRocScore,
  getRocValidatorManifestEntry,
  isManifestScoringRocApp,
  listManifestScoringRocApps,
  loadRocValidatorsManifest,
  normalizeRocMetricName,
  normalizeRocSortDirection,
} from "../src/roc-score-extractor.mjs";

test("Manifest loader exposes 254 scoring apps, marks bill-split non-scoring, and guards prototype keys", () => {
  const manifest = loadRocValidatorsManifest();
  assert.equal(manifest.schema, ROC_VALIDATORS_MANIFEST_SCHEMA);
  const scoring = listManifestScoringRocApps();
  assert.ok(scoring.length >= 254, `Expected >= 254 scoring apps, got ${scoring.length}`);
  assert.equal(isManifestScoringRocApp("maze-race"), true);
  assert.equal(isManifestScoringRocApp("apex-chrono"), true);
  assert.equal(isManifestScoringRocApp("asteroids"), true);
  assert.equal(isManifestScoringRocApp("bill-split"), false);
  assert.equal(getRocValidatorManifestEntry("bill-split")?.scoring, false);
  assert.equal(getRocValidatorManifestEntry("nonexistent-app-r8"), null);
  assert.equal(getRocValidatorManifestEntry("__proto__"), null);
  assert.equal(getRocValidatorManifestEntry("constructor"), null);
  assert.equal(getRocValidatorManifestEntry("toString"), null);
  assert.equal(isManifestScoringRocApp("toString"), false);
});

test("normalizeRocSortDirection and normalizeRocMetricName map manifest conventions cleanly", () => {
  assert.equal(normalizeRocSortDirection("lower_is_better"), "asc");
  assert.equal(normalizeRocSortDirection("asc"), "asc");
  assert.equal(normalizeRocSortDirection("higher_is_better"), "desc");
  assert.equal(normalizeRocSortDirection("desc"), "desc");
  assert.equal(normalizeRocSortDirection(null), "desc");
  assert.equal(normalizeRocMetricName("best_lap_ms"), "bestLapMs");
  assert.equal(normalizeRocMetricName("time_ms"), "timeMs");
  assert.equal(normalizeRocMetricName("score"), "score");
  assert.equal(normalizeRocMetricName("points"), "points");
});

test("extractVerifiedRocScore extracts score and rich racing/combat/level metrics for valid terminal runs", () => {
  const replay = {
    ok: true,
    verified: true,
    ended: true,
    nextTickAssisted: false,
    settingsChanged: false,
    restarted: false,
    ticks: 420,
  };
  const header = { format: "id.run/v1", runId: "r8-extract-001", appId: "apex-chrono", offline: false };
  const records = {
    debt: 0,
    hint_debt: 0,
    app_result: {
      app_id: "apex-chrono",
      outcome: "completed",
      score: 41250,
      leaderboard_eligible: true,
      level: 2,
      laps: 3,
      best_lap_ms: 41250,
      splits_ms: [13500, 14100, 13650],
      wins: 1,
      losses: 0,
      draws: 0,
      kills: 4,
      deaths: 1,
      assists: 2,
      opponent_elo: 1350,
      elo_delta: 18,
      moves: 95,
    },
  };

  const out = extractVerifiedRocScore("apex-chrono", records, replay, header);
  assert.equal(out.ok, true, JSON.stringify(out));
  assert.equal(out.score, 41250);
  assert.equal(out.metric, "bestLapMs");
  assert.equal(out.sortDirection, "asc");
  assert.equal(out.outcome, "completed");
  assert.equal(out.metrics.level, 2);
  assert.equal(out.metrics.laps, 3);
  assert.equal(out.metrics.bestLapMs, 41250);
  assert.deepEqual(out.metrics.splitsMs, [13500, 14100, 13650]);
  assert.equal(out.metrics.wins, 1);
  assert.equal(out.metrics.losses, 0);
  assert.equal(out.metrics.draws, 0);
  assert.equal(out.metrics.kills, 4);
  assert.equal(out.metrics.deaths, 1);
  assert.equal(out.metrics.assists, 2);
  assert.equal(out.metrics.opponentElo, 1350);
  assert.equal(out.metrics.eloDelta, 18);
  assert.equal(out.metrics.moves, 95);
  assert.equal(out.metrics.ticks, 420);
});

test("extractVerifiedRocScore fails closed across all anti-cheat and boundary violations", () => {
  const manifestEntry = {
    appId: "maze-race",
    scoring: true,
    resultKind: "score",
    metric: "score",
    direction: "higher_is_better",
    maxScore: 100000,
    terminalOutcomes: ["won", "lost"],
  };
  const makeClean = () => ({
    records: {
      debt: 0,
      hint_debt: 0,
      app_result: {
        app_id: "maze-race",
        outcome: "won",
        score: 1250,
        leaderboard_eligible: true,
      },
    },
    replay: {
      ok: true,
      verified: true,
      ended: true,
      nextTickAssisted: false,
      settingsChanged: false,
      restarted: false,
    },
    header: { appId: "maze-race" },
  });

  // Positive control
  const base = makeClean();
  assert.equal(extractVerifiedRocScore("maze-race", base.records, base.replay, base.header, manifestEntry).ok, true);

  const cases = [
    ["non-scoring utility bill-split", () => {
      const c = makeClean();
      c.records.app_result.app_id = "bill-split";
      c.header.appId = "bill-split";
      return extractVerifiedRocScore("bill-split", c.records, c.replay, c.header);
    }],
    ["unknown app", () => {
      const c = makeClean();
      c.records.app_result.app_id = "unknown-r8-app";
      return extractVerifiedRocScore("unknown-r8-app", c.records, c.replay, { appId: "unknown-r8-app" });
    }],
    ["mismatched app_result.app_id", () => {
      const c = makeClean();
      c.records.app_result.app_id = "asteroids";
      return extractVerifiedRocScore("maze-race", c.records, c.replay, c.header, manifestEntry);
    }],
    ["mismatched header.appId", () => {
      const c = makeClean();
      c.header.appId = "asteroids";
      return extractVerifiedRocScore("maze-race", c.records, c.replay, c.header, manifestEntry);
    }],
    ["missing app_result", () => {
      const c = makeClean();
      delete c.records.app_result;
      return extractVerifiedRocScore("maze-race", c.records, c.replay, c.header, manifestEntry);
    }],
    ["non-terminal outcome in_progress", () => {
      const c = makeClean();
      c.records.app_result.outcome = "in_progress";
      return extractVerifiedRocScore("maze-race", c.records, c.replay, c.header, manifestEntry);
    }],
    ["non-terminal outcome paused", () => {
      const c = makeClean();
      c.records.app_result.outcome = "paused";
      return extractVerifiedRocScore("maze-race", c.records, c.replay, c.header, manifestEntry);
    }],
    ["non-terminal outcome refused", () => {
      const c = makeClean();
      c.records.app_result.outcome = "refused";
      return extractVerifiedRocScore("maze-race", c.records, c.replay, c.header, manifestEntry);
    }],
    ["missing outcome", () => {
      const c = makeClean();
      delete c.records.app_result.outcome;
      return extractVerifiedRocScore("maze-race", c.records, c.replay, c.header, manifestEntry);
    }],
    ["leaderboard_eligible false", () => {
      const c = makeClean();
      c.records.app_result.leaderboard_eligible = false;
      return extractVerifiedRocScore("maze-race", c.records, c.replay, c.header, manifestEntry);
    }],
    ["nextTickAssisted true", () => {
      const c = makeClean();
      c.replay.nextTickAssisted = true;
      return extractVerifiedRocScore("maze-race", c.records, c.replay, c.header, manifestEntry);
    }],
    ["settingsChanged true", () => {
      const c = makeClean();
      c.replay.settingsChanged = true;
      return extractVerifiedRocScore("maze-race", c.records, c.replay, c.header, manifestEntry);
    }],
    ["restarted true", () => {
      const c = makeClean();
      c.replay.restarted = true;
      return extractVerifiedRocScore("maze-race", c.records, c.replay, c.header, manifestEntry);
    }],
    ["records.debt > 0", () => {
      const c = makeClean();
      c.records.debt = 1;
      return extractVerifiedRocScore("maze-race", c.records, c.replay, c.header, manifestEntry);
    }],
    ["records.hint_debt > 0", () => {
      const c = makeClean();
      c.records.hint_debt = 2;
      return extractVerifiedRocScore("maze-race", c.records, c.replay, c.header, manifestEntry);
    }],
    ["score NaN", () => {
      const c = makeClean();
      c.records.app_result.score = Number.NaN;
      return extractVerifiedRocScore("maze-race", c.records, c.replay, c.header, manifestEntry);
    }],
    ["score Infinity", () => {
      const c = makeClean();
      c.records.app_result.score = Number.POSITIVE_INFINITY;
      return extractVerifiedRocScore("maze-race", c.records, c.replay, c.header, manifestEntry);
    }],
    ["score -Infinity", () => {
      const c = makeClean();
      c.records.app_result.score = Number.NEGATIVE_INFINITY;
      return extractVerifiedRocScore("maze-race", c.records, c.replay, c.header, manifestEntry);
    }],
    ["score negative", () => {
      const c = makeClean();
      c.records.app_result.score = -5;
      return extractVerifiedRocScore("maze-race", c.records, c.replay, c.header, manifestEntry);
    }],
    ["score > maxScore", () => {
      const c = makeClean();
      c.records.app_result.score = 100001;
      return extractVerifiedRocScore("maze-race", c.records, c.replay, c.header, manifestEntry);
    }],
  ];

  for (const [label, fn] of cases) {
    const res = fn();
    assert.equal(res.ok, false, `${label} must fail closed, got ${JSON.stringify(res)}`);
    assert.equal(typeof res.reason, "string", `${label} must return a failure reason`);
  }
});

test("extractVerifiedRocScore fails closed on malformed splitsMs/splits_ms without falling through to records", () => {
  const makeCleanRacing = () => ({
    replay: {
      ok: true,
      verified: true,
      ended: true,
      nextTickAssisted: false,
      settingsChanged: false,
      restarted: false,
      ticks: 300,
    },
    header: { format: "id.run/v1", runId: "r8-splits-001", appId: "apex-chrono", offline: false },
    records: {
      debt: 0,
      hint_debt: 0,
      app_result: {
        app_id: "apex-chrono",
        outcome: "completed",
        score: 41250,
        leaderboard_eligible: true,
      },
    },
  });

  // Positive control with omitted splitsMs
  const okBase = makeCleanRacing();
  const baseOut = extractVerifiedRocScore("apex-chrono", okBase.records, okBase.replay, okBase.header);
  assert.equal(baseOut.ok, true);
  assert.equal(baseOut.metrics.splitsMs, undefined);

  // Sparse array with hole
  const sparse = [100, , 300]; // eslint-disable-line no-sparse-arrays

  const badSplitsCases = [
    ["negative element [-100, 500]", [-100, 500]],
    ["NaN element [NaN, 500]", [Number.NaN, 500]],
    ["empty array []", []],
    ["zero element [0, 500]", [0, 500]],
    ["string element ['100']", ["100"]],
    ["non-array object {}", {}],
    ["exceeds 24h cap [86400001]", [86_400_001]],
    ["exceeds MAX_SPLITS_LENGTH (257)", new Array(257).fill(100)],
    ["sparse array [100, , 300]", sparse],
  ];

  for (const [label, badVal] of badSplitsCases) {
    const c1 = makeCleanRacing();
    c1.records.app_result.splitsMs = badVal;
    const r1 = extractVerifiedRocScore("apex-chrono", c1.records, c1.replay, c1.header);
    assert.equal(r1.ok, false, `app_result.splitsMs ${label} must fail closed`);
    assert.equal(r1.reason, "invalid_splits_ms", `app_result.splitsMs ${label} reason`);

    const c2 = makeCleanRacing();
    c2.records.app_result.splits_ms = badVal;
    const r2 = extractVerifiedRocScore("apex-chrono", c2.records, c2.replay, c2.header);
    assert.equal(r2.ok, false, `app_result.splits_ms ${label} must fail closed`);
    assert.equal(r2.reason, "invalid_splits_ms", `app_result.splits_ms ${label} reason`);

    const c3 = makeCleanRacing();
    c3.records.splitsMs = badVal;
    const r3 = extractVerifiedRocScore("apex-chrono", c3.records, c3.replay, c3.header);
    assert.equal(r3.ok, false, `records.splitsMs ${label} must fail closed`);
    assert.equal(r3.reason, "invalid_splits_ms", `records.splitsMs ${label} reason`);
  }

  // Malformed appResult.splitsMs MUST NOT fall through to valid records.splitsMs
  const noFallthrough = makeCleanRacing();
  noFallthrough.records.app_result.splitsMs = [-100, 500];
  noFallthrough.records.splitsMs = [13500, 14100, 13650];
  const nfRes = extractVerifiedRocScore("apex-chrono", noFallthrough.records, noFallthrough.replay, noFallthrough.header);
  assert.equal(nfRes.ok, false);
  assert.equal(nfRes.reason, "invalid_splits_ms");

  // Valid appResult.splitsMs MUST still reject malformed records.splits_ms
  const badFallback = makeCleanRacing();
  badFallback.records.app_result.splitsMs = [13500, 14100, 13650];
  badFallback.records.splits_ms = [Number.NaN];
  const bfRes = extractVerifiedRocScore("apex-chrono", badFallback.records, badFallback.replay, badFallback.header);
  assert.equal(bfRes.ok, false);
  assert.equal(bfRes.reason, "invalid_splits_ms");
});

