// Round 5 E2E Tier 4 (Real-World Application Scenarios): S1–S9 end-to-end journeys.
// Strict opaque-box: binds ONLY to public Interface Contracts in PROJECT.md.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import test from "node:test";

import { canonicalRunJson } from "../../../id/examples/roc-web-wasm/web/live-session.mjs";
import { verifyPeerReceipt } from "../../player/club/score-proof.mjs";
import { validateDiagnostics } from "../../platforms/adapter-contract.mjs";
import { defaultRegistry } from "../../platforms/system-registry.mjs";
import { Catalog } from "../../src/catalog.mjs";
import { publicReplayCounts } from "../../src/runs.mjs";
import { discoverApp } from "../../src/store.mjs";
import {
  ALL_23_ZIG_SYSTEMS,
  ALL_25_SYSTEMS,
  CORE_WASM_REL_ALL_23,
  POSITIVE_FIXTURES,
  PRE_R5_FB_BASELINES,
  REPO_ROOT,
  assertRecordedAdapterContract,
  buildWasm4TelemetryGuest,
  createFakeDom,
  createLeaderboardRunsEnv,
  createMockCatalogDb,
  createSyntheticWatchMockAdapter,
  createSystemAdapter,
  extractBoardRows,
  fileExists,
  getFrameRgba,
  inspectWasmBinary,
  liveSessionApi,
  loadContractModule,
  loadFixtureBytes,
  runPython,
  sha256Hex,
  unwrapPbUpsert,
} from "./harness.mjs";

const WATCH_EXPORTS = [
  "resolveWatchDescriptor",
  "createWatchEvaluator",
  "findWatchDescriptor",
];

const REPLAY_EXPORTS = [
  "createRecordedAdapter",
  "replayVmRecording",
  "encodeVmReplayToRunFrames",
  "decodeRunFramesToVmReplay",
];

const PB_EXPORTS = [
  "buildPersonalBestKey",
  "createPersonalBestEnvelope",
  "validatePersonalBestEnvelope",
  "upsertPersonalBestRecord",
];

test("S1 — Z-Machine turn replay -> RAM-watch score/moves -> server Ed25519 receipt -> multi-board leaderboard (oracle: end-to-end interactive fiction scenario)", async (t) => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);
  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(1);

  const rom = loadFixtureBytes("zmachine/beacon.z3");
  const romSha = sha256Hex(rom);
  await ctx.packages.put(`cartridges/sha256/${romSha}`, rom);

  const desc =
    watch.findWatchDescriptor({ systemId: "zmachine", cartridgeSha256: romSha }) ??
    watch.resolveWatchDescriptor({
      schema: "id.vm-watch/v1",
      descriptorId: "zmachine/beacon-z3",
      systemId: "zmachine",
      extends: "pattern:zmachine-v3-standard",
    });

  // 1) Play turn sequence under automatic recorder + live RAM watch
  const raw = await createSystemAdapter("zmachine", { useCoreModule: true });
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "zmachine",
    profileId: raw.describe().profileId,
    cartridgeId: "zmachine/beacon-z3",
    cartridgeSha256: romSha,
    watchDescriptor: desc,
    keyframeInterval: 1,
  });
  let encoded;
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    wrapped.runFrame();
    wrapped.sendText("look");
    wrapped.runFrame();
    wrapped.sendText("score");
    wrapped.runFrame();
    const rec = wrapped.getReplayRecording();
    assert.equal(rec.schema, "id.vm-replay/v1");
    assert.ok(rec.checkpoints.length >= 1, "Turn-based Z-Machine must capture per-turn checkpoints");
    encoded = replay.encodeVmReplayToRunFrames(rec, { appId: "zmachine-beacon", modeRoot: "system", boardId: "main" });
  } finally {
    wrapped.dispose?.();
  }

  // 2) Server deterministic replay + Ed25519 receipt minting
  const ver = await verifier.verifyVmRun({
    env: ctx.env,
    header: encoded.header,
    frames: encoded.frames,
    romBytes: rom,
    watchDescriptor: desc,
  });
  assert.equal(ver.ok, true, `Z-Machine server verify failed: ${JSON.stringify(ver)}`);
  assert.equal(ver.receipt?.systemId, "zmachine");
  assert.ok(ver.receipt?.ramWatchId, "Z-Machine receipt must bind ramWatchId");

  const keyInfo = await ctx.env.runKey();
  assert.equal(await verifyPeerReceipt(ver.receipt, keyInfo.publicKey, canonicalRunJson), true);

  // 3) Upload through /try/runs -> D1 -> GET /try/league/api
  const header = { ...encoded.header, runId: "r5_s1_zmachine_0001", appId: "zmachine-beacon", participants: [actor.id], consent: { privateArchive: true, publicGraph: true } };
  await ctx.runsPost("start", { header }, { viewer: actor });
  await ctx.runsPost(`${header.runId}/frames`, { frames: encoded.frames }, { viewer: actor });
  await ctx.runsPost(`${header.runId}/verify`, {}, { viewer: actor, verifyContext: { romBytes: rom } });

  const lb = await ctx.leagueGet({ scope: "zmachine-beacon" });
  assert.equal(extractBoardRows(lb.body).length, 1, "Verified Z-Machine run must appear in default verified_tier standings");
  assert.equal(sha256Hex(rom), romSha, "Original Z-Machine ROM must remain completely unmodified");
});

test("S2 — ZZT World multi-board progression + replay + RAM-watch + server receipt + Super cabinet + Player replay viewer (oracle: full-stack cartridge user journey)", async (t) => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const cabinet = await loadContractModule("super/cabinet.mjs", ["fetchCabinetScores", "isReplayCapable"]);
  const viewerMod = await loadContractModule("player/replay-viewer.mjs", ["createReplayController", "classifyRunTrust"]);
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);

  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(1);
  const imposter = ctx.makeLeagueActor(2);
  const appId = "zzt-beacon-hall";

  const rom = loadFixtureBytes("zzt/beacon_hall.zzt");
  const romSha = sha256Hex(rom);
  await ctx.packages.put(`cartridges/sha256/${romSha}`, rom);
  const desc = watch.findWatchDescriptor({ systemId: "zzt", cartridgeSha256: romSha });
  assert.ok(desc, "Built-in watch descriptor for zzt/beacon_hall.zzt must exist");

  // 1) Play ZZT, observe live watch HUD, scrub backward, export replay
  const raw = await createSystemAdapter("zzt", { useCoreModule: true });
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "zzt",
    profileId: raw.describe().profileId,
    cartridgeId: "zzt/beacon-hall",
    cartridgeSha256: romSha,
    watchDescriptor: desc,
    keyframeInterval: 1,
  });
  let encoded;
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    wrapped.runFrame();
    const fbFrame1 = sha256Hex(getFrameRgba(wrapped));
    wrapped.setInput({ dir: "right" }); // collects gem (+10 score)
    wrapped.runFrame();
    assert.ok(wrapped.getLiveWatchHud(), "Live watch HUD must be active");
    encoded = replay.encodeVmReplayToRunFrames(wrapped.getReplayRecording(), { appId, modeRoot: "system", boardId: "main" });

    // Scrub backward to frame 1 and confirm exact state rollback
    await wrapped.seekToFrame(1);
    assert.equal(sha256Hex(getFrameRgba(wrapped)), fbFrame1);
  } finally {
    wrapped.dispose?.();
  }

  // 2) Submit to /try/runs & verify server-side
  const header = { ...encoded.header, runId: "r5_s2_zzt_journey_01", appId, participants: [actor.id], consent: { privateArchive: true, publicGraph: true } };
  await ctx.runsPost("start", { header }, { viewer: actor });
  await ctx.runsPost(`${header.runId}/frames`, { frames: encoded.frames }, { viewer: actor });
  await ctx.runsPost(`${header.runId}/verify`, {}, { viewer: actor, verifyContext: { romBytes: rom } });

  // Also seed an inflated self_reported entry from another user
  await ctx.leaguePost({ scope: appId }, { op: "submit_self_reported", boardId: "main", score: 999999 }, { viewer: imposter });

  // 3) Verify replay count & Catalog integration
  const counts = await publicReplayCounts(ctx.d1);
  assert.equal(counts.get(appId), 1);
  const catDb = createMockCatalogDb();
  t.after(() => catDb.close());
  const catalog = new Catalog(catDb.sql, [
    { id: appId, namespace: "id", name: appId, title: "ZZT Beacon Hall", kind: "cartridge" },
  ]);
  const setRes = catalog.setReplayCounts(counts);
  assert.equal(setRes.count, 1, "Catalog.setReplayCounts must persist 1 replay-count entry");
  assert.equal(catalog.lookup(appId).id, appId, "Catalog.lookup must resolve seeded cartridge");
  const page = catalog.page(actor, {});
  const listing = page.listings.find((l) => l.id === appId);
  assert.equal(listing?.replays, 1, "Catalog.page() listing must report replays === 1");

  // 4) Super cabinet default view shows verified score=10 and ZERO self_reported clutter
  assert.equal(cabinet.isReplayCapable({ id: appId, kind: "cartridge", systemId: "zzt" }), true);
  const wiredFetch = async (url) => {
    const u = new URL(url, ctx.origin);
    if (u.pathname === "/try/league/api") {
      const r = await ctx.leagueGet(u.search, { expectedStatus: null });
      return new Response(JSON.stringify(r.body), { status: r.status, headers: { "content-type": "application/json" } });
    }
    if (u.pathname === "/try/runs") {
      const r = await ctx.runsGet(u.search, { expectedStatus: null });
      return new Response(JSON.stringify(r.body), { status: r.status, headers: { "content-type": "application/json" } });
    }
    return new Response("{}", { status: 404 });
  };

  const cabScores = await cabinet.fetchCabinetScores({ id: appId }, { fetchImpl: wiredFetch });
  assert.equal(cabScores.scores.length, 1, "Super cabinet default board must show only the verified ZZT entry");
  assert.equal(cabScores.scores[0].score, 10);

  // 5) Open verified replay in Player Replay Viewer and scrub
  const ver = await verifier.verifyVmRun({ env: ctx.env, header: encoded.header, frames: encoded.frames, romBytes: rom, watchDescriptor: desc });
  assert.equal(ver.ok, true);
  const vmBundle = { header: encoded.header, frames: encoded.frames, romBytes: rom, summary: { receipt: ver.receipt } };
  const trustRes = viewerMod.classifyRunTrust(vmBundle, {
    verified: true,
    receiptChecked: true,
    receiptTrust: "verified",
    verificationTier: ver.verificationTier,
  });
  assert.ok(trustRes && String(trustRes.key ?? trustRes.label ?? "").toLowerCase().includes("verif"));
  assert.equal(
    viewerMod.classifyRunTrust({ ...vmBundle, summary: { verificationTier: "verified_replay" } }, null)?.key,
    "self_reported",
  );
  const dom = createFakeDom({ href: "https://id.test/try/player/replays/" });
  try {
    const ctrl = viewerMod.createReplayController(
      { header: encoded.header, frames: encoded.frames, summary: { receipt: ver.receipt } },
      { deps: liveSessionApi, romBytes: rom },
    );
    t.after(() => ctrl.close?.());
    const verOut = await ctrl.verify();
    assert.equal(
      verOut?.verified,
      true,
      `Replay viewer verify() must genuinely verify VM bundle (verified===true), got ${JSON.stringify(verOut)}`,
    );
    ctrl.seek(2);
    assert.equal(ctrl.cursor, 2);
    assert.ok(ctrl.currentView() !== null && ctrl.currentView() !== undefined);
  } finally {
    dom.restore();
  }
});

test("S3 — Racing multi-track time-trial (ASC timeMs, laps, bestLapMs, splitsMs) + tiebreakers + verified vs self-reported isolation (oracle: racing leaderboard scenario)", async (t) => {
  await loadContractModule("src/board-specs.mjs");
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);
  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-s3-grand-prix";

  const d1 = ctx.makeLeagueActor(1);
  const d2 = ctx.makeLeagueActor(2);
  const d3 = ctx.makeLeagueActor(3);

  // Track 1: d1 and d2 tie on total timeMs (40000), broken by bestLapMs ASC (12500 < 13100); d3 is 38200 (#1)
  await ctx.leaguePost({ scope }, { op: "submit_self_reported", boardId: "track:oval:race", score: 40000, metric: "timeMs", sortDirection: "asc", metrics: { timeMs: 40000, laps: 3, bestLapMs: 13100, splitsMs: [13400, 13100, 13500] } }, { viewer: d1 });
  await ctx.leaguePost({ scope }, { op: "submit_self_reported", boardId: "track:oval:race", score: 40000, metric: "timeMs", sortDirection: "asc", metrics: { timeMs: 40000, laps: 3, bestLapMs: 12500, splitsMs: [13800, 12500, 13700] } }, { viewer: d2 });
  await ctx.leaguePost({ scope }, { op: "submit_self_reported", boardId: "track:oval:race", score: 38200, metric: "timeMs", sortDirection: "asc", metrics: { timeMs: 38200, laps: 3, bestLapMs: 12400, splitsMs: [12900, 12400, 12900] } }, { viewer: d3 });

  // Track 2: independent board
  await ctx.leaguePost({ scope }, { op: "submit_self_reported", boardId: "track:canyon:lap", score: 19500, metric: "timeMs", sortDirection: "asc", metrics: { timeMs: 19500, laps: 1, bestLapMs: 19500 } }, { viewer: d1 });

  // Verified default hides self-reported racing claims
  const def = await ctx.leagueGet({ scope, boardId: "track:oval:race" });
  assert.equal(extractBoardRows(def.body).length, 0);
  assert.equal(def.body.selfReportedAvailable, true);

  // Opt-in reveals exact ASC + bestLapMs tiebreaker order
  const opt = await ctx.leagueGet({ scope, boardId: "track:oval:race", trust: "self_reported", includeSelfReported: "1" });
  const rows = extractBoardRows(opt.body);
  assert.deepEqual(rows.map((r) => r.playerId ?? r.id), [d3.id, d2.id, d1.id]);
  assert.equal(rows[0].metrics.laps, 3);
  assert.deepEqual(rows[0].metrics.splitsMs, [12900, 12400, 12900]);

  // Track 2 remains strictly isolated
  const t2 = await ctx.leagueGet({ scope, boardId: "track:canyon:lap", trust: "self_reported", includeSelfReported: "1" });
  assert.equal(extractBoardRows(t2.body).length, 1);
  assert.equal(extractBoardRows(t2.body)[0].score ?? extractBoardRows(t2.body)[0].value, 19500);
});

test("S4 — Platformer multi-level speedrun + completionPct + deaths + coins + RAM-watch level transitions (oracle: platformer progression & multi-board scenario)", async (t) => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);
  await loadContractModule("src/board-specs.mjs");
  const ctx = createLeaderboardRunsEnv(t);

  // 1) Watch engine tracks 3 level transitions with score/coins/deaths
  const mock = createSyntheticWatchMockAdapter({ ramSize: 512, targetHz: 60 });
  const desc = watch.resolveWatchDescriptor({
    schema: "id.vm-watch/v1",
    descriptorId: "test/s4-platformer",
    systemId: "nes",
    fields: {
      level: { domain: "ram", addr: 0x00, type: "u8" },
      coins: { domain: "ram", addr: 0x01, type: "u16le" },
      deaths: { domain: "ram", addr: 0x03, type: "u8" },
      completionPct: { domain: "ram", addr: 0x04, type: "u8" },
    },
    lifecycle: {
      startWhen: { op: "gt", left: { ref: "level" }, right: 0 },
      levelKey: { ref: "level" },
      terminalWhen: { op: "gte", left: { ref: "completionPct" }, right: 100 },
    },
    boards: [
      { boardId: "main", label: "Level Clear", kind: "level_score", metric: "level", sort: "desc", value: { ref: "level" } },
      { boardId: "speedrun", label: "Any% Time", kind: "speedrun", metric: "timeMs", sort: "asc", value: { op: "frameTimeMs" } },
    ],
  });

  const dv = new DataView(mock._ram.buffer);
  const ev = watch.createWatchEvaluator(desc, mock);
  for (let lvl = 1; lvl <= 3; lvl++) {
    mock._ram[0x00] = lvl;
    dv.setUint16(0x01, lvl * 30, true);
    mock._ram[0x03] = lvl === 2 ? 1 : 0;
    mock._ram[0x04] = lvl === 3 ? 100 : lvl * 33;
    for (let f = 0; f < 10; f++) {
      mock.runFrame();
      ev.sample((lvl - 1) * 10 + f + 1);
    }
  }
  const watchRes = ev.finalize();
  assert.equal(watchRes.valid, true);
  assert.equal(watchRes.terminal, true);
  assert.ok(watchRes.levels.length >= 3, "Must track all 3 level transitions");

  // 2) Submit platformer runs to multi-board league backend & check tiebreakers
  const scope = "r5-s4-platformer";
  const speedBoard = watchRes.boards.find((b) => b.boardId === "speedrun");
  const p1 = ctx.makeLeagueActor(1);
  const p2 = ctx.makeLeagueActor(2);
  await ctx.leaguePost({ scope }, { op: "submit_self_reported", boardId: "level:all", score: 3, metric: "level", sortDirection: "desc", metrics: { level: 3, completionPct: 100, deaths: 1, coins: 90, timeMs: speedBoard.value } }, { viewer: p1 });
  await ctx.leaguePost({ scope }, { op: "submit_self_reported", boardId: "level:all", score: 3, metric: "level", sortDirection: "desc", metrics: { level: 3, completionPct: 100, deaths: 0, coins: 60, timeMs: speedBoard.value + 500 } }, { viewer: p2 });

  const lb = await ctx.leagueGet({ scope, boardId: "level:all", trust: "self_reported", includeSelfReported: "1" });
  const rows = extractBoardRows(lb.body);
  assert.equal(rows[0].playerId ?? rows[0].id, p2.id, "Deathless clear (deaths=0) must win platformer tiebreaker");
});

test("S5 — Arena competitive match series (W/L/D, K/D/A, KDA, Elo, winRate) + verified vs self-reported isolation + Pool hard-exclusion (oracle: competitive match scenario)", async (t) => {
  await loadContractModule("src/board-specs.mjs");
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);
  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-s5-arena";
  const champ = ctx.makeLeagueActor(1);
  const rival = ctx.makeLeagueActor(2);

  // 3-match series: champ wins 2, draws 1
  await ctx.leaguePost({ scope }, { op: "record_match", boardId: "match:elo", outcome: "win", opponentId: rival.id, kills: 12, deaths: 2, assists: 4 }, { viewer: champ });
  await ctx.leaguePost({ scope }, { op: "record_match", boardId: "match:elo", outcome: "win", opponentId: rival.id, kills: 10, deaths: 3, assists: 5 }, { viewer: champ });
  await ctx.leaguePost({ scope }, { op: "record_match", boardId: "match:elo", outcome: "draw", opponentId: rival.id, kills: 5, deaths: 5, assists: 5 }, { viewer: champ });

  const lb = await ctx.leagueGet({ scope, boardId: "match:elo", includeSelfReported: "1", trust: "all" });
  const champRow = extractBoardRows(lb.body).find((r) => (r.playerId ?? r.id) === champ.id);
  assert.ok(champRow, "Champion row must exist");
  const ms = champRow.matchStats ?? champRow.metrics;
  assert.equal(ms.wins, 2);
  assert.equal(ms.losses, 0);
  assert.equal(ms.draws, 1);
  assert.equal(ms.kills, 27);
  assert.equal(ms.deaths, 10);
  assert.equal(ms.assists, 14);
  assert.equal(ms.kda, 4.1, "(27 + 14) / 10 must equal 4.1");
  assert.ok(Math.abs(ms.winRate - 2 / 3) < 0.001, `Expected winRate ~0.667, got ${ms.winRate}`);
  assert.ok(ms.elo > 1200, "Series winner Elo must increase above 1200");

  // Pool remains 100% excluded even for record_match
  const poolMatch = await ctx.leaguePost(
    { scope: "super-backroom-pool" },
    { op: "record_match", boardId: "match:elo", outcome: "win", opponentId: rival.id, kills: 1, deaths: 0, assists: 0 },
    { viewer: champ, expectedStatus: 403 },
  );
  assert.equal(poolMatch.body.reason, "pool_has_no_score");
});

test("S6 — Non-scored utility & unconfigured ROM with Option 4 local PB (id.vm-pb/v1) hidden by default and viewable on opt-in lookup (oracle: Option 4 universal fallback scenario)", async (t) => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", ["findWatchDescriptor"]);
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const saveEnv = await loadContractModule("platforms/save-envelope.mjs", [...PB_EXPORTS, "buildSaveKey", "createMemorySaveStore"]);
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);
  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(1);

  // Construct a new unconfigured CHIP-8 ROM (valid base_smoke padded with 2 zero bytes -> unique unconfigured SHA-256)
  const baseRom = loadFixtureBytes("chip8/base_smoke.ch8");
  const rom = new Uint8Array(baseRom.length + 2);
  rom.set(baseRom, 0);
  const romSha = sha256Hex(rom);
  assert.equal(watch.findWatchDescriptor({ systemId: "chip8", cartridgeSha256: romSha }), null, "New unconfigured ROM must have no RAM watch descriptor");

  // 1) Automatic replay STILL works without RAM watch + local PB survives save restore
  const raw = await createSystemAdapter("chip8");
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "chip8",
    profileId: raw.describe().profileId,
    cartridgeSha256: romSha,
    keyframeInterval: 1,
  });
  const saveStore = saveEnv.createMemorySaveStore({ maxEntries: 16 });
  const sharedKv = new Map();
  const saveKey = saveEnv.buildSaveKey("chip8", "chip8", romSha);
  const pbKey = saveEnv.buildPersonalBestKey({ systemId: "chip8", profileId: "chip8", cartDigestSha256: romSha });
  assert.notEqual(saveKey, pbKey);
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    wrapped.runFrame();
    const snapEnv = wrapped.snapshot().envelope;
    assert.equal(saveStore.put(snapEnv).ok, true);
    sharedKv.set(saveKey, snapEnv);
    wrapped.runFrame();

    let pb = saveEnv.createPersonalBestEnvelope({ systemId: "chip8", profileId: "chip8", cartId: "chip8/unconfigured-new", sha256: romSha, records: [] });
    pb = unwrapPbUpsert(
      saveEnv.upsertPersonalBestRecord(pb, { boardId: "speedrun", metric: "timeMs", sort: "asc", value: 12345, recordedAt: 1 }),
    );
    assert.equal(saveStore.put(pb).ok, false, "createMemorySaveStore must reject id.vm-pb/v1");
    sharedKv.set(pbKey, pb);

    assert.equal(wrapped.restore(saveStore.get("chip8", "chip8", romSha)).ok, true);
    assert.equal(sharedKv.get(pbKey).records[0].value, 12345);
    assert.equal(wrapped.getReplayRecording().schema, "id.vm-replay/v1");
  } finally {
    wrapped.dispose?.();
  }

  // 2) Both scoreless utility ("notes-wall") and unconfigured ROM support opt-in self-reported lookup while hidden by default
  const utilDisc = discoverApp({ id: "notes-wall", name: "Notes Wall", kind: "app", programKind: "local-service" });
  assert.equal(utilDisc.leaderboardSupport?.excluded, false);
  assert.equal(utilDisc.leaderboardSupport?.selfReportedLookup ?? utilDisc.leaderboardSupport?.selfReportedAvailable, true);

  for (const scope of ["notes-wall", "glulx-beacon"]) {
    await ctx.leaguePost({ scope }, { op: "submit_self_reported", boardId: "main", score: 50 }, { viewer: actor });
    const def = await ctx.leagueGet({ scope });
    assert.equal(extractBoardRows(def.body).length, 0);
    assert.ok(!def.body.selfReportedRows?.length);
    assert.equal(def.body.selfReportedAvailable, true);

    const opt = await ctx.leagueGet({ scope, trust: "self_reported" });
    assert.equal(extractBoardRows(opt.body).length, 1);
    assert.equal(extractBoardRows(opt.body)[0].verificationTier, "self_reported");
  }
});

test("S7 — All-25-VM smoke replay + periodic snapshot + zero-impact audit (uxn/deny-probe.rom + 20/20 zero-import Zig cores + bit-exact baselines) (oracle: 25-VM determinism & zero-impact guarantee)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  await loadContractModule("platforms/vm-telemetry.mjs");

  // 1) Verify all 20 unique Zig cores remain 0-import W3C WASM
  const seenCores = new Set();
  for (const sysId of ALL_23_ZIG_SYSTEMS) {
    const coreRel = CORE_WASM_REL_ALL_23[sysId];
    if (seenCores.has(coreRel)) continue;
    seenCores.add(coreRel);
    const check = inspectWasmBinary(loadFixtureBytes(coreRel));
    assert.equal(check.ok, true, `${coreRel} failed W3C WASM check: ${check.errors.join("; ")}`);
    assert.equal(check.imports.length, 0);
  }
  assert.equal(seenCores.size, 20);

  // 2) Verify uxn/deny-probe.rom 100% preserved
  const uxnAdapter = await createSystemAdapter("uxn", { useCoreModule: true });
  try {
    assert.equal((await uxnAdapter.load(loadFixtureBytes("uxn/deny-probe.rom"))).ok, true);
    uxnAdapter.runFrame();
    const denials = uxnAdapter.getDeviceDenials();
    assert.equal(denials.total, 16);
    assert.equal(denials.byDevice["reserved-0xf0"], 2);
  } finally {
    uxnAdapter.dispose?.();
  }

  // 3) Run all 25 VMs through createRecordedAdapter -> 2 frames -> bit-exact pre-R5 FB + checkpoint + headless replay parity
  for (const sysId of ALL_25_SYSTEMS) {
    const rom = loadFixtureBytes(POSITIVE_FIXTURES[sysId]);
    const useCoreModule = ALL_23_ZIG_SYSTEMS.includes(sysId);
    const raw = await createSystemAdapter(sysId, { useCoreModule });
    const wrapped = replay.createRecordedAdapter(raw, {
      systemId: sysId,
      profileId: raw.describe().profileId,
      cartridgeSha256: sha256Hex(rom),
      keyframeInterval: 2,
    });
    let rec;
    try {
      assertRecordedAdapterContract(wrapped);
      assert.equal((await wrapped.load(rom)).ok, true, `${sysId} load failed`);
      wrapped.runFrame();
      wrapped.runFrame();
      assert.equal(
        sha256Hex(getFrameRgba(wrapped)).slice(0, 16),
        PRE_R5_FB_BASELINES[sysId],
        `${sysId} diverged from pre-R5 baseline`,
      );
      assert.equal(validateDiagnostics(wrapped.getDiagnostics()).ok, true, `${sysId} diagnostic keys polluted`);
      rec = wrapped.getReplayRecording();
      assert.ok(rec.checkpoints.length >= 1, `${sysId} must record >=1 periodic checkpoint`);
    } finally {
      wrapped.dispose?.();
    }

    const fresh = await createSystemAdapter(sysId, { useCoreModule });
    try {
      const replayed = await replay.replayVmRecording({
        adapter: fresh,
        romBytes: rom,
        recording: rec,
        verifyCheckpoints: true,
      });
      assert.equal(replayed.ok, true, `${sysId} headless replay failed: ${JSON.stringify(replayed.mismatch)}`);
      assert.equal(replayed.finalStateSha256, rec.finalStateSha256);
    } finally {
      fresh.dispose?.();
    }
  }
});

test("S8 — Full 25/25 VM commercial-safe vendor catalog pipeline (check_licenses -> vendor_sync -> PXT-TS compile -> catalog.py index -> /try/system/ picker) (oracle: end-to-end vendor ecosystem scenario)", async () => {
  // 1) License & vendor lock checks
  assert.equal(runPython("pkgs/id/scripts/check_licenses.py", ["--check"]).status, 0);
  const vs = runPython("pkgs/id/scripts/vendor_sync.py", ["--check", "--json"]);
  assert.equal(vs.status, 0, vs.stderr);
  const vsJson = JSON.parse(vs.stdout);
  assert.equal(vsJson.ok, true);
  assert.ok(vsJson.totalCartridges >= 1000, `Expected >=1000 locked cartridges, got ${vsJson.totalCartridges}`);

  // 2) Verify 25/25 VMs covered in lockfile
  const lock = JSON.parse(readFileSync(resolve(REPO_ROOT, "pkgs/id/scripts/vendor_lock.json"), "utf8"));
  const coveredVms = new Set();
  for (const s of Object.values(lock.sources)) {
    for (const c of s.cartridges ?? []) {
      coveredVms.add(c.systemId ?? c.cartridgeId?.split("/")[0] ?? s.systemId);
    }
  }
  for (const sys of defaultRegistry.list()) {
    assert.ok(coveredVms.has(sys.systemId), `VM ${sys.systemId} missing from vendor_lock.json`);
  }

  // 3) Compile MakeCode Arcade PXT-TS -> .mkcd and run it
  const compiler = await loadContractModule("platforms/cartridge-compiler.mjs", ["compileCartridgeSource"]);
  const compiled = await compiler.compileCartridgeSource({
    systemId: "makecode-arcade",
    files: [{ path: "main.ts", content: `scene.setBackgroundColor(2)\ngame.onUpdate(function () { info.changeScoreBy(1) })\n` }],
    spdx: "MIT",
  });
  assert.equal(compiled.ok, true);
  const mkAdapter = await createSystemAdapter("makecode-arcade");
  try {
    assert.equal((await mkAdapter.load(compiled.artifactBytes)).ok, true);
    mkAdapter.runFrame();
    assert.ok((mkAdapter.getDebugState().registers?.score ?? 0) >= 1);
  } finally {
    mkAdapter.dispose?.();
  }

  // 4) catalog.py check & vendored index consumed by /try/system/ picker
  assert.equal(runPython("pkgs/id-explorer/catalog.py", ["--check"]).status, 0);
  const candidatePaths = [
    "src/vendored-cartridges.json",
    "platforms/vendored-cartridges.json",
    "system/vendored-cartridges.json",
  ];
  const foundRel = candidatePaths.find((p) => fileExists(p));
  assert.ok(foundRel, "catalog.py vendored cartridge index must exist");
  const rawIndex = JSON.parse(readFileSync(resolve(REPO_ROOT, "pkgs/id-explorer", foundRel), "utf8"));
  const items = Array.isArray(rawIndex) ? rawIndex : rawIndex.cartridges ?? rawIndex.items ?? [];

  const sysMod = await loadContractModule("system/system.mjs", ["mergeAndFilterCartridges"]);
  const picked = sysMod.mergeAndFilterCartridges({
    builtIn: [],
    published: [],
    vendored: items.filter((i) => i.systemId === "makecode-arcade"),
    query: "",
  });
  assert.ok(picked.length >= 1);
  assert.match(picked[0].upstreamUrl, /\/[0-9a-f]{40}\//);
  assert.match(picked[0].vendorUrl, /\/[0-9a-f]{40}\//);
});

test("S9 — Option 3 opt-in Host ABI (wasm4 env.id_telemetry_v1 & fantasy '@IDTV1:') -> replay -> server verifyVmRun -> Ed25519 receipt with zero-impact proof (oracle: Option 3 end-to-end scenario)", async (t) => {
  const telemetry = await loadContractModule("platforms/vm-telemetry.mjs");
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const ctx = createLeaderboardRunsEnv(t);

  // 1) Parse fantasy console '@IDTV1:' trace stream
  const parseFn = telemetry.parseTelemetryTraceLine ?? telemetry.parseTraceTelemetry ?? telemetry.parseTelemetryLine;
  assert.equal(typeof parseFn, "function");
  const traceEv = parseFn("@IDTV1:finish,1,39400", 180);
  assert.ok(traceEv && traceEv.kind === "finish" && traceEv.boardId === 1 && traceEv.value === 39400);

  // 2) Record opt-in WASM-4 env.id_telemetry_v1 guest -> server verify -> Ed25519 receipt
  const optRom = buildWasm4TelemetryGuest({ kind: "score", boardId: 0, value: 1337 });
  const raw = await createSystemAdapter("wasm4", { extraOpts: { enableTelemetry: true } });
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartridgeSha256: sha256Hex(optRom),
    enableTelemetry: true,
    keyframeInterval: 1,
  });
  let encoded;
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(optRom)).ok, true);
    wrapped.runFrame();
    assert.equal(wrapped.getTelemetryEvents()[0]?.value, 1337);
    encoded = replay.encodeVmReplayToRunFrames(wrapped.getReplayRecording(), { appId: "wasm4-s9-optin", modeRoot: "system" });
  } finally {
    wrapped.dispose?.();
  }

  const ver = await verifier.verifyVmRun({
    env: ctx.env,
    header: encoded.header,
    frames: encoded.frames,
    romBytes: optRom,
  });
  assert.equal(ver.ok, true);
  assert.equal(ver.verificationTier, "verified_host_abi");
  assert.equal(ver.score, 1337);
  const keyInfo = await ctx.env.runKey();
  assert.equal(await verifyPeerReceipt(ver.receipt, keyInfo.publicKey, canonicalRunJson), true);

  // 3) Immediately prove zero impact on unmodified wasm4/beacon.wasm & uxn/deny-probe.rom
  const beaconAdapter = await createSystemAdapter("wasm4");
  try {
    assert.equal((await beaconAdapter.load(loadFixtureBytes("wasm4/beacon.wasm"))).ok, true);
    beaconAdapter.runFrame();
    beaconAdapter.runFrame();
    assert.equal(sha256Hex(getFrameRgba(beaconAdapter)).slice(0, 16), PRE_R5_FB_BASELINES.wasm4);
    assert.equal(beaconAdapter.getTelemetryEvents?.().length ?? 0, 0);
  } finally {
    beaconAdapter.dispose?.();
  }
});
