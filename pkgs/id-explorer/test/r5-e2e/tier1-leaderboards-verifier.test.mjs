// Round 5 E2E Tier 1 (Feature Coverage — Category-Partition):
// Leaderboards, Multi-Board/Metrics, 5-Tier Verification & Server VM Replay Verifier.
// Features: F7 (6), F8 (6), F9 (6) = 18 tests.
// Strict opaque-box: binds ONLY to public Interface Contracts in PROJECT.md.

import assert from "node:assert/strict";
import test from "node:test";

import { canonicalRunJson, sha256HexSync } from "../../../id/examples/roc-web-wasm/web/live-session.mjs";
import { verifyPeerReceipt } from "../../player/club/score-proof.mjs";
import { publicReplayCounts } from "../../src/runs.mjs";
import { discoverApp } from "../../src/store.mjs";
import {
  ALL_23_ZIG_SYSTEMS,
  CORE_WASM_REL_ALL_23,
  assertRecordedAdapterContract,
  buildWasm4TelemetryGuest,
  createLeaderboardRunsEnv,
  createSystemAdapter,
  extractBoardRows,
  loadContractModule,
  loadFixtureBytes,
  readExplorerFile,
  sha256Hex,
  stripJsComments,
} from "./harness.mjs";

const REPLAY_EXPORTS = [
  "createRecordedAdapter",
  "replayVmRecording",
  "encodeVmReplayToRunFrames",
  "decodeRunFramesToVmReplay",
];

// ===========================================================================
// Feature F7: Unified Multi-Board / Multi-Level / Racing / Platformer / KDA (6 tests)
// ===========================================================================

test("F7.T1.1 — Multi-board spec registry & GET /try/league/api board listing (oracle: PROJECT.md Contract #5 id.board-spec/v1)", async (t) => {
  const boardSpecs = await loadContractModule("src/board-specs.mjs");
  assert.ok(
    typeof boardSpecs.getBoardSpecs === "function" ||
      typeof boardSpecs.resolveBoardSpec === "function" ||
      typeof boardSpecs.listBoardSpecs === "function",
    `src/board-specs.mjs must expose public board lookup/spec helpers (got: [${Object.keys(boardSpecs).join(", ")}])`,
  );

  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-multi-board-app";
  const a1 = ctx.makeLeagueActor(1);

  // Submit entries across distinct boards: main, level:1-1, track:oval:lap, match:elo
  await ctx.leaguePost(
    { scope },
    { op: "submit_self_reported", boardId: "main", score: 1200, metrics: { points: 1200 } },
    { viewer: a1 },
  );
  await ctx.leaguePost(
    { scope },
    { op: "submit_self_reported", boardId: "level:1-1", score: 500, metrics: { level: 1, coins: 25, deaths: 0, timeMs: 18500 } },
    { viewer: a1 },
  );
  await ctx.leaguePost(
    { scope },
    { op: "submit_self_reported", boardId: "track:oval:lap", score: 38900, sortDirection: "asc", metric: "timeMs", metrics: { timeMs: 38900, laps: 3, bestLapMs: 12800 } },
    { viewer: a1 },
  );

  const { body } = await ctx.leagueGet({ scope, boardId: "track:oval:lap", includeSelfReported: "1" });
  assert.equal(body.format, "id.leaderboard/v1");
  const boardMeta1 = body.board && typeof body.board === "object" ? body.board : body.boardSpec;
  assert.ok(boardMeta1 && boardMeta1.boardId === "track:oval:lap", `Expected board metadata for track:oval:lap, got ${JSON.stringify(boardMeta1)}`);
  assert.ok(Array.isArray(body.boards) && body.boards.length >= 2, `Expected boards[] listing multiple boards, got ${JSON.stringify(body.boards)}`);
  const boardIds = new Set(body.boards.map((b) => b.boardId ?? b.id ?? b));
  assert.ok(boardIds.has("main") && boardIds.has("track:oval:lap"), `boards[] must include main and track:oval:lap`);
});

test("F7.T1.2 — ASC sort direction for racing time trials ranks lowest timeMs first and preserves laps/bestLapMs/splitsMs (oracle: PROJECT.md F7 racing ASC)", async (t) => {
  await loadContractModule("src/board-specs.mjs");
  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-racing-trial";
  const boardId = "track:oval:lap";

  const submissions = [
    { actor: ctx.makeLeagueActor(1), timeMs: 42150, bestLapMs: 13900, splitsMs: [14100, 13900, 14150] },
    { actor: ctx.makeLeagueActor(2), timeMs: 38900, bestLapMs: 12800, splitsMs: [13000, 12800, 13100] },
    { actor: ctx.makeLeagueActor(3), timeMs: 41000, bestLapMs: 13400, splitsMs: [13700, 13400, 13900] },
  ];

  for (const s of submissions) {
    await ctx.leaguePost(
      { scope },
      {
        op: "submit_self_reported",
        boardId,
        score: s.timeMs,
        metric: "timeMs",
        sortDirection: "asc",
        metrics: { timeMs: s.timeMs, laps: 3, bestLapMs: s.bestLapMs, splitsMs: s.splitsMs },
      },
      { viewer: s.actor },
    );
  }

  const { body } = await ctx.leagueGet({ scope, boardId, includeSelfReported: "1", trust: "self_reported" });
  const boardMeta2 = body.board && typeof body.board === "object" ? body.board : body.boardSpec;
  assert.equal(boardMeta2?.direction, "asc", `Expected racing board direction "asc", got ${JSON.stringify(boardMeta2)}`);
  const rows = extractBoardRows(body);
  assert.equal(rows.length, 3, "Expected all 3 racing submissions on track:oval:lap");
  assert.deepEqual(
    rows.map((r) => r.score ?? r.value),
    [38900, 41000, 42150],
    "ASC racing board must rank lowest timeMs first (38900 < 41000 < 42150)",
  );
  assert.equal(rows[0].metrics?.laps, 3, "Racing metrics must preserve laps");
  assert.equal(rows[0].metrics?.bestLapMs, 12800, "Racing metrics must preserve bestLapMs");
  assert.deepEqual(rows[0].metrics?.splitsMs, [13000, 12800, 13100], "Racing metrics must preserve splitsMs");
});

test("F7.T1.3 — DESC sort direction + ordered multi-key tiebreakers for platformers (level DESC, deaths ASC, coins DESC) (oracle: PROJECT.md F7 platformer tiebreakers)", async (t) => {
  await loadContractModule("src/board-specs.mjs");
  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-platformer-run";
  const boardId = "level:all";

  const p1 = ctx.makeLeagueActor(1); // level 5, deaths 2, coins 40
  const p2 = ctx.makeLeagueActor(2); // level 5, deaths 0, coins 50 (should be #1)
  const p3 = ctx.makeLeagueActor(3); // level 5, deaths 2, coins 80 (should be #2)

  await ctx.leaguePost(
    { scope },
    {
      op: "submit_self_reported",
      boardId,
      score: 5,
      metric: "level",
      sortDirection: "desc",
      metrics: { level: 5, completionPct: 100, deaths: 2, coins: 40, timeMs: 95000 },
    },
    { viewer: p1 },
  );
  await ctx.leaguePost(
    { scope },
    {
      op: "submit_self_reported",
      boardId,
      score: 5,
      metric: "level",
      sortDirection: "desc",
      metrics: { level: 5, completionPct: 100, deaths: 0, coins: 50, timeMs: 98000 },
    },
    { viewer: p2 },
  );
  await ctx.leaguePost(
    { scope },
    {
      op: "submit_self_reported",
      boardId,
      score: 5,
      metric: "level",
      sortDirection: "desc",
      metrics: { level: 5, completionPct: 100, deaths: 2, coins: 80, timeMs: 92000 },
    },
    { viewer: p3 },
  );

  const { body } = await ctx.leagueGet({ scope, boardId, includeSelfReported: "1", trust: "self_reported" });
  const rows = extractBoardRows(body);
  assert.equal(rows.length, 3);
  assert.deepEqual(
    rows.map((r) => r.playerId ?? r.id),
    [p2.id, p3.id, p1.id],
    "Platformer tiebreakers must rank deaths=0 (#1), then deaths=2 & coins=80 (#2), then deaths=2 & coins=40 (#3)",
  );
  assert.equal(rows[0].metrics?.completionPct, 100);
  assert.equal(rows[0].metrics?.deaths, 0);
  assert.equal(rows[0].metrics?.coins, 50);
});

test("F7.T1.4 — Competitive match stats (W/L/D, K/D/A, KDA, winRate, Elo) via POST record_match (oracle: PROJECT.md Contract #5 matchStats)", async (t) => {
  await loadContractModule("src/board-specs.mjs");
  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-arena-brawl";
  const alice = ctx.makeLeagueActor(1);
  const bob = ctx.makeLeagueActor(2);

  // Match 1: Alice beats Bob (Alice 8K/2D/4A, Bob 2K/8D/1A)
  await ctx.leaguePost(
    { scope },
    {
      op: "record_match",
      boardId: "match:elo",
      outcome: "win",
      opponentId: bob.id,
      kills: 8,
      deaths: 2,
      assists: 4,
    },
    { viewer: alice },
  );
  // Match 2: Draw (Alice 4K/2D/2A)
  await ctx.leaguePost(
    { scope },
    {
      op: "record_match",
      boardId: "match:elo",
      outcome: "draw",
      opponentId: bob.id,
      kills: 4,
      deaths: 2,
      assists: 2,
    },
    { viewer: alice },
  );

  const { body } = await ctx.leagueGet({ scope, boardId: "match:elo", includeSelfReported: "1", trust: "all" });
  const rows = extractBoardRows(body);
  const aliceRow = rows.find((r) => (r.playerId ?? r.id) === alice.id);
  assert.ok(aliceRow, `Alice must appear in match:elo standings: ${JSON.stringify(rows)}`);
  const ms = aliceRow.matchStats ?? aliceRow.metrics;
  assert.ok(ms, "Competitive row must expose matchStats");
  assert.equal(ms.wins, 1);
  assert.equal(ms.losses, 0);
  assert.equal(ms.draws, 1);
  assert.equal(ms.kills, 12);
  assert.equal(ms.deaths, 4);
  assert.equal(ms.assists, 6);
  assert.equal(ms.kda, 4.5, "(12 + 6) / max(1, 4) must equal 4.5");
  assert.equal(ms.winRate, 0.5, "1 win / 2 matches must equal 0.5");
  assert.ok(typeof ms.elo === "number" && ms.elo > 1200, `Winner Elo must exceed initial 1200, got ${ms.elo}`);
});

test("F7.T1.5 — Board isolation across level:1-1 and level:1-2 under one scope (oracle: PROJECT.md F7 per-board isolation)", async (t) => {
  await loadContractModule("src/board-specs.mjs");
  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-level-isolation";
  const a1 = ctx.makeLeagueActor(1);
  const a2 = ctx.makeLeagueActor(2);

  await ctx.leaguePost({ scope }, { op: "submit_self_reported", boardId: "level:1-1", score: 900 }, { viewer: a1 });
  await ctx.leaguePost({ scope }, { op: "submit_self_reported", boardId: "level:1-2", score: 5000 }, { viewer: a2 });

  const b1 = await ctx.leagueGet({ scope, boardId: "level:1-1", includeSelfReported: "1", trust: "self_reported" });
  const b2 = await ctx.leagueGet({ scope, boardId: "level:1-2", includeSelfReported: "1", trust: "self_reported" });

  const r1 = extractBoardRows(b1.body);
  const r2 = extractBoardRows(b2.body);
  assert.equal(r1.length, 1);
  assert.equal(r1[0].playerId ?? r1[0].id, a1.id);
  assert.equal(r1[0].score ?? r1[0].value, 900);

  assert.equal(r2.length, 1);
  assert.equal(r2[0].playerId ?? r2[0].id, a2.id);
  assert.equal(r2[0].score ?? r2[0].value, 5000);
});

test("F7.T1.6 — Multi-board backend works uniformly across Roc app, VM cartridge, and custom WASM scopes (oracle: PROJECT.md F7 universal app coverage)", async (t) => {
  await loadContractModule("src/board-specs.mjs");
  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(1);

  for (const scope of ["bricks", "cart-nes-race", "custom-wasm-arena"]) {
    await ctx.leaguePost(
      { scope },
      { op: "submit_self_reported", boardId: "main", score: 750 },
      { viewer: actor },
    );
    const { body } = await ctx.leagueGet({ scope, boardId: "main", includeSelfReported: "1", trust: "self_reported" });
    assert.equal(body.format, "id.leaderboard/v1");
    assert.notEqual(body.disabled, true, `Scope ${scope} must not be disabled`);
    const rows = extractBoardRows(body);
    assert.equal(rows.length, 1, `Scope ${scope} must store and return entries cleanly`);
    assert.equal(rows[0].score ?? rows[0].value, 750);
  }
});

// ===========================================================================
// Feature F8: 5-Tier Verification & Default-Hidden Option 4 Filtering (6 tests)
// ===========================================================================

test("F8.T1.1 — VERIFICATION_TIERS exports exact 5 tiers in authority order (oracle: PROJECT.md Contract #5 VERIFICATION_TIERS)", async () => {
  const league = await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);
  assert.deepEqual(
    [...league.VERIFICATION_TIERS],
    [
      "verified_roc",
      "verified_replay",
      "verified_ram_watch",
      "verified_host_abi",
      "self_reported",
    ],
    "VERIFICATION_TIERS must match exact 5-tier taxonomy in authority order",
  );
});

test("F8.T1.2 — Strict default hiding of self_reported rows on GET /try/league/api (oracle: ORIGINAL_REQUEST hidden/filtered by default & PROJECT.md Contract #5)", async (t) => {
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);
  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-default-hide-check";
  const a1 = ctx.makeLeagueActor(1);

  await ctx.leaguePost(
    { scope },
    { op: "submit_self_reported", boardId: "main", score: 77777 },
    { viewer: a1 },
  );

  // Default GET (no includeSelfReported, no trust=self_reported/all)
  const { body } = await ctx.leagueGet({ scope });
  const rows = extractBoardRows(body);
  assert.equal(
    rows.filter((r) => (r.verificationTier ?? r.trust) === "self_reported").length,
    0,
    "Default GET must contain ZERO self_reported rows in entries/rows",
  );
  assert.ok(
    body.selfReportedRows === undefined || (Array.isArray(body.selfReportedRows) && body.selfReportedRows.length === 0),
    `Default GET MUST NOT leak selfReportedRows (got ${JSON.stringify(body.selfReportedRows)})`,
  );
  assert.equal(body.selfReportedAvailable, true, "Non-Pool scope must advertise selfReportedAvailable: true");
});

test("F8.T1.3 — Explicit opt-in (?includeSelfReported=1 and ?trust=self_reported) reveals self_reported rows with clear tier badge (oracle: PROJECT.md Contract #5)", async (t) => {
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);
  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-optin-reveal";
  const a1 = ctx.makeLeagueActor(1);

  await ctx.leaguePost(
    { scope },
    { op: "submit_self_reported", boardId: "main", score: 333 },
    { viewer: a1 },
  );

  const byFlag = await ctx.leagueGet({ scope, includeSelfReported: "1" });
  const byFlagAll = [
    ...extractBoardRows(byFlag.body),
    ...(Array.isArray(byFlag.body.selfReportedRows) ? byFlag.body.selfReportedRows : []),
  ];
  assert.ok(
    byFlagAll.some((r) => (r.playerId ?? r.id) === a1.id && (r.verificationTier ?? r.trust) === "self_reported"),
    "includeSelfReported=1 must return self_reported row with explicit verificationTier",
  );

  const byTrust = await ctx.leagueGet({ scope, trust: "self_reported" });
  const byTrustRows = extractBoardRows(byTrust.body);
  assert.equal(byTrustRows.length, 1);
  assert.equal(byTrustRows[0].verificationTier, "self_reported");
  assert.equal(byTrustRows[0].score ?? byTrustRows[0].value, 333);
});

test("F8.T1.4 — Option 4 self-reported logging & lookup works for ANY non-Pool app including scoreless utilities & unconfigured cartridges (oracle: ORIGINAL_REQUEST even ones without scores)", async (t) => {
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);
  const ctx = createLeaderboardRunsEnv(t);
  const a1 = ctx.makeLeagueActor(1);

  for (const scope of ["notes-wall", "unconfigured-glulx-story"]) {
    await ctx.leaguePost(
      { scope },
      { op: "submit_self_reported", boardId: "main", score: 42 },
      { viewer: a1 },
    );

    const def = await ctx.leagueGet({ scope });
    assert.equal(def.body.selfReportedAvailable, true, `${scope} must advertise selfReportedAvailable: true`);
    assert.equal(extractBoardRows(def.body).length, 0, `${scope} default GET must hide self_reported`);
    assert.ok(!def.body.selfReportedRows?.length, `${scope} default GET must not leak selfReportedRows`);

    const optIn = await ctx.leagueGet({ scope, trust: "self_reported" });
    const rows = extractBoardRows(optIn.body);
    assert.equal(rows.length, 1, `${scope} opt-in lookup must return logged personal best`);
    assert.equal(rows[0].verificationTier, "self_reported");
  }
});

test("F8.T1.5 — Hard Pool exclusion holds across GET/POST/opt-in/record_match/obfuscated variants (oracle: Pool hard-exclusion invariant)", async (t) => {
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);
  const ctx = createLeaderboardRunsEnv(t);
  const a1 = ctx.makeLeagueActor(1);

  for (const poolScope of ["pool", "super-backroom-pool", "%70%6f%6f%6c", "S u p e r _ P o o l"]) {
    const g = await ctx.leagueGet({
      scope: poolScope,
      includeSelfReported: "1",
      trust: "self_reported",
      boardId: "main",
    });
    assert.equal(g.body.disabled, true, `Pool variant "${poolScope}" must return disabled: true`);
    assert.equal(g.body.reason, "pool_has_no_score");
    assert.notEqual(g.body.selfReportedAvailable, true, `Pool variant "${poolScope}" must NOT enable selfReportedAvailable`);
    assert.equal(extractBoardRows(g.body).length, 0);

    for (const payload of [
      { op: "submit_self_reported", boardId: "main", score: 10 },
      { op: "record_match", boardId: "match:elo", outcome: "win", kills: 1, deaths: 0, assists: 0 },
    ]) {
      const p = await ctx.leaguePost({ scope: poolScope }, payload, { viewer: a1, expectedStatus: 403 });
      assert.equal(p.body.disabled, true);
      assert.equal(p.body.reason, "pool_has_no_score");
    }
  }
});

test("F8.T1.6 — discoverApp() enables cartridge leaderboard eligibility, 5-tier provenance, and universal non-Pool self-reported lookup while excluding Pool (oracle: PROJECT.md F8 store discovery)", async () => {
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);

  const cart = discoverApp({
    id: "zzt-beacon-hall",
    name: "Beacon Hall",
    kind: "cartridge",
    systemId: "zzt",
    cartridgeSha256: sha256Hex(loadFixtureBytes("zzt/beacon_hall.zzt")),
    hasRamWatch: true,
  });
  assert.equal(cart.leaderboardSupport?.excluded, false);
  assert.equal(
    cart.leaderboardSupport?.eligible,
    true,
    `Cartridge with RAM-watch/replay support must have leaderboardSupport.eligible === true, got ${JSON.stringify(cart.leaderboardSupport)}`,
  );

  const utility = discoverApp({
    id: "notes-wall",
    name: "Notes Wall",
    kind: "app",
    programKind: "local-service",
  });
  assert.equal(utility.leaderboardSupport?.excluded, false);
  assert.equal(
    utility.leaderboardSupport?.selfReportedLookup ?? utility.leaderboardSupport?.selfReportedAvailable,
    true,
    `Non-Pool scoreless utility must advertise opt-in self-reported lookup, got ${JSON.stringify(utility.leaderboardSupport)}`,
  );

  const pool = discoverApp({
    id: "super-backroom-pool",
    name: "Super Backroom Pool",
    kind: "app",
  });
  assert.equal(pool.leaderboardSupport?.excluded, true);
  assert.equal(pool.leaderboardSupport?.eligible, false);
  assert.equal(pool.leaderboardSupport?.reason, "pool_has_no_score");
});

// ===========================================================================
// Feature F9: Server-Side Deterministic VM Replay Verifier & Ed25519 Receipts (6 tests)
// ===========================================================================

async function recordZztBeaconRun(replayMod, watchMod) {
  const rom = loadFixtureBytes("zzt/beacon_hall.zzt");
  const romSha = sha256Hex(rom);
  const watchDesc =
    watchMod.findWatchDescriptor({ systemId: "zzt", cartridgeSha256: romSha }) ??
    watchMod.resolveWatchDescriptor({
      schema: "id.vm-watch/v1",
      descriptorId: "zzt/beacon-hall",
      systemId: "zzt",
      extends: "pattern:zzt-world-standard",
    });

  const raw = await createSystemAdapter("zzt");
  const wrapped = replayMod.createRecordedAdapter(raw, {
    systemId: "zzt",
    profileId: raw.describe().profileId,
    cartridgeId: "zzt/beacon-hall",
    cartridgeSha256: romSha,
    watchDescriptor: watchDesc,
    keyframeInterval: 1,
  });
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    wrapped.runFrame();
    wrapped.setInput({ dir: "right" });
    wrapped.runFrame();
    const recording = wrapped.getReplayRecording();
    const encoded = replayMod.encodeVmReplayToRunFrames(recording, {
      appId: "zzt-beacon-hall",
      modeRoot: "system",
      boardId: "main",
    });
    return { rom, romSha, watchDesc, recording, encoded };
  } finally {
    wrapped.dispose?.();
  }
}

test("F9.T1.1 — verifyVmRun deterministically replays zero-import Zig core (zzt) and mints authentic Ed25519 id.run.receipt/v1 (oracle: PROJECT.md Contract #6 & WebCrypto verifyPeerReceipt)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const watch = await loadContractModule("platforms/vm-watch.mjs", ["findWatchDescriptor", "resolveWatchDescriptor"]);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const ctx = createLeaderboardRunsEnv(t);

  const { rom, watchDesc, encoded } = await recordZztBeaconRun(replay, watch);
  const result = await verifier.verifyVmRun({
    env: ctx.env,
    header: encoded.header,
    frames: encoded.frames,
    romBytes: rom,
    watchDescriptor: watchDesc,
    maxFrames: 100,
  });

  assert.equal(result.ok, true, `verifyVmRun failed: ${JSON.stringify(result)}`);
  assert.ok(
    ["verified_replay", "verified_ram_watch"].includes(result.verificationTier),
    `Expected verified_replay or verified_ram_watch tier, got "${result.verificationTier}"`,
  );
  assert.equal(result.score, 10, "ZZT beacon_hall gem pickup must verify to score 10");
  assert.equal(result.receipt?.format, "id.run.receipt/v1");
  assert.equal(result.receipt?.signature?.algorithm, "Ed25519");

  // Independent cryptographic verification using client-side score-proof.mjs!
  const keyInfo = await ctx.env.runKey();
  const validSig = await verifyPeerReceipt(result.receipt, keyInfo.publicKey, canonicalRunJson);
  assert.equal(validSig, true, "Minted Ed25519 VM receipt must verify independently via verifyPeerReceipt");
});

test("F9.T1.2 — Additive VM/board/metric receipt claims are cryptographically bound under Ed25519 signature (oracle: PROJECT.md Contract #6 receipt binding)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const watch = await loadContractModule("platforms/vm-watch.mjs", ["findWatchDescriptor", "resolveWatchDescriptor"]);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const ctx = createLeaderboardRunsEnv(t);

  const { rom, romSha, watchDesc, encoded } = await recordZztBeaconRun(replay, watch);
  const result = await verifier.verifyVmRun({
    env: ctx.env,
    header: encoded.header,
    frames: encoded.frames,
    romBytes: rom,
    watchDescriptor: watchDesc,
  });
  assert.equal(result.ok, true);
  const receipt = result.receipt;
  assert.ok(receipt, "Expected signed receipt");

  // Required additive fields in Contract #6
  assert.equal(receipt.systemId, "zzt");
  assert.equal(receipt.cartridgeSha256, romSha);
  assert.ok(typeof receipt.boardId === "string" && receipt.boardId.length > 0, "receipt.boardId required");
  assert.ok(["asc", "desc"].includes(receipt.sortDirection), "receipt.sortDirection required");
  assert.ok(typeof receipt.verificationTier === "string", "receipt.verificationTier required");
  assert.ok(typeof receipt.ramWatchId === "string" && receipt.ramWatchId.length > 0, "receipt.ramWatchId required when watch used");
  assert.ok(receipt.metrics && typeof receipt.metrics === "object", "receipt.metrics required");

  // Check resultId === sha256(canonicalRunJson(details))
  const { signature, ...signed } = receipt;
  const { resultId, ...details } = signed;
  assert.equal(resultId, sha256HexSync(canonicalRunJson(details)), "resultId must bind canonicalRunJson(details)");
  assert.equal(await ctx.env.verifyRunReceipt(canonicalRunJson(signed), signature), true);

  // Tamper check: mutating ANY additive field invalidates signature!
  for (const [field, forged] of [
    ["score", 9999],
    ["boardId", "forged-board"],
    ["verificationTier", "verified_roc"],
    ["cartridgeSha256", "0".repeat(64)],
  ]) {
    const tampered = { ...signed, [field]: forged };
    const ok = await ctx.env.verifyRunReceipt(canonicalRunJson(tampered), signature);
    assert.equal(ok, false, `Tampering receipt.${field} MUST invalidate Ed25519 signature`);
  }
});

test("F9.T1.3 — realms-release.ts statically registers all 20 import-free Zig WASM cores (23/25 VMs, <= 2 MiB total) (oracle: PROJECT.md F9 workerd static imports)", async () => {
  const src = await readExplorerFile("src/realms-release.ts");
  const activeSrc = stripJsComments(src);
  const uniqueCorePaths = [...new Set(Object.values(CORE_WASM_REL_ALL_23))];
  assert.equal(uniqueCorePaths.length, 20, "Expected exactly 20 unique Zig WASM cores covering 23 VMs");

  let totalBytes = 0;
  for (const coreRel of uniqueCorePaths) {
    const filename = coreRel.split("/").at(-1);
    const escaped = filename.replace(/\./g, "\\.");
    const activeImportRe = new RegExp(`(?:^|\\n)\\s*import\\b[^;\\n]*['"][^'"\\n]*${escaped}['"]`);
    assert.match(
      activeSrc,
      activeImportRe,
      `src/realms-release.ts must contain an active (non-comment) static import for ${filename}`,
    );
    const bytes = loadFixtureBytes(coreRel);
    totalBytes += bytes.byteLength;
    const mod = new WebAssembly.Module(bytes);
    assert.equal(WebAssembly.Module.imports(mod).length, 0, `${filename} must have 0 WASM imports`);
  }
  assert.ok(totalBytes <= 2 * 1024 * 1024, `20 Zig cores total (${totalBytes} B) must fit <= 2 MiB workerd bundle budget`);
});

test("F9.T1.4 — Node/Container verifier path deterministically verifies native guest-WASM (wasm4 & microw8) (oracle: PROJECT.md F9 wasm4/microw8 verifier path)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const ctx = createLeaderboardRunsEnv(t);

  for (const sysId of ["wasm4", "microw8"]) {
    const rom = loadFixtureBytes(`${sysId}/beacon.wasm`);
    const raw = await createSystemAdapter(sysId);
    const wrapped = replay.createRecordedAdapter(raw, {
      systemId: sysId,
      profileId: raw.describe().profileId,
      cartridgeSha256: sha256Hex(rom),
      keyframeInterval: 1,
    });
    let encoded;
    try {
      assertRecordedAdapterContract(wrapped);
      assert.equal((await wrapped.load(rom)).ok, true);
      wrapped.runFrame();
      wrapped.runFrame();
      encoded = replay.encodeVmReplayToRunFrames(wrapped.getReplayRecording(), {
        appId: `${sysId}-beacon`,
        modeRoot: "system",
      });
    } finally {
      wrapped.dispose?.();
    }

    const res = await verifier.verifyVmRun({
      env: ctx.env,
      header: encoded.header,
      frames: encoded.frames,
      romBytes: rom,
      maxFrames: 100,
    });
    assert.equal(res.ok, true, `${sysId} server replay verification failed: ${JSON.stringify(res)}`);
    assert.equal(res.receipt?.format, "id.run.receipt/v1", `${sysId} verifier must mint Ed25519 receipt`);
  }
});

test("F9.T1.5 — End-to-end /try/runs pipeline persists verified VM run to runs_public and increments publicReplayCounts (oracle: PROJECT.md F9 & runs.mjs publicReplayCounts)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const watch = await loadContractModule("platforms/vm-watch.mjs", ["findWatchDescriptor", "resolveWatchDescriptor"]);
  await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(1);

  const { rom, romSha, encoded } = await recordZztBeaconRun(replay, watch);
  // Seed ROM bytes into R2 PACKAGES so /try/runs server verifier can load pinned bytes
  await ctx.packages.put(`cartridges/sha256/${romSha}`, rom);
  await ctx.packages.put(`cartridges/${romSha}`, rom);

  const header = {
    ...encoded.header,
    runId: "r5_zzt_verified_run_0001",
    appId: "zzt-beacon-hall",
    participants: [actor.id],
    consent: { privateArchive: true, publicGraph: true },
  };

  assert.equal((await publicReplayCounts(ctx.d1)).get("zzt-beacon-hall") ?? 0, 0);

  await ctx.runsPost("start", { header }, { viewer: actor });
  await ctx.runsPost(`${header.runId}/frames`, { frames: encoded.frames }, { viewer: actor });
  const verified = await ctx.runsPost(
    `${header.runId}/verify`,
    {},
    { viewer: actor, verifyContext: { romBytes: rom } },
  );
  assert.equal(verified.body?.ok ?? verified.body?.verified, true, `Run verify failed: ${JSON.stringify(verified.body)}`);

  const counts = await publicReplayCounts(ctx.d1);
  assert.equal(
    counts.get("zzt-beacon-hall"),
    1,
    `publicReplayCounts must increment to 1 after verified public VM run (got ${counts.get("zzt-beacon-hall")})`,
  );
});

test("F9.T1.6 — Option 3 Host ABI telemetry events are server-replayed and corroborated into verified_host_abi receipt (oracle: PROJECT.md F5 & F9)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  await loadContractModule("platforms/vm-telemetry.mjs");
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const ctx = createLeaderboardRunsEnv(t);

  const rom = buildWasm4TelemetryGuest({ kind: "score", boardId: 0, value: 880 });
  const raw = await createSystemAdapter("wasm4", { extraOpts: { enableTelemetry: true } });
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartridgeSha256: sha256Hex(rom),
    enableTelemetry: true,
    keyframeInterval: 1,
  });
  let encoded;
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    wrapped.runFrame();
    encoded = replay.encodeVmReplayToRunFrames(wrapped.getReplayRecording(), {
      appId: "wasm4-optin-telem",
      modeRoot: "system",
    });
  } finally {
    wrapped.dispose?.();
  }

  const res = await verifier.verifyVmRun({
    env: ctx.env,
    header: encoded.header,
    frames: encoded.frames,
    romBytes: rom,
    maxFrames: 100,
  });
  assert.equal(res.ok, true, `Option 3 server verification failed: ${JSON.stringify(res)}`);
  assert.equal(res.verificationTier, "verified_host_abi", `Expected verified_host_abi tier, got "${res.verificationTier}"`);
  assert.equal(res.score, 880, "Server replay must corroborate telemetry score 880");
  assert.equal(res.receipt?.format, "id.run.receipt/v1");
});
