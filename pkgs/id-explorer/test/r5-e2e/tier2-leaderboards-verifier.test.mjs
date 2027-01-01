// Round 5 E2E Tier 2 (Boundary & Corner Cases — BVA):
// Leaderboards (F7: 6), 5-Tier Verification (F8: 5), Server VM Verifier (F9: 6) = 17 tests.
// Strict opaque-box: binds ONLY to public Interface Contracts in PROJECT.md.

import assert from "node:assert/strict";
import test from "node:test";

import { invalidateLeagueCache } from "../../src/league.mjs";
import { publicReplayCounts } from "../../src/runs.mjs";
import {
  assertRecordedAdapterContract,
  createLeaderboardRunsEnv,
  createSystemAdapter,
  extractBoardRows,
  loadContractModule,
  loadFixtureBytes,
  seedVerifiedVmRunRow,
  sha256Hex,
} from "./harness.mjs";

const REPLAY_EXPORTS = [
  "createRecordedAdapter",
  "replayVmRecording",
  "encodeVmReplayToRunFrames",
  "decodeRunFramesToVmReplay",
];

// ===========================================================================
// Feature F7 Boundaries (6 tests)
// ===========================================================================

test("F7.T2.1 — ASC best-score upsert: lower time replaces, worse higher time does NOT overwrite (oracle: ASC inverse upsert semantics)", async (t) => {
  await loadContractModule("src/board-specs.mjs");
  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-asc-upsert";
  const boardId = "track:sprint:lap";
  const actor = ctx.makeLeagueActor(1);

  await ctx.leaguePost(
    { scope },
    { op: "submit_self_reported", boardId, score: 40000, metric: "timeMs", sortDirection: "asc", metrics: { timeMs: 40000 } },
    { viewer: actor },
  );
  // Worse (higher) time must NOT replace 40000
  await ctx.leaguePost(
    { scope },
    { op: "submit_self_reported", boardId, score: 45000, metric: "timeMs", sortDirection: "asc", metrics: { timeMs: 45000 } },
    { viewer: actor },
  );
  const mid = await ctx.leagueGet({ scope, boardId, includeSelfReported: "1", trust: "self_reported" });
  assert.equal(extractBoardRows(mid.body)[0]?.score ?? extractBoardRows(mid.body)[0]?.value, 40000, "Worse higher timeMs must NOT overwrite ASC personal best");

  // Better (lower) time MUST replace 40000
  await ctx.leaguePost(
    { scope },
    { op: "submit_self_reported", boardId, score: 35000, metric: "timeMs", sortDirection: "asc", metrics: { timeMs: 35000 } },
    { viewer: actor },
  );
  const after = await ctx.leagueGet({ scope, boardId, includeSelfReported: "1", trust: "self_reported" });
  assert.equal(extractBoardRows(after.body)[0]?.score ?? extractBoardRows(after.body)[0]?.value, 35000, "Better lower timeMs MUST replace ASC personal best");
});

test("F7.T2.2 — KDA division-by-zero safety (deaths === 0) and 0-match winRate (oracle: KDA uses max(1, deaths) and never emits NaN/Infinity)", async (t) => {
  await loadContractModule("src/board-specs.mjs");
  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-kda-divzero";
  const a1 = ctx.makeLeagueActor(1);
  const a2 = ctx.makeLeagueActor(2);

  await ctx.leaguePost(
    { scope },
    {
      op: "record_match",
      boardId: "match:kda",
      outcome: "win",
      opponentId: a2.id,
      kills: 10,
      deaths: 0,
      assists: 5,
    },
    { viewer: a1 },
  );

  const { body } = await ctx.leagueGet({ scope, boardId: "match:kda", includeSelfReported: "1", trust: "all" });
  const row = extractBoardRows(body).find((r) => (r.playerId ?? r.id) === a1.id);
  assert.ok(row, "Player row must exist after match");
  const ms = row.matchStats ?? row.metrics;
  assert.equal(Number.isFinite(ms.kda), true, `KDA with 0 deaths must be finite, got ${ms.kda}`);
  assert.equal(ms.kda, 15, "(10 + 5) / max(1, 0) must equal 15");
  assert.equal(ms.winRate, 1, "1 win / 1 match must equal 1");
});

test("F7.T2.3 — Invalid/NaN/negative metrics, invalid boardId syntax, prototype pollution & forged server-owned keys rejected with 400 (oracle: strict input validation)", async (t) => {
  await loadContractModule("src/board-specs.mjs");
  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-bad-metrics";
  const actor = ctx.makeLeagueActor(1);

  const invalidPayloads = [
    { op: "submit_self_reported", boardId: "../etc/passwd", score: 100 },
    { op: "submit_self_reported", boardId: "main", score: -1, metric: "timeMs", sortDirection: "asc" },
    { op: "submit_self_reported", boardId: "main", score: "not-a-number" },
    { op: "record_match", boardId: "match:elo", outcome: "win", kills: -5, deaths: 1, assists: 0 },
    { op: "submit_self_reported", boardId: "main", score: 100, rank: 1 },
    '{"op":"submit_self_reported","boardId":"main","score":100,"__proto__":{"polluted":true}}',
  ];

  for (const payload of invalidPayloads) {
    const res = await ctx.leaguePost({ scope }, payload, { viewer: actor, expectedStatus: 400 });
    assert.equal(res.status, 400);
  }
  assert.equal(({}).polluted, undefined, "Object.prototype must never be polluted");
  const check = await ctx.leagueGet({ scope, includeSelfReported: "1", trust: "all" });
  assert.equal(extractBoardRows(check.body).length, 0, "Rejected POSTs must cause zero DB mutations");
});

test("F7.T2.4 — Numeric 0 is preserved as a valid finite metric on both ASC and DESC boards (oracle: 0 !== null)", async (t) => {
  await loadContractModule("src/board-specs.mjs");
  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(1);

  await ctx.leaguePost(
    { scope: "r5-zero-asc" },
    { op: "submit_self_reported", boardId: "track:0", score: 1, metric: "timeMs", sortDirection: "asc", metrics: { timeMs: 1, deaths: 0 } },
    { viewer: actor },
  );
  const g1 = await ctx.leagueGet({ scope: "r5-zero-asc", boardId: "track:0", includeSelfReported: "1", trust: "self_reported" });
  const r1 = extractBoardRows(g1.body)[0];
  assert.equal(r1?.score ?? r1?.value, 1, "ASC minimum timeMs=1 must be preserved");
  assert.equal(r1?.metrics?.deaths, 0, "Zero deaths metric must be preserved distinctly from null");

  await ctx.leaguePost(
    { scope: "r5-zero-desc" },
    { op: "submit_self_reported", boardId: "main", score: 0, metric: "points", sortDirection: "desc", metrics: { points: 0, deaths: 0 } },
    { viewer: actor },
  );
  const g2 = await ctx.leagueGet({ scope: "r5-zero-desc", boardId: "main", includeSelfReported: "1", trust: "self_reported" });
  assert.equal(extractBoardRows(g2.body)[0]?.score ?? extractBoardRows(g2.body)[0]?.value, 0, "DESC numeric 0 score must be preserved distinctly from null");
});

test("F7.T2.5 — Pagination (limit/offset) and aroundViewer preserve monotonic ASC order across 25 players (oracle: ASC pagination integrity)", async (t) => {
  await loadContractModule("src/board-specs.mjs");
  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-asc-page";
  const boardId = "track:grand:lap";

  for (let i = 1; i <= 25; i++) {
    const actor = ctx.makeLeagueActor(i);
    const timeMs = 30000 + (26 - i) * 100; // intentionally reverse-inserted
    await ctx.leaguePost(
      { scope },
      { op: "submit_self_reported", boardId, score: timeMs, metric: "timeMs", sortDirection: "asc", metrics: { timeMs } },
      { viewer: actor },
    );
  }

  const p1 = await ctx.leagueGet({ scope, boardId, includeSelfReported: "1", trust: "self_reported", limit: "10", offset: "0" });
  const p2 = await ctx.leagueGet({ scope, boardId, includeSelfReported: "1", trust: "self_reported", limit: "10", offset: "10" });
  const p3 = await ctx.leagueGet({ scope, boardId, includeSelfReported: "1", trust: "self_reported", limit: "10", offset: "20" });

  const all = [...extractBoardRows(p1.body), ...extractBoardRows(p2.body), ...extractBoardRows(p3.body)];
  assert.equal(all.length, 25, "Paginated slices must cover all 25 entries without gaps or duplicates");
  const ids = new Set(all.map((r) => r.playerId ?? r.id));
  assert.equal(ids.size, 25, "Paginated entries must contain 25 unique players");

  for (let i = 1; i < all.length; i++) {
    const prev = all[i - 1].score ?? all[i - 1].value;
    const cur = all[i].score ?? all[i].value;
    assert.ok(prev <= cur, `ASC pagination must be monotonically non-decreasing (${prev} <= ${cur} at index ${i})`);
  }

  // Exercise aroundViewer=1 around middle player #13 (score = 30000 + (26 - 13) * 100 = 31300, rank 13)
  const viewer13 = ctx.makeLeagueActor(13);
  const av = await ctx.leagueGet(
    { scope, boardId, includeSelfReported: "1", trust: "self_reported", aroundViewer: "1", limit: "5" },
    { viewer: viewer13 },
  );
  assert.ok(av.body.viewerRank, `aroundViewer=1 must return viewerRank, got ${JSON.stringify(av.body)}`);
  assert.equal(av.body.viewerRank.rank, 13, `Player 13 must have ASC rank 13, got ${av.body.viewerRank.rank}`);
  assert.equal(av.body.viewerRank.score, 31300, `Player 13 must have score 31300, got ${av.body.viewerRank.score}`);
  assert.ok(Array.isArray(av.body.viewerWindow) && av.body.viewerWindow.length >= 3, "aroundViewer=1 must return viewerWindow[]");
  assert.ok(
    av.body.viewerWindow.some((r) => (r.playerId ?? r.id) === viewer13.id && r.rank === 13),
    "viewerWindow must contain viewer13 at rank 13",
  );
  for (let i = 1; i < av.body.viewerWindow.length; i++) {
    const prev = av.body.viewerWindow[i - 1].score ?? av.body.viewerWindow[i - 1].value;
    const cur = av.body.viewerWindow[i].score ?? av.body.viewerWindow[i].value;
    assert.ok(prev <= cur, `aroundViewer viewerWindow must be monotonically non-decreasing ASC (${prev} <= ${cur})`);
  }
});

test("F7.T2.6 — Standard 1-1-3 competition ranking applies on tied ASC and multi-tiebreaker boards (oracle: 1224 competition ranking)", async (t) => {
  await loadContractModule("src/board-specs.mjs");
  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-asc-ties";
  const boardId = "track:tie:lap";

  await ctx.leaguePost({ scope }, { op: "submit_self_reported", boardId, score: 25000, metric: "timeMs", sortDirection: "asc", metrics: { timeMs: 25000, bestLapMs: 12500 } }, { viewer: ctx.makeLeagueActor(1) });
  await ctx.leaguePost({ scope }, { op: "submit_self_reported", boardId, score: 25000, metric: "timeMs", sortDirection: "asc", metrics: { timeMs: 25000, bestLapMs: 12500 } }, { viewer: ctx.makeLeagueActor(2) });
  await ctx.leaguePost({ scope }, { op: "submit_self_reported", boardId, score: 27000, metric: "timeMs", sortDirection: "asc", metrics: { timeMs: 27000, bestLapMs: 13500 } }, { viewer: ctx.makeLeagueActor(3) });

  const { body } = await ctx.leagueGet({ scope, boardId, includeSelfReported: "1", trust: "self_reported" });
  const rows = extractBoardRows(body);
  assert.equal(rows.length, 3);
  assert.deepEqual(
    rows.map((r) => r.rank),
    [1, 1, 3],
    `Exact ASC ties must use 1-1-3 competition ranking, got ${JSON.stringify(rows.map((r) => r.rank))}`,
  );
});

// ===========================================================================
// Feature F8 Boundaries (5 tests)
// ===========================================================================

test("F8.T2.1 — Anti-laundering: client CANNOT self-submit as any verified tier (verified_roc/replay/ram_watch/host_abi) (oracle: server authority over verificationTier)", async (t) => {
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);
  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-anti-launder";
  const actor = ctx.makeLeagueActor(1);

  for (const forgedTier of ["verified_roc", "verified_replay", "verified_ram_watch", "verified_host_abi"]) {
    const res = await ctx.leaguePost(
      { scope },
      { op: "submit_self_reported", boardId: "main", score: 99999, verificationTier: forgedTier },
      { viewer: actor, expectedStatus: null },
    );
    assert.ok(
      res.status === 400 || res.status === 403 || res.status === 200,
      `Unexpected status ${res.status}`,
    );
  }

  // Regardless of whether forged key was 400-rejected or stripped, default verified_tier MUST be empty!
  const def = await ctx.leagueGet({ scope });
  assert.equal(
    extractBoardRows(def.body).length,
    0,
    "Forged client verificationTier claims MUST NEVER appear on default verified_tier board",
  );
});

test("F8.T2.2 — Tampered D1 runs_public row fails closed on board read and disappears from default verified_tier (oracle: Ed25519 re-verification on read)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const watch = await loadContractModule("platforms/vm-watch.mjs", ["findWatchDescriptor", "resolveWatchDescriptor"]);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);
  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(1);

  // Create a genuine verified VM run via /try/runs
  const rom = loadFixtureBytes("zzt/beacon_hall.zzt");
  const romSha = sha256Hex(rom);
  const watchDesc =
    watch.findWatchDescriptor({ systemId: "zzt", cartridgeSha256: romSha }) ??
    watch.resolveWatchDescriptor({ schema: "id.vm-watch/v1", descriptorId: "zzt/beacon-hall", systemId: "zzt", extends: "pattern:zzt-world-standard" });

  const raw = await createSystemAdapter("zzt");
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "zzt",
    profileId: raw.describe().profileId,
    cartridgeSha256: romSha,
    watchDescriptor: watchDesc,
    keyframeInterval: 1,
  });
  let encoded;
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    wrapped.runFrame();
    wrapped.setInput({ dir: "right" });
    wrapped.runFrame();
    encoded = replay.encodeVmReplayToRunFrames(wrapped.getReplayRecording(), { appId: "zzt-tamper-test", modeRoot: "system", boardId: "main" });
  } finally {
    wrapped.dispose?.();
  }

  const ver = await verifier.verifyVmRun({ env: ctx.env, header: encoded.header, frames: encoded.frames, romBytes: rom, watchDescriptor: watchDesc });
  assert.equal(ver.ok, true);

  await ctx.packages.put(`cartridges/sha256/${romSha}`, rom);
  const header = { ...encoded.header, runId: "r5_tamper_d1_run_001", appId: "zzt-tamper-test", participants: [actor.id], consent: { privateArchive: true, publicGraph: true } };
  await ctx.runsPost("start", { header }, { viewer: actor });
  await ctx.runsPost(`${header.runId}/frames`, { frames: encoded.frames }, { viewer: actor });
  await ctx.runsPost(`${header.runId}/verify`, {}, { viewer: actor, verifyContext: { romBytes: rom } });

  const before = await ctx.leagueGet({ scope: "zzt-tamper-test" });
  assert.equal(extractBoardRows(before.body).length, 1, "Legitimate verified VM run must appear before tampering");

  // Directly tamper score in SQLite runs_public!
  ctx.d1.db.prepare("UPDATE runs_public SET score = 999999 WHERE run_id = ?").run(header.runId);
  invalidateLeagueCache(ctx.leagueStorage);

  const after = await ctx.leagueGet({ scope: "zzt-tamper-test" });
  assert.equal(
    extractBoardRows(after.body).length,
    0,
    "Tampered runs_public row MUST fail Ed25519 re-verification and disappear from default verified_tier",
  );
});

test("F8.T2.3 — Inflated self_reported score never shadows or outranks a player's verified entry (oracle: verified tier authority precedence)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const watch = await loadContractModule("platforms/vm-watch.mjs", ["findWatchDescriptor", "resolveWatchDescriptor"]);
  await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);
  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(1);
  const scope = "zzt-no-shadow";

  const rom = loadFixtureBytes("zzt/beacon_hall.zzt");
  const romSha = sha256Hex(rom);
  await ctx.packages.put(`cartridges/sha256/${romSha}`, rom);
  const raw = await createSystemAdapter("zzt");
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "zzt",
    profileId: raw.describe().profileId,
    cartridgeSha256: romSha,
    watchDescriptor: watch.findWatchDescriptor({ systemId: "zzt", cartridgeSha256: romSha }),
    keyframeInterval: 1,
  });
  let encoded;
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    wrapped.runFrame();
    wrapped.setInput({ dir: "right" });
    wrapped.runFrame();
    encoded = replay.encodeVmReplayToRunFrames(wrapped.getReplayRecording(), { appId: scope, modeRoot: "system", boardId: "main" });
  } finally {
    wrapped.dispose?.();
  }

  const header = { ...encoded.header, runId: "r5_no_shadow_run_001", appId: scope, participants: [actor.id], consent: { privateArchive: true, publicGraph: true } };
  await ctx.runsPost("start", { header }, { viewer: actor });
  await ctx.runsPost(`${header.runId}/frames`, { frames: encoded.frames }, { viewer: actor });
  await ctx.runsPost(`${header.runId}/verify`, {}, { viewer: actor, verifyContext: { romBytes: rom } });

  // Same player also submits inflated self_reported 999999
  await ctx.leaguePost({ scope }, { op: "submit_self_reported", boardId: "main", score: 999999 }, { viewer: actor });
  invalidateLeagueCache(ctx.leagueStorage);

  const def = await ctx.leagueGet({ scope });
  const rows = extractBoardRows(def.body);
  assert.equal(rows.length, 1);
  assert.equal(rows[0].score ?? rows[0].value, 10, "Default board must show verified score 10, never shadowed by self_reported 999999");
  assert.notEqual(rows[0].verificationTier, "self_reported");
});

test("F8.T2.4 — Withdrawn player is excluded from BOTH verified AND opt-in self_reported boards (oracle: uniform withdrawal across all 5 tiers)", async (t) => {
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);
  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-withdraw-all-tiers";
  const actor = ctx.makeLeagueActor(1);

  // Seed BOTH an Ed25519-signed verified_replay row AND a self_reported row for actor
  await seedVerifiedVmRunRow(ctx, {
    scope,
    actor,
    score: 222,
    boardId: "main",
    verificationTier: "verified_replay",
    runId: "r5_withdraw_verified_01",
  });
  await ctx.leaguePost({ scope }, { op: "submit_self_reported", boardId: "main", score: 555 }, { viewer: actor });
  invalidateLeagueCache(ctx.leagueStorage);

  const beforeDef = await ctx.leagueGet({ scope });
  const beforeDefRows = extractBoardRows(beforeDef.body);
  assert.equal(beforeDefRows.length, 1, "Seeded verified_replay row must appear before withdrawal");
  assert.equal(beforeDefRows[0].score ?? beforeDefRows[0].value, 222);
  assert.equal(beforeDefRows[0].verificationTier, "verified_replay");

  const beforeOpt = await ctx.leagueGet({ scope, includeSelfReported: "1", trust: "self_reported" });
  const beforeOptRows = extractBoardRows(beforeOpt.body);
  assert.equal(beforeOptRows.length, 1, "Submitted self_reported row must appear before withdrawal");
  assert.equal(beforeOptRows[0].score ?? beforeOptRows[0].value, 555);
  assert.equal(beforeOptRows[0].verificationTier, "self_reported");

  await ctx.leaguePost({ scope }, { action: "withdraw" }, { viewer: actor });
  invalidateLeagueCache(ctx.leagueStorage);

  const afterDef = await ctx.leagueGet({ scope });
  const afterOpt = await ctx.leagueGet({ scope, includeSelfReported: "1", trust: "self_reported" });
  assert.equal(extractBoardRows(afterDef.body).length, 0, "Withdrawn player must disappear from default verified_tier board");
  assert.equal(extractBoardRows(afterOpt.body).length, 0, "Withdrawn player must disappear from opt-in self_reported board too");
});

test("F8.T2.5 — Malformed includeSelfReported or invalid trust query params fail closed with 400 (oracle: strict query validation)", async (t) => {
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);
  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-bad-query";

  for (const qs of [
    { scope, includeSelfReported: "maybe" },
    { scope, trust: "bogus_tier" },
    { scope, trust: ["verified_tier", "self_reported"] },
  ]) {
    const res = await ctx.leagueGet(qs, { expectedStatus: 400 });
    assert.equal(res.status, 400, `Query ${JSON.stringify(qs)} must fail closed with HTTP 400`);
  }
});

// ===========================================================================
// Feature F9 Boundaries (6 tests)
// ===========================================================================

async function makeChip8Run(replayMod, framesCount = 6) {
  const rom = loadFixtureBytes("chip8/base_smoke.ch8");
  const raw = await createSystemAdapter("chip8");
  const wrapped = replayMod.createRecordedAdapter(raw, {
    systemId: "chip8",
    profileId: "chip8",
    cartridgeSha256: sha256Hex(rom),
    keyframeInterval: 2,
  });
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    for (let i = 0; i < framesCount; i++) wrapped.runFrame();
    const recording = wrapped.getReplayRecording();
    const encoded = replayMod.encodeVmReplayToRunFrames(recording, {
      appId: "chip8-smoke-test",
      modeRoot: "system",
      boardId: "main",
    });
    return { rom, recording, encoded };
  } finally {
    wrapped.dispose?.();
  }
}

test("F9.T2.1 — Tampered romBytes (1-byte flip / cartridge SHA-256 mismatch) fails closed without minting receipt (oracle: ROM digest pinning)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const ctx = createLeaderboardRunsEnv(t);

  const { rom, encoded } = await makeChip8Run(replay, 4);
  const flipped = rom.slice();
  flipped[0] ^= 0xff;

  const res = await verifier.verifyVmRun({
    env: ctx.env,
    header: encoded.header,
    frames: encoded.frames,
    romBytes: flipped,
  });
  assert.equal(res.ok, false, "Tampered ROM bytes must fail verification");
  assert.equal(res.receipt ?? null, null, "Failed verification MUST NOT mint a receipt");
});

test("F9.T2.2 — Tampered checkpoint/final state hash divergence fails closed without receipt (oracle: checkpoint hash verification)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const ctx = createLeaderboardRunsEnv(t);

  const { rom, encoded } = await makeChip8Run(replay, 6);
  const tamperedFrames = structuredClone(encoded.frames);
  let mutated = false;
  for (const frame of tamperedFrames) {
    if (typeof frame.stateHash === "string" && /^[0-9a-f]{64}$/.test(frame.stateHash)) {
      frame.stateHash = (frame.stateHash[0] === "0" ? "1" : "0") + frame.stateHash.slice(1);
      mutated = true;
    } else if (frame.payload && typeof frame.payload.stateSha256 === "string") {
      frame.payload.stateSha256 = (frame.payload.stateSha256[0] === "0" ? "1" : "0") + frame.payload.stateSha256.slice(1);
      mutated = true;
    } else if (frame.payload && typeof frame.payload.finalStateSha256 === "string") {
      frame.payload.finalStateSha256 = (frame.payload.finalStateSha256[0] === "0" ? "1" : "0") + frame.payload.finalStateSha256.slice(1);
      mutated = true;
    }
  }
  assert.equal(mutated, true, "Test fixture frames must carry a state hash to tamper");

  const res = await verifier.verifyVmRun({
    env: ctx.env,
    header: encoded.header,
    frames: tamperedFrames,
    romBytes: rom,
  });
  assert.equal(res.ok, false, "Tampered checkpoint/final stateHash MUST fail closed");
  assert.equal(res.receipt ?? null, null, "Divergent run MUST NOT mint a receipt");
});

test("F9.T2.3 — Watch descriptor invariant violation blocks Ed25519 receipt minting (oracle: fail-closed watch invariants in server verifier)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const watch = await loadContractModule("platforms/vm-watch.mjs", ["resolveWatchDescriptor"]);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const ctx = createLeaderboardRunsEnv(t);

  const rom = loadFixtureBytes("zzt/beacon_hall.zzt");
  const raw = await createSystemAdapter("zzt");
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "zzt",
    profileId: raw.describe().profileId,
    cartridgeSha256: sha256Hex(rom),
    keyframeInterval: 1,
  });
  let encoded;
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    wrapped.runFrame();
    wrapped.setInput({ dir: "right" }); // score jumps 0 -> 10
    wrapped.runFrame();
    encoded = replay.encodeVmReplayToRunFrames(wrapped.getReplayRecording(), { appId: "zzt-inv-fail", modeRoot: "system" });
  } finally {
    wrapped.dispose?.();
  }

  // Strict invariant: maxDelta: 5 -> score jump 0->10 triggers invariant violation!
  const strictWatch = watch.resolveWatchDescriptor({
    schema: "id.vm-watch/v1",
    descriptorId: "test/strict-zzt-inv",
    systemId: "zzt",
    fields: { score: { domain: "register", name: "score" } },
    invariants: [{ kind: "deltaMax", ref: "score", maxDelta: 5 }],
    boards: [{ boardId: "main", label: "Score", kind: "score", metric: "points", sort: "desc", value: { ref: "score" } }],
  });

  const res = await verifier.verifyVmRun({
    env: ctx.env,
    header: encoded.header,
    frames: encoded.frames,
    romBytes: rom,
    watchDescriptor: strictWatch,
  });
  assert.equal(res.ok, false, "Invariant violation must reject verification");
  assert.equal(res.receipt ?? null, null, "Invariant violation MUST NOT mint receipt");
});

test("F9.T2.4 — maxFrames CPU budget cap rejects oversized recordings deterministically (oracle: worker CPU budget guard)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const ctx = createLeaderboardRunsEnv(t);

  const { rom, encoded } = await makeChip8Run(replay, 20);
  const res = await verifier.verifyVmRun({
    env: ctx.env,
    header: encoded.header,
    frames: encoded.frames,
    romBytes: rom,
    maxFrames: 5,
  });
  assert.equal(res.ok, false, "20-frame run under maxFrames=5 must fail closed");
  assert.equal(res.receipt ?? null, null, "Budget-exceeded run must not mint receipt");
});

test("F9.T2.5 — Pool appId is hard-rejected through verifyVmRun and /try/runs even with a valid VM replay (oracle: Pool exclusion in VM verifier pipeline)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(1);

  const { rom, encoded } = await makeChip8Run(replay, 4);
  const poolHeader = {
    ...encoded.header,
    runId: "r5_pool_vm_attempt_01",
    appId: "super-backroom-pool",
    participants: [actor.id],
    consent: { privateArchive: true, publicGraph: true },
  };

  const res = await verifier.verifyVmRun({
    env: ctx.env,
    header: poolHeader,
    frames: encoded.frames,
    romBytes: rom,
  });
  assert.equal(res.ok, false, "verifyVmRun must reject Pool appId");
  assert.equal(res.receipt ?? null, null, "Pool must NEVER receive a score receipt");

  // Also ensure publicReplayCounts stays 0 even if submitted to /try/runs
  await ctx.runsPost("start", { header: poolHeader }, { viewer: actor, expectedStatus: null });
  assert.equal((await publicReplayCounts(ctx.d1)).get("super-backroom-pool") ?? 0, 0);
});

test("F9.T2.6 — Missing signRunReceipt or issuer unavailability fails closed without unsigned receipt (oracle: no unsigned receipts)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const ctx = createLeaderboardRunsEnv(t);

  const { rom, encoded } = await makeChip8Run(replay, 4);
  const brokenEnv = { ...ctx.env, signRunReceipt: undefined, RUN_SERVICES: undefined };
  const res = await verifier.verifyVmRun({
    env: brokenEnv,
    header: encoded.header,
    frames: encoded.frames,
    romBytes: rom,
  });
  assert.equal(res.ok, false, "Missing signRunReceipt must fail closed");
  assert.equal(res.receipt ?? null, null, "Must NEVER emit an unsigned receipt");
});
