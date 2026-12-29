// Round 5 E2E Tier 3 (Cross-Feature Pairwise Combinatorial): P1–P18 across F2–F12.
// Strict opaque-box: binds ONLY to public Interface Contracts in PROJECT.md.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import test from "node:test";

import { canonicalRunJson } from "../../../id/examples/roc-web-wasm/web/live-session.mjs";
import { verifyPeerReceipt } from "../../player/club/score-proof.mjs";
import { Catalog } from "../../src/catalog.mjs";
import { publicReplayCounts } from "../../src/runs.mjs";
import {
  FANTASY_VAR_SYSTEMS,
  POSITIVE_FIXTURES,
  PRE_R5_FB_BASELINES,
  REPO_ROOT,
  assertRecordedAdapterContract,
  buildWasm4TelemetryGuest,
  createFakeDom,
  createLeaderboardRunsEnv,
  createMockCatalogDb,
  createSystemAdapter,
  extractBoardRows,
  fileExists,
  getFrameRgba,
  liveSessionApi,
  loadContractModule,
  loadFixtureBytes,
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

test("P1 (F2 x F3) — Precompiled { coreWasmModule } on nes & gba drives id.vm-watch/v1 ram domain over true guest WRAM/EWRAM (oracle: F2 guest RAM enables F3 classic-console-ram)", async () => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);

  for (const sysId of ["nes", "gba"]) {
    const adapter = await createSystemAdapter(sysId, { useCoreModule: true });
    try {
      const rom = loadFixtureBytes(POSITIVE_FIXTURES[sysId]);
      assert.equal((await adapter.load(rom)).ok, true, `${sysId} must load with { coreWasmModule }`);
      const dbg = adapter.getDebugState();
      assert.ok(dbg.memorySize < (sysId === "nes" ? 2_097_152 : 4_194_304), `${sysId} must expose guest RAM`);

      const desc = watch.resolveWatchDescriptor({
        schema: "id.vm-watch/v1",
        descriptorId: `test/p1-${sysId}-ram`,
        systemId: sysId,
        fields: {
          word0: { domain: "ram", addr: 0x0000, type: "u16le" },
        },
        boards: [{ boardId: "main", label: "Word0", kind: "score", metric: "points", sort: "desc", value: { ref: "word0" } }],
      });

      const ev = watch.createWatchEvaluator(desc, adapter);
      adapter.runFrame();
      ev.sample(1);
      adapter.runFrame();
      ev.sample(2);
      const res = ev.finalize();
      assert.equal(res.valid, true);
      assert.equal(typeof res.fields.word0, "number", `${sysId} RAM watch must read deterministic numeric value from guest RAM`);
      const directBytes = adapter.readMemory(0, 2);
      const expected = directBytes[0] | (directBytes[1] << 8);
      assert.equal(res.fields.word0, expected, `${sysId} watch u16le must match guest readMemory(0, 2)`);
    } finally {
      adapter.dispose?.();
    }
  }
});

test("P2 (F2 x F3) — Fantasy console readVariable() drives pattern:fantasy-var-hud across all 5 fantasy consoles (oracle: F2 readVariable powers F3 fantasy-var-hud)", async () => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);
  const expectedByVm = {
    pico8: { varName: "x", expected: 32 },
    tic80: { varName: "x", expected: 40 },
    liko12: { varName: "x", expected: 40 },
    pyxel: { varName: "self.x", expected: 40 },
    "lowres-nx": { varName: "PX", expected: 76 },
  };

  for (const sysId of FANTASY_VAR_SYSTEMS) {
    const adapter = await createSystemAdapter(sysId);
    try {
      assert.equal((await adapter.load(loadFixtureBytes(POSITIVE_FIXTURES[sysId]))).ok, true);
      const { varName, expected } = expectedByVm[sysId];
      const desc = watch.resolveWatchDescriptor({
        schema: "id.vm-watch/v1",
        descriptorId: `test/p2-${sysId}`,
        systemId: sysId,
        extends: "pattern:fantasy-var-hud",
        fields: {
          tracked: { domain: "variable", name: varName },
        },
        boards: [{ boardId: "main", label: "Tracked", kind: "score", metric: "points", sort: "desc", value: { ref: "tracked" } }],
      });
      const ev = watch.createWatchEvaluator(desc, adapter);
      adapter.runFrame();
      ev.sample(1);
      adapter.runFrame();
      ev.sample(2);
      const res = ev.finalize();
      assert.equal(res.valid, true);
      assert.equal(res.fields.tracked, expected, `${sysId} variable-domain watch for "${varName}" must equal ${expected}`);
    } finally {
      adapter.dispose?.();
    }
  }
});

test("P3 (F3 x F4) — Live createRecordedAdapter(..., { watchDescriptor }) and headless replayVmRecording produce identical VmWatchResult on ZZT & MakeCode Arcade (oracle: Option 1 + Option 2 parity)", async () => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);

  const cases = [
    {
      sysId: "zzt",
      fixture: "zzt/beacon_hall.zzt",
      pattern: "pattern:zzt-world-standard",
      drive: (a) => {
        a.runFrame();
        a.setInput({ dir: "right" });
        a.runFrame();
      },
      expectedScore: 10,
    },
    {
      sysId: "makecode-arcade",
      fixture: "makecode-arcade/sprite_dash.mkcd",
      pattern: "pattern:makecode-info-score",
      drive: (a) => {
        for (let i = 0; i < 6; i++) {
          a.setInput({ buttons: i % 2 === 0 ? 0x08 : 0x10 });
          a.runFrame();
        }
      },
      expectedScore: 10,
    },
  ];

  for (const c of cases) {
    const rom = loadFixtureBytes(c.fixture);
    const romSha = sha256Hex(rom);
    const desc =
      watch.findWatchDescriptor({ systemId: c.sysId, cartridgeSha256: romSha }) ??
      watch.resolveWatchDescriptor({
        schema: "id.vm-watch/v1",
        descriptorId: `test/p3-${c.sysId}`,
        systemId: c.sysId,
        extends: c.pattern,
      });

    const raw = await createSystemAdapter(c.sysId);
    const wrapped = replay.createRecordedAdapter(raw, {
      systemId: c.sysId,
      profileId: raw.describe().profileId,
      cartridgeSha256: romSha,
      watchDescriptor: desc,
      keyframeInterval: 1,
    });
    let liveHud;
    let recording;
    try {
      assertRecordedAdapterContract(wrapped);
      assert.equal((await wrapped.load(rom)).ok, true);
      c.drive(wrapped);
      liveHud = wrapped.getLiveWatchHud();
      recording = wrapped.getReplayRecording();
    } finally {
      wrapped.dispose?.();
    }

    assert.ok(liveHud, `${c.sysId} live watch HUD must be populated`);

    const fresh = await createSystemAdapter(c.sysId);
    try {
      const replayed = await replay.replayVmRecording({
        adapter: fresh,
        romBytes: rom,
        recording,
        watchDescriptor: desc,
        verifyCheckpoints: true,
      });
      assert.equal(replayed.ok, true);
      assert.equal(replayed.watchResult?.valid, true);
      assert.equal(replayed.watchResult?.fields?.score, c.expectedScore);
      assert.equal(replayed.finalStateSha256, recording.finalStateSha256);
    } finally {
      fresh.dispose?.();
    }
  }
});

test("P4 (F2 x F4) — Fast base64 + { coreWasmModule } on Tier L VMs (dos, psx, n64) supports periodic keyframing & bit-exact seekToFrame (oracle: F2 perf unblocker enables F4 Tier L snapshots)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);

  for (const sysId of ["dos", "psx", "n64"]) {
    const rom = loadFixtureBytes(POSITIVE_FIXTURES[sysId]);
    const raw = await createSystemAdapter(sysId, { useCoreModule: true });
    const wrapped = replay.createRecordedAdapter(raw, {
      systemId: sysId,
      profileId: raw.describe().profileId,
      cartridgeSha256: sha256Hex(rom),
      keyframeInterval: 2,
      maxKeyframes: 6,
    });
    try {
      assertRecordedAdapterContract(wrapped);
      assert.equal((await wrapped.load(rom)).ok, true);
      const fbAt3 = new Map();
      for (let f = 1; f <= 5; f++) {
        wrapped.runFrame();
        fbAt3.set(f, sha256Hex(getFrameRgba(wrapped)));
      }
      assert.ok(wrapped.listCheckpoints().length >= 2, `${sysId} must record periodic keyframes`);
      const seekRes = await wrapped.seekToFrame(3);
      assert.ok(seekRes === true || seekRes?.ok === true);
      assert.equal(sha256Hex(getFrameRgba(wrapped)), fbAt3.get(3), `${sysId} seekToFrame(3) must match frame 3 FB bit-for-bit`);
    } finally {
      wrapped.dispose?.();
    }
  }
});

test("P5 (F4 x F5) — Recording + headless replay of opt-in WASM-4 env.id_telemetry_v1 guest reproduces identical telemetryEvents[] (oracle: Option 2 + Option 3 deterministic parity)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  await loadContractModule("platforms/vm-telemetry.mjs");

  const rom = buildWasm4TelemetryGuest({ kind: "level", boardId: 2, value: 3, aux: 12000 });
  const raw = await createSystemAdapter("wasm4", { extraOpts: { enableTelemetry: true } });
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartridgeSha256: sha256Hex(rom),
    enableTelemetry: true,
    keyframeInterval: 1,
  });
  let rec;
  let liveEvents;
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    wrapped.runFrame();
    wrapped.runFrame();
    liveEvents = wrapped.getTelemetryEvents();
    rec = wrapped.getReplayRecording();
  } finally {
    wrapped.dispose?.();
  }

  const fresh = await createSystemAdapter("wasm4", { extraOpts: { enableTelemetry: true } });
  try {
    const out = await replay.replayVmRecording({ adapter: fresh, romBytes: rom, recording: rec, verifyCheckpoints: true });
    assert.equal(out.ok, true);
    assert.deepEqual(out.telemetryEvents, liveEvents);
    assert.equal(out.telemetryEvents[0].kind, "level");
    assert.equal(out.telemetryEvents[0].boardId, 2);
    assert.equal(out.telemetryEvents[0].value, 3);
  } finally {
    fresh.dispose?.();
  }
});

test("P6 (F3 x F5) — Option 1 RAM-watch and Option 3 opt-in telemetry coexist without mutating VM state (oracle: Option 1 + Option 3 zero interference)", async () => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);
  await loadContractModule("platforms/vm-telemetry.mjs");

  const rom = buildWasm4TelemetryGuest({ kind: "score", boardId: 0, value: 310 });
  const aWatchOnly = await createSystemAdapter("wasm4", { extraOpts: { enableTelemetry: true } });
  const aBoth = await createSystemAdapter("wasm4", { extraOpts: { enableTelemetry: true } });
  try {
    assert.equal((await aWatchOnly.load(rom)).ok, true);
    assert.equal((await aBoth.load(rom)).ok, true);

    const desc = watch.resolveWatchDescriptor({
      schema: "id.vm-watch/v1",
      descriptorId: "test/p6-coexist",
      systemId: "wasm4",
      fields: { disk0: { domain: "storage", addr: 0, type: "u8" } },
      boards: [{ boardId: "main", label: "Disk0", kind: "score", metric: "points", sort: "desc", value: { ref: "disk0" } }],
    });
    const ev = watch.createWatchEvaluator(desc, aBoth);

    aWatchOnly.runFrame();
    aBoth.runFrame();
    ev.sample(1);

    assert.equal(
      sha256Hex(getFrameRgba(aBoth)),
      sha256Hex(getFrameRgba(aWatchOnly)),
      "Evaluating RAM-watch alongside Option 3 telemetry must produce identical framebuffer",
    );
    assert.equal(ev.finalize().valid, true);
    assert.ok(aBoth.getTelemetryEvents().length >= 1, "Telemetry events must still be recorded");
  } finally {
    aWatchOnly.dispose?.();
    aBoth.dispose?.();
  }
});

test("P7 (F4 x F6) — Seeking checkpoint or restoring id.vm-save/v1 during recorded session leaves id.vm-pb/v1 local PBs intact (oracle: F4/save decoupled from F6 PB)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const saveEnv = await loadContractModule("platforms/save-envelope.mjs", [
    ...PB_EXPORTS,
    "createMemorySaveStore",
    "buildSaveKey",
  ]);

  const rom = loadFixtureBytes("wasm4/counter-save.wasm");
  const romSha = sha256Hex(rom);
  const raw = await createSystemAdapter("wasm4");
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartridgeSha256: romSha,
    keyframeInterval: 1,
  });

  const saveStore = saveEnv.createMemorySaveStore({ maxEntries: 16 });
  const sharedKv = new Map();
  const pbKey = saveEnv.buildPersonalBestKey({ systemId: "wasm4", profileId: "wasm4-v1", cartDigestSha256: romSha });
  const saveKey = saveEnv.buildSaveKey("wasm4", "wasm4-v1", romSha);
  assert.notEqual(saveKey, pbKey);

  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    wrapped.runFrame();
    const snapEnv = wrapped.snapshot().envelope;
    assert.equal(saveStore.put(snapEnv).ok, true);
    sharedKv.set(saveKey, snapEnv);

    wrapped.setInput({ gamepad1: 1 });
    wrapped.runFrame();

    let pb = saveEnv.createPersonalBestEnvelope({
      systemId: "wasm4",
      profileId: "wasm4-v1",
      cartId: "wasm4/counter-save",
      sha256: romSha,
      records: [],
    });
    pb = unwrapPbUpsert(
      saveEnv.upsertPersonalBestRecord(pb, { boardId: "main", metric: "score", sort: "desc", value: 123, recordedAt: 1 }),
    );
    assert.equal(saveStore.put(pb).ok, false, "createMemorySaveStore must reject id.vm-pb/v1");
    sharedKv.set(pbKey, pb);

    // Seek backwards to frame 1 AND restore frame-1 save state
    await wrapped.seekToFrame(1);
    assert.equal(wrapped.restore(saveStore.get("wasm4", "wasm4-v1", romSha)).ok, true);

    const pbAfter = sharedKv.get(pbKey);
    assert.equal(pbAfter.records[0].value, 123, "Local PB must survive both checkpoint seek and save-state restore");
  } finally {
    wrapped.dispose?.();
  }
});

test("P8 (F4 x F3 x id.run/v1) — encodeVmReplayToRunFrames -> decodeRunFramesToVmReplay -> replayVmRecording with watchDescriptor preserves state hash, checkpoints & score (oracle: wire interop + watch)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);

  const rom = loadFixtureBytes("zzt/beacon_hall.zzt");
  const romSha = sha256Hex(rom);
  const desc =
    watch.findWatchDescriptor({ systemId: "zzt", cartridgeSha256: romSha }) ??
    watch.resolveWatchDescriptor({ schema: "id.vm-watch/v1", descriptorId: "test/p8-zzt", systemId: "zzt", extends: "pattern:zzt-world-standard" });

  const raw = await createSystemAdapter("zzt");
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "zzt",
    profileId: raw.describe().profileId,
    cartridgeSha256: romSha,
    watchDescriptor: desc,
    keyframeInterval: 1,
  });
  let orig;
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    wrapped.runFrame();
    wrapped.setInput({ dir: "right" });
    wrapped.runFrame();
    orig = wrapped.getReplayRecording();
  } finally {
    wrapped.dispose?.();
  }

  const wire = replay.encodeVmReplayToRunFrames(orig, { appId: "zzt-beacon-hall", modeRoot: "system", boardId: "main" });
  const roundTripped = replay.decodeRunFramesToVmReplay(wire.header, wire.frames);

  const fresh = await createSystemAdapter("zzt");
  try {
    const res = await replay.replayVmRecording({
      adapter: fresh,
      romBytes: rom,
      recording: roundTripped,
      watchDescriptor: desc,
      verifyCheckpoints: true,
    });
    assert.equal(res.ok, true);
    assert.equal(res.finalStateSha256, orig.finalStateSha256);
    assert.ok(res.checkpointsVerified >= 1);
    assert.equal(res.watchResult?.fields?.score, 10);
  } finally {
    fresh.dispose?.();
  }
});

test("P9 (F3 x F9) — Z-Machine (beacon.z3) & ZZT (beacon_hall.zzt) verified by verifyVmRun with built-in reusable patterns mint Ed25519 receipts with ramWatchId (oracle: reusable pattern server verification)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const ctx = createLeaderboardRunsEnv(t);

  const cases = [
    {
      sysId: "zmachine",
      fixture: "zmachine/beacon.z3",
      pattern: "pattern:zmachine-v3-standard",
      drive: (a) => {
        a.runFrame();
        a.sendText("look");
        a.runFrame();
      },
    },
    {
      sysId: "zzt",
      fixture: "zzt/beacon_hall.zzt",
      pattern: "pattern:zzt-world-standard",
      drive: (a) => {
        a.runFrame();
        a.setInput({ dir: "right" });
        a.runFrame();
      },
    },
  ];

  for (const c of cases) {
    const rom = loadFixtureBytes(c.fixture);
    const romSha = sha256Hex(rom);
    const desc =
      watch.findWatchDescriptor({ systemId: c.sysId, cartridgeSha256: romSha }) ??
      watch.resolveWatchDescriptor({ schema: "id.vm-watch/v1", descriptorId: `p9/${c.sysId}`, systemId: c.sysId, extends: c.pattern });

    const raw = await createSystemAdapter(c.sysId);
    const wrapped = replay.createRecordedAdapter(raw, {
      systemId: c.sysId,
      profileId: raw.describe().profileId,
      cartridgeSha256: romSha,
      watchDescriptor: desc,
      keyframeInterval: 1,
    });
    let encoded;
    try {
      assertRecordedAdapterContract(wrapped);
      assert.equal((await wrapped.load(rom)).ok, true);
      c.drive(wrapped);
      encoded = replay.encodeVmReplayToRunFrames(wrapped.getReplayRecording(), { appId: `${c.sysId}-p9`, modeRoot: "system" });
    } finally {
      wrapped.dispose?.();
    }

    const res = await verifier.verifyVmRun({
      env: ctx.env,
      header: encoded.header,
      frames: encoded.frames,
      romBytes: rom,
      watchDescriptor: desc,
    });
    assert.equal(res.ok, true, `${c.sysId} verifyVmRun failed: ${JSON.stringify(res)}`);
    assert.ok(res.receipt?.ramWatchId, `${c.sysId} receipt must bind ramWatchId`);
    assert.equal(res.receipt?.systemId, c.sysId);
  }
});

test("P10 (F4 x F9) — Recorded VM replay -> /try/runs -> runs_public -> publicReplayCounts -> Catalog.setReplayCounts visibility (oracle: replay count pipeline)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);
  await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(1);
  const appId = "zzt-p10-replays";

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
    encoded = replay.encodeVmReplayToRunFrames(wrapped.getReplayRecording(), { appId, modeRoot: "system" });
  } finally {
    wrapped.dispose?.();
  }

  const header = { ...encoded.header, runId: "r5_p10_replay_cnt_01", appId, participants: [actor.id], consent: { privateArchive: true, publicGraph: true } };
  await ctx.runsPost("start", { header }, { viewer: actor });
  await ctx.runsPost(`${header.runId}/frames`, { frames: encoded.frames }, { viewer: actor });
  await ctx.runsPost(`${header.runId}/verify`, {}, { viewer: actor, verifyContext: { romBytes: rom } });

  const counts = await publicReplayCounts(ctx.d1);
  assert.equal(counts.get(appId), 1, "publicReplayCounts must observe 1 verified VM replay");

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
});

test("P11 (F7 x F8) — Mixed verified & self_reported submissions across ASC racing & DESC competitive boards stay strictly isolated by board and tier (oracle: multi-board + 5-tier isolation)", async (t) => {
  await loadContractModule("src/board-specs.mjs");
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);
  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-p11-mixed";
  const a1 = ctx.makeLeagueActor(1);
  const a2 = ctx.makeLeagueActor(2);

  // Racing ASC self_reported submissions
  await ctx.leaguePost({ scope }, { op: "submit_self_reported", boardId: "track:1", score: 42000, metric: "timeMs", sortDirection: "asc", metrics: { timeMs: 42000, laps: 3 } }, { viewer: a1 });
  await ctx.leaguePost({ scope }, { op: "submit_self_reported", boardId: "track:1", score: 37500, metric: "timeMs", sortDirection: "asc", metrics: { timeMs: 37500, laps: 3 } }, { viewer: a2 });
  // Separate DESC main board
  await ctx.leaguePost({ scope }, { op: "submit_self_reported", boardId: "main", score: 9000 }, { viewer: a1 });

  // Default verified_tier on track:1 must be empty (zero self_reported leakage)
  const defTrack = await ctx.leagueGet({ scope, boardId: "track:1" });
  assert.equal(extractBoardRows(defTrack.body).length, 0);
  assert.ok(!defTrack.body.selfReportedRows?.length);

  // Opt-in on track:1 returns ASC order [37500, 42000] and NEVER leaks main board score 9000
  const optTrack = await ctx.leagueGet({ scope, boardId: "track:1", trust: "self_reported", includeSelfReported: "1" });
  const rows = extractBoardRows(optTrack.body);
  assert.deepEqual(rows.map((r) => r.score ?? r.value), [37500, 42000]);
  assert.equal(rows.every((r) => r.verificationTier === "self_reported"), true);
});

test("P12 (F8 x F9) — Ed25519 VM receipt minted by verifyVmRun -> runs_public -> GET /try/league/api re-verifies cryptographically into default verified_tier (oracle: full proof chain)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);
  await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);
  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(1);
  const scope = "zzt-p12-chain";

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

  const header = { ...encoded.header, runId: "r5_p12_verified_01", appId: scope, participants: [actor.id], consent: { privateArchive: true, publicGraph: true } };
  await ctx.runsPost("start", { header }, { viewer: actor });
  await ctx.runsPost(`${header.runId}/frames`, { frames: encoded.frames }, { viewer: actor });
  const ver = await ctx.runsPost(`${header.runId}/verify`, {}, { viewer: actor, verifyContext: { romBytes: rom } });

  const keyInfo = await ctx.env.runKey();
  const receipt = ver.body?.receipt ?? ver.body?.scoreProof;
  assert.ok(receipt, "Verify endpoint must return signed receipt");
  assert.equal(await verifyPeerReceipt(receipt, keyInfo.publicKey, canonicalRunJson), true);

  const board = await ctx.leagueGet({ scope });
  const rows = extractBoardRows(board.body);
  assert.equal(rows.length, 1, "Verified VM run must appear in default verified_tier standings");
  assert.equal(rows[0].score ?? rows[0].value, 10);
  assert.ok(["verified_replay", "verified_ram_watch"].includes(rows[0].verificationTier));
});

test("P13 (F5 x F9) — Option 3 opt-in run verifies to verified_host_abi while unmodified fixture stays bit-exact with 0 telemetry (oracle: Option 3 server verification + zero impact)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  await loadContractModule("platforms/vm-telemetry.mjs");
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const ctx = createLeaderboardRunsEnv(t);

  // 1) Opt-in telemetry guest
  const optRom = buildWasm4TelemetryGuest({ kind: "score", boardId: 0, value: 640 });
  const a1 = await createSystemAdapter("wasm4", { extraOpts: { enableTelemetry: true } });
  const w1 = replay.createRecordedAdapter(a1, { systemId: "wasm4", profileId: "wasm4-v1", cartridgeSha256: sha256Hex(optRom), enableTelemetry: true, keyframeInterval: 1 });
  let encOpt;
  try {
    assertRecordedAdapterContract(w1);
    assert.equal((await w1.load(optRom)).ok, true);
    w1.runFrame();
    encOpt = replay.encodeVmReplayToRunFrames(w1.getReplayRecording(), { appId: "w4-optin-p13", modeRoot: "system" });
  } finally {
    w1.dispose?.();
  }
  const rOpt = await verifier.verifyVmRun({ env: ctx.env, header: encOpt.header, frames: encOpt.frames, romBytes: optRom });
  assert.equal(rOpt.ok, true);
  assert.equal(rOpt.verificationTier, "verified_host_abi");
  assert.equal(rOpt.score, 640);

  // 2) Unmodified fixture
  const baseRom = loadFixtureBytes("wasm4/beacon.wasm");
  const a2 = await createSystemAdapter("wasm4");
  const w2 = replay.createRecordedAdapter(a2, { systemId: "wasm4", profileId: "wasm4-v1", cartridgeSha256: sha256Hex(baseRom), keyframeInterval: 1 });
  let encBase;
  let fbPrefix;
  try {
    assertRecordedAdapterContract(w2);
    assert.equal((await w2.load(baseRom)).ok, true);
    w2.runFrame();
    w2.runFrame();
    fbPrefix = sha256Hex(getFrameRgba(w2)).slice(0, 16);
    encBase = replay.encodeVmReplayToRunFrames(w2.getReplayRecording(), { appId: "w4-beacon-p13", modeRoot: "system" });
  } finally {
    w2.dispose?.();
  }
  assert.equal(fbPrefix, PRE_R5_FB_BASELINES.wasm4);
  const rBase = await verifier.verifyVmRun({ env: ctx.env, header: encBase.header, frames: encBase.frames, romBytes: baseRom });
  assert.equal(rBase.ok, true);
  assert.notEqual(rBase.verificationTier, "verified_host_abi");
});

test("P14 (F11 x F12 x F10) — vendor_lock.json (with makecode-arcade) -> catalog.py vendored index -> /try/system/ mergeAndFilterCartridges with commit-SHA URLs (oracle: catalog-to-UI pipeline)", async () => {
  const candidatePaths = [
    "src/vendored-cartridges.json",
    "platforms/vendored-cartridges.json",
    "system/vendored-cartridges.json",
  ];
  const foundRel = candidatePaths.find((p) => fileExists(p));
  assert.ok(foundRel, "catalog.py vendored cartridge index must exist");

  const rawIndex = JSON.parse(readFileSync(resolve(REPO_ROOT, "pkgs/id-explorer", foundRel), "utf8"));
  const items = Array.isArray(rawIndex) ? rawIndex : rawIndex.cartridges ?? rawIndex.items ?? [];
  const mkItems = items.filter((c) => c.systemId === "makecode-arcade");
  assert.ok(mkItems.length >= 1, "Vendored cartridge index must include >=1 makecode-arcade cartridge");

  const sysMod = await loadContractModule("system/system.mjs", ["mergeAndFilterCartridges"]);
  const filtered = sysMod.mergeAndFilterCartridges({
    builtIn: [],
    published: [],
    vendored: mkItems,
    query: mkItems[0].title.slice(0, 4),
  });
  assert.ok(filtered.length >= 1, "/try/system/ picker must find vendored makecode-arcade cartridge");
  assert.match(filtered[0].upstreamUrl, /\/[0-9a-f]{40}\//, "Picker entry must preserve commit-SHA upstreamUrl");
  assert.match(filtered[0].vendorUrl, /\/[0-9a-f]{40}\//, "Picker entry must preserve commit-SHA vendorUrl");
});

test("P15 (F11 x F3 x F4) — PXT-TS -> .mkcd via cartridge-compiler.mjs -> makecode-arcade recorded adapter + makecode-info-score watch -> deterministic replay & score (oracle: compiler + replay + watch)", async () => {
  const compiler = await loadContractModule("platforms/cartridge-compiler.mjs", ["compileCartridgeSource"]);
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);

  const compiled = await compiler.compileCartridgeSource({
    systemId: "makecode-arcade",
    files: [
      {
        path: "main.ts",
        content: `
scene.setBackgroundColor(3)
let hero = sprites.create(img\`
  . 5 5 .
  5 5 5 5
  . 5 5 .
\`, SpriteKind.Player)
game.onUpdate(function () {
  info.changeScoreBy(5)
})
`,
      },
    ],
    spdx: "MIT",
  });
  assert.equal(compiled.ok, true, `PXT-TS compile failed: ${JSON.stringify(compiled)}`);

  const desc = watch.resolveWatchDescriptor({
    schema: "id.vm-watch/v1",
    descriptorId: "test/p15-mkcd",
    systemId: "makecode-arcade",
    extends: "pattern:makecode-info-score",
  });

  const raw = await createSystemAdapter("makecode-arcade");
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "makecode-arcade",
    profileId: raw.describe().profileId,
    cartridgeSha256: sha256Hex(compiled.artifactBytes),
    watchDescriptor: desc,
    keyframeInterval: 1,
  });
  let recording;
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(compiled.artifactBytes)).ok, true);
    wrapped.runFrame();
    wrapped.runFrame();
    wrapped.runFrame();
    recording = wrapped.getReplayRecording();
  } finally {
    wrapped.dispose?.();
  }

  const fresh = await createSystemAdapter("makecode-arcade");
  try {
    const out = await replay.replayVmRecording({
      adapter: fresh,
      romBytes: compiled.artifactBytes,
      recording,
      watchDescriptor: desc,
      verifyCheckpoints: true,
    });
    assert.equal(out.ok, true);
    assert.ok((out.watchResult?.fields?.score ?? 0) >= 15, `3 frames of +5 score must verify to >=15, got ${out.watchResult?.fields?.score}`);
  } finally {
    fresh.dispose?.();
  }
});

test("P16 (F4 x F9 x F10) — Recorded VM replay -> verifyVmRun Ed25519 receipt -> player/replay-viewer.mjs playback & scrubbing with verified tier badge (oracle: record -> verify -> watch)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const watch = await loadContractModule("platforms/vm-watch.mjs", WATCH_EXPORTS);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const viewerMod = await loadContractModule("player/replay-viewer.mjs", ["createReplayController", "classifyRunTrust"]);
  const ctx = createLeaderboardRunsEnv(t);

  const rom = loadFixtureBytes("zzt/beacon_hall.zzt");
  const romSha = sha256Hex(rom);
  const desc = watch.findWatchDescriptor({ systemId: "zzt", cartridgeSha256: romSha });

  const raw = await createSystemAdapter("zzt");
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "zzt",
    profileId: raw.describe().profileId,
    cartridgeSha256: romSha,
    watchDescriptor: desc,
    keyframeInterval: 1,
  });
  let encoded;
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    wrapped.runFrame();
    wrapped.setInput({ dir: "right" });
    wrapped.runFrame();
    encoded = replay.encodeVmReplayToRunFrames(wrapped.getReplayRecording(), { appId: "zzt-p16", modeRoot: "system" });
  } finally {
    wrapped.dispose?.();
  }

  const ver = await verifier.verifyVmRun({ env: ctx.env, header: encoded.header, frames: encoded.frames, romBytes: rom, watchDescriptor: desc });
  assert.equal(ver.ok, true);
  assert.ok(ver.receipt);

  const vmBundle = { header: encoded.header, frames: encoded.frames, romBytes: rom, summary: { receipt: ver.receipt } };
  const trustBadge = viewerMod.classifyRunTrust(vmBundle, {
    verified: true,
    receiptChecked: true,
    receiptTrust: "verified",
    verificationTier: ver.verificationTier,
  });
  assert.ok(trustBadge && String(trustBadge.key ?? trustBadge.label ?? "").toLowerCase().includes("verif"), "Replay viewer must classify verified VM receipt tier");
  assert.equal(
    viewerMod.classifyRunTrust({ ...vmBundle, summary: { verificationTier: "verified_replay" } }, null)?.key,
    "self_reported",
    "Unverified spoofed summary must classify as self_reported",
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
    assert.equal(ctrl.cursor, 2, "ctrl.seek(2) must update cursor to 2");
    assert.ok(ctrl.currentView() !== null && ctrl.currentView() !== undefined, "ctrl.currentView() must render non-null view");
  } finally {
    dom.restore();
  }
});

test("P17 (F7 x F8 x F10) — Multi-board ASC racing + KDA + default-hidden self_reported wired end-to-end from leagueResponse into Super cabinet fetchCabinetScores (oracle: backend-to-UI trust & ASC integrity)", async (t) => {
  await loadContractModule("src/board-specs.mjs");
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);
  const cabinet = await loadContractModule("super/cabinet.mjs", ["fetchCabinetScores"]);
  const ctx = createLeaderboardRunsEnv(t);
  const scope = "r5-p17-racer";

  await ctx.leaguePost(
    { scope },
    { op: "submit_self_reported", boardId: "track:oval:lap", score: 35000, metric: "timeMs", sortDirection: "asc", metrics: { timeMs: 35000, laps: 3 } },
    { viewer: ctx.makeLeagueActor(1) },
  );

  const wiredFetch = async (url) => {
    const u = new URL(url, ctx.origin);
    if (u.pathname === "/try/league/api") {
      const r = await ctx.leagueGet(u.search, { expectedStatus: null });
      return new Response(JSON.stringify(r.body), { status: r.status, headers: { "content-type": "application/json" } });
    }
    return new Response(JSON.stringify({ items: [] }), { status: 200, headers: { "content-type": "application/json" } });
  };

  // Default cabinet fetch MUST hide self_reported
  const defCab = await cabinet.fetchCabinetScores({ id: scope }, { fetchImpl: wiredFetch, boardId: "track:oval:lap" });
  assert.equal(defCab.scores.length, 0, "Super cabinet default view must hide self_reported rows");

  // Explicit opt-in cabinet fetch MUST reveal self_reported
  const optCab = await cabinet.fetchCabinetScores({ id: scope }, { fetchImpl: wiredFetch, boardId: "track:oval:lap", includeSelfReported: true });
  assert.equal(optCab.scores.length, 1, "Super cabinet opt-in view must show self_reported row");
  assert.equal(optCab.scores[0].score, 35000);
});

test("P18 (F6 x F8 x F10) — Option 4 local PB (id.vm-pb/v1) -> opt-in submit_self_reported -> hidden by default everywhere, visible on opt-in, surviving save restore (oracle: Option 4 end-to-end lifecycle)", async (t) => {
  const saveEnv = await loadContractModule("platforms/save-envelope.mjs", [...PB_EXPORTS, "buildSaveKey", "createMemorySaveStore"]);
  await loadContractModule("src/league.mjs", ["VERIFICATION_TIERS"]);
  const cabinet = await loadContractModule("super/cabinet.mjs", ["fetchCabinetScores"]);
  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(1);
  const scope = "glulx-p18-unwatched";

  const rom = loadFixtureBytes("glulx/beacon.ulx");
  const romSha = sha256Hex(rom);
  const adapter = await createSystemAdapter("glulx");
  try {
    assert.equal((await adapter.load(rom)).ok, true);
    adapter.runFrame();
    const saveSnap = adapter.snapshot();

    const saveStore = saveEnv.createMemorySaveStore({ maxEntries: 16 });
    const sharedKv = new Map();
    const saveKey = saveEnv.buildSaveKey("glulx", "glulx-v3", romSha);
    const pbKey = saveEnv.buildPersonalBestKey({ systemId: "glulx", profileId: "glulx-v3", cartDigestSha256: romSha });
    assert.notEqual(saveKey, pbKey);

    const snapEnv = saveSnap.envelope ?? saveSnap;
    assert.equal(saveStore.put(snapEnv).ok, true);
    sharedKv.set(saveKey, snapEnv);

    let pb = saveEnv.createPersonalBestEnvelope({ systemId: "glulx", profileId: "glulx-v3", cartId: scope, sha256: romSha, records: [] });
    pb = unwrapPbUpsert(
      saveEnv.upsertPersonalBestRecord(pb, { boardId: "main", metric: "score", sort: "desc", value: 88, recordedAt: 10 }),
    );
    assert.equal(saveStore.put(pb).ok, false, "createMemorySaveStore must reject id.vm-pb/v1");
    sharedKv.set(pbKey, pb);

    // Submit opt-in self-reported score to backend
    await ctx.leaguePost({ scope }, { op: "submit_self_reported", boardId: "main", score: pb.records[0].value }, { viewer: actor });

    // Restore older save state -> PB survives
    assert.equal(adapter.restore(saveStore.get("glulx", "glulx-v3", romSha)).ok, true);
    assert.equal(sharedKv.get(pbKey).records[0].value, 88);

    // Backend & Super cabinet hide by default, show on opt-in
    const defApi = await ctx.leagueGet({ scope });
    assert.equal(extractBoardRows(defApi.body).length, 0);
    assert.equal(defApi.body.selfReportedAvailable, true);

    const wiredFetch = async (url) => {
      const u = new URL(url, ctx.origin);
      if (u.pathname === "/try/league/api") {
        const r = await ctx.leagueGet(u.search, { expectedStatus: null });
        return new Response(JSON.stringify(r.body), { status: r.status, headers: { "content-type": "application/json" } });
      }
      return new Response(JSON.stringify({ items: [] }), { status: 200 });
    };
    const defCab = await cabinet.fetchCabinetScores({ id: scope }, { fetchImpl: wiredFetch });
    assert.equal(defCab.scores.length, 0);
    const optCab = await cabinet.fetchCabinetScores({ id: scope }, { fetchImpl: wiredFetch, includeSelfReported: true });
    assert.equal(optCab.scores.length, 1);
    assert.equal(optCab.scores[0].score, 88);
  } finally {
    adapter.dispose?.();
  }
});
