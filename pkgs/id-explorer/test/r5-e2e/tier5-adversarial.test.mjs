// Tier 5 White-Box Adversarial Regression Suite (Milestone M6 Phase 2).
// Covers all 11 Material Gaps (T5-A1..T5-A6, T5-B1..T5-B5) cleanly against real
// Zig WASM cores, real Ed25519 keys, real SQLite/D1, real replay-viewer & UI
// renderers, and real vendor_sync.py checks. Every test names its oracle per
// doc/agents/testing-doctrine.md.

import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

import {
  ID_EXPLORER_ROOT,
  REPO_ROOT,
  createFakeDom,
  createLeaderboardRunsEnv,
  createSystemAdapter,
  getCompiledCoreModule,
  liveSessionApi,
  loadBundledStoreModule,
  loadContractModule,
  loadFixtureBytes,
  readExplorerBytes,
  readExplorerFile,
  runPythonInline,
  seedDomFromHtmlBody,
  sha256Hex,
} from "./harness.mjs";

const utf8 = new TextEncoder();
const hex = (bytes) => Array.from(new Uint8Array(bytes), (b) => b.toString(16).padStart(2, "0")).join("");

async function signBoardPayload(privateKey, payload) {
  const sig = await crypto.subtle.sign("Ed25519", privateKey, utf8.encode("super-board/v1\n" + payload));
  return new Uint8Array(sig);
}

// ===========================================================================
// T5-A1 [CRITICAL] — Cross-App & Cross-ROM Ed25519 Receipt Forgery Prevention
// ===========================================================================

test("T5-A1 — Cross-app native Roc hijack, cross-system cartridge hijack, patched authoritative ROM, and untrusted HTTP romBase64 forgery all fail closed with HTTP 422 and receipt:null (oracle: M6 Phase 2 T5-A1 receipt authority binding)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", [
    "createRecordedAdapter",
    "encodeVmReplayToRunFrames",
  ]);
  const runs = await loadContractModule("src/runs.mjs", ["verifyServerRun"]);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(101);

  // Build 1-frame PICO-8 cart emitting @IDTV1:score,0,999999999
  const fakePico8 = utf8.encode(
    'pico-8 cartridge // http://www.pico-8.com\nversion 41\n__lua__\nfunction _init()\n  printh("@IDTV1:score,0,999999999")\nend\nfunction _update() end\nfunction _draw() end\n',
  );
  const fakePico8Sha = sha256Hex(fakePico8);
  const rawPico = await createSystemAdapter("pico8", { extraOpts: { enableTelemetry: true } });
  const wrapPico = replay.createRecordedAdapter(rawPico, {
    systemId: "pico8",
    profileId: rawPico.describe().profileId,
    cartridgeSha256: fakePico8Sha,
    enableTelemetry: true,
    keyframeInterval: 1,
  });
  let picoRec;
  try {
    assert.equal(wrapPico.load(fakePico8, { enableTelemetry: true }).ok, true);
    wrapPico.runFrame();
    picoRec = wrapPico.getReplayRecording();
  } finally {
    wrapPico.dispose?.();
  }

  // Exploit 1A: Native non-cartridge Roc app (`comet-rally`) hijack MUST fail closed (422, receipt:null)
  {
    const enc = replay.encodeVmReplayToRunFrames(picoRec, { appId: "comet-rally", modeRoot: "system" });
    const res = await runs.verifyServerRun(
      { header: enc.header, frames: enc.frames, row: { app_id: "comet-rally" } },
      ctx.env,
      { romBytes: fakePico8, owner: actor.id },
    );
    assert.equal(res.statusCode, 422, `Expected 422 on native Roc hijack, got ${JSON.stringify(res)}`);
    assert.equal(res.result.ok, false);
    assert.equal(res.result.status, "unsupported_system");
    assert.equal(res.result.receipt, null);

    const direct = await verifier.verifyVmRun({
      env: ctx.env,
      header: enc.header,
      frames: enc.frames,
      romBytes: fakePico8,
      owner: actor.id,
    });
    assert.equal(direct.ok, false);
    assert.equal(direct.status, "unsupported_system");
    assert.equal(direct.receipt, null);
  }

  // Exploit 1B: Cross-system cartridge hijack (`zmachine/zork1` via `pico8`) MUST fail closed (422 system_mismatch)
  {
    const enc = replay.encodeVmReplayToRunFrames(picoRec, { appId: "zmachine/zork1", modeRoot: "system" });
    const res = await runs.verifyServerRun(
      { header: enc.header, frames: enc.frames, row: { app_id: "zmachine/zork1" } },
      ctx.env,
      { romBytes: fakePico8, owner: actor.id },
    );
    assert.equal(res.statusCode, 422, `Expected 422 on cross-system hijack, got ${JSON.stringify(res)}`);
    assert.equal(res.result.ok, false);
    assert.equal(res.result.status, "system_mismatch");
    assert.equal(res.result.receipt, null);
  }

  // Exploit 1C: Same-system patched ROM for authoritative `zzt/demo` with ZERO telemetry MUST fail closed (422 rom_mismatch)
  {
    const hackedZzt = loadFixtureBytes("zzt/beacon_hall.zzt").slice();
    hackedZzt[27] = 0xff;
    hackedZzt[28] = 0x7f; // patched score = 32767
    const hackedSha = sha256Hex(hackedZzt);
    const rawZzt = await createSystemAdapter("zzt");
    const wrapZzt = replay.createRecordedAdapter(rawZzt, {
      systemId: "zzt",
      profileId: rawZzt.describe().profileId,
      cartridgeId: "zzt/demo",
      cartridgeSha256: hackedSha,
      enableTelemetry: false,
      keyframeInterval: 1,
    });
    let zztEnc;
    try {
      assert.equal(wrapZzt.load(hackedZzt).ok, true);
      wrapZzt.runFrame();
      zztEnc = replay.encodeVmReplayToRunFrames(wrapZzt.getReplayRecording(), {
        appId: "zzt/demo",
        modeRoot: "system",
      });
    } finally {
      wrapZzt.dispose?.();
    }
    const res = await runs.verifyServerRun(
      { header: zztEnc.header, frames: zztEnc.frames, row: { app_id: "zzt/demo" } },
      ctx.env,
      { romBytes: hackedZzt, owner: actor.id },
    );
    assert.equal(res.statusCode, 422, `Expected 422 on hacked authoritative ROM, got ${JSON.stringify(res)}`);
    assert.equal(res.result.ok, false);
    assert.equal(res.result.status, "rom_mismatch");
    assert.equal(res.result.receipt, null);
  }

  // Exploit 1D: Untrusted HTTP POST /try/runs/:runId/verify with body.romBase64 for an unregistered appId
  // MUST fail closed (422 rom_untrusted), while self-certifying `${systemId}/sha256-${sha}` succeeds cleanly!
  {
    const unregisteredApp = "pico8/unregistered-spoof-target";
    const encUnreg = replay.encodeVmReplayToRunFrames(picoRec, { appId: unregisteredApp, modeRoot: "system" });
    const hdrUnreg = {
      ...encUnreg.header,
      runId: "t5_unreg_rombase64_001",
      appId: unregisteredApp,
      participants: [actor.id],
      consent: { privateArchive: true, publicGraph: true },
    };
    await ctx.runsPost("start", { header: hdrUnreg }, { viewer: actor });
    await ctx.runsPost(`${hdrUnreg.runId}/frames`, { frames: encUnreg.frames }, { viewer: actor });
    const httpSpoof = await ctx.runsPost(
      `${hdrUnreg.runId}/verify`,
      { romBase64: Buffer.from(fakePico8).toString("base64") },
      { viewer: actor, expectedStatus: 422 },
    );
    assert.equal(httpSpoof.status, 422, `Expected 422 for untrusted HTTP romBase64, got ${JSON.stringify(httpSpoof)}`);
    assert.equal(httpSpoof.body.ok, false);
    assert.equal(httpSpoof.body.status, "rom_untrusted");
    assert.equal(httpSpoof.body.receipt, null);

    // Self-certifying local appId (`pico8-sha256-<sha>`) IS cryptographically bound to the ROM and allowed
    const selfCertApp = `pico8-sha256-${fakePico8Sha}`;
    const encSelf = replay.encodeVmReplayToRunFrames(picoRec, { appId: selfCertApp, modeRoot: "system" });
    const hdrSelf = {
      ...encSelf.header,
      runId: "t5_selfcert_rombase64_001",
      appId: selfCertApp,
      participants: [actor.id],
      consent: { privateArchive: true, publicGraph: true },
    };
    await ctx.runsPost("start", { header: hdrSelf }, { viewer: actor });
    await ctx.runsPost(`${hdrSelf.runId}/frames`, { frames: encSelf.frames }, { viewer: actor });
    const httpSelf = await ctx.runsPost(
      `${hdrSelf.runId}/verify`,
      { romBase64: Buffer.from(fakePico8).toString("base64") },
      { viewer: actor },
    );
    assert.equal(httpSelf.status, 200, `Expected 200 for self-certifying appId, got ${JSON.stringify(httpSelf)}`);
    assert.equal(httpSelf.body.ok, true);
    assert.ok(httpSelf.body.receipt);
    assert.equal(httpSelf.body.receipt.appId, selfCertApp);
  }
});

test("T5-A1b — Hyphen-sanitized appId pinning blocks zmachine-zork1 & zzt-demo forgeries, allows legitimate chip8/beacon HTTP romBase64, and blocks wasm4 container delegation before containerHook on untrustedRomSource (oracle: M6 Phase 2 T5-A1 Round 1 Retry hardening)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", [
    "createRecordedAdapter",
    "encodeVmReplayToRunFrames",
  ]);
  const runs = await loadContractModule("src/runs.mjs", ["verifyServerRun"]);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const scoreProof = await loadContractModule("player/club/score-proof.mjs", ["verifyPeerReceipt"]);
  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(102);

  // Case 1: Hyphen-sanitized `zmachine-zork1` forged with PICO-8 telemetry cart (no sourceAppId) -> 422, ok:false, receipt:null
  {
    const fakePico8 = utf8.encode(
      'pico-8 cartridge // http://www.pico-8.com\nversion 41\n__lua__\nfunction _init()\n  printh("@IDTV1:score,0,999999")\nend\nfunction _update() end\nfunction _draw() end\n',
    );
    const rawPico = await createSystemAdapter("pico8", { extraOpts: { enableTelemetry: true } });
    const wrapPico = replay.createRecordedAdapter(rawPico, {
      systemId: "pico8",
      profileId: rawPico.describe().profileId,
      cartridgeSha256: sha256Hex(fakePico8),
      enableTelemetry: true,
      keyframeInterval: 1,
    });
    let enc;
    try {
      assert.equal(wrapPico.load(fakePico8, { enableTelemetry: true }).ok, true);
      wrapPico.runFrame();
      enc = replay.encodeVmReplayToRunFrames(wrapPico.getReplayRecording(), {
        appId: "zmachine-zork1",
        modeRoot: "system",
      });
    } finally {
      wrapPico.dispose?.();
    }
    assert.equal(enc.header.appId, "zmachine-zork1");
    assert.equal(enc.header.settings.sourceAppId ?? null, null);

    const res = await runs.verifyServerRun(
      { header: enc.header, frames: enc.frames, row: { app_id: "zmachine-zork1" } },
      ctx.env,
      { romBytes: fakePico8, owner: actor.id },
    );
    assert.equal(res.statusCode, 422, `Expected 422 on hyphen-sanitized zmachine-zork1 hijack, got ${JSON.stringify(res)}`);
    assert.equal(res.result.ok, false);
    assert.equal(res.result.status, "system_mismatch");
    assert.equal(res.result.receipt, null);
  }

  // Case 2: Hyphen-sanitized `zzt-demo` with 2-byte-patched beacon_hall.zzt (enableTelemetry:false, no sourceAppId) -> 422, ok:false, receipt:null
  {
    const hackedZzt = loadFixtureBytes("zzt/beacon_hall.zzt").slice();
    hackedZzt[27] = 0xff;
    hackedZzt[28] = 0x7f;
    const rawZzt = await createSystemAdapter("zzt");
    const wrapZzt = replay.createRecordedAdapter(rawZzt, {
      systemId: "zzt",
      profileId: rawZzt.describe().profileId,
      cartridgeId: null,
      cartridgeSha256: sha256Hex(hackedZzt),
      enableTelemetry: false,
      keyframeInterval: 1,
    });
    let enc;
    try {
      assert.equal(wrapZzt.load(hackedZzt).ok, true);
      wrapZzt.runFrame();
      enc = replay.encodeVmReplayToRunFrames(wrapZzt.getReplayRecording(), {
        appId: "zzt-demo",
        modeRoot: "system",
      });
    } finally {
      wrapZzt.dispose?.();
    }
    assert.equal(enc.header.appId, "zzt-demo");
    assert.equal(enc.header.settings.sourceAppId ?? null, null);

    const res = await runs.verifyServerRun(
      { header: enc.header, frames: enc.frames, row: { app_id: "zzt-demo" } },
      ctx.env,
      { romBytes: hackedZzt, owner: actor.id },
    );
    assert.equal(res.statusCode, 422, `Expected 422 on hyphen-sanitized zzt-demo patched ROM, got ${JSON.stringify(res)}`);
    assert.equal(res.result.ok, false);
    assert.equal(res.result.status, "rom_mismatch");
    assert.equal(res.result.receipt, null);
  }

  // Case 3: Legitimate unmodified chip8/beacon encoded via encodeVmReplayToRunFrames (header.appId === "chip8-beacon",
  // sourceAppId === "chip8/beacon") with untrustedRomSource:true MUST PASS with valid Ed25519 receipt!
  {
    const legitChip8 = loadFixtureBytes("chip8/beacon.ch8");
    const legitSha = sha256Hex(legitChip8);
    const rawC8 = await createSystemAdapter("chip8");
    const wrapC8 = replay.createRecordedAdapter(rawC8, {
      systemId: "chip8",
      profileId: "chip8",
      cartridgeId: "chip8/beacon",
      cartridgeSha256: legitSha,
      keyframeInterval: 1,
    });
    let enc;
    try {
      assert.equal(wrapC8.load(legitChip8).ok, true);
      wrapC8.resume();
      wrapC8.runFrame();
      enc = replay.encodeVmReplayToRunFrames(wrapC8.getReplayRecording(), {
        appId: "chip8/beacon",
        modeRoot: "system",
      });
    } finally {
      wrapC8.dispose?.();
    }
    assert.equal(enc.header.appId, "chip8-beacon");
    assert.equal(enc.header.settings.sourceAppId, "chip8/beacon");

    const directRes = await verifier.verifyVmRun({
      env: ctx.env,
      header: enc.header,
      frames: enc.frames,
      romBytes: legitChip8,
      untrustedRomSource: true,
      owner: actor.id,
    });
    assert.equal(directRes.ok, true, `Expected legitimate chip8/beacon with untrustedRomSource:true to pass, got ${JSON.stringify(directRes)}`);
    assert.ok(directRes.receipt, "Expected valid Ed25519 receipt for legitimate chip8/beacon");
    assert.equal(directRes.receipt.appId, "chip8-beacon");
    const keyInfo = await ctx.env.runKey();
    assert.equal(
      await scoreProof.verifyPeerReceipt(directRes.receipt, keyInfo.publicKey, liveSessionApi.canonicalRunJson),
      true,
      "Ed25519 receipt signature must verify cryptographically",
    );

    // Also verify end-to-end HTTP POST /try/runs/:runId/verify with romBase64
    const hdrHttp = {
      ...enc.header,
      runId: "t5_legit_chip8_beacon_http_01",
      participants: [actor.id],
      consent: { privateArchive: true, publicGraph: true },
    };
    await ctx.runsPost("start", { header: hdrHttp }, { viewer: actor });
    await ctx.runsPost(`${hdrHttp.runId}/frames`, { frames: enc.frames }, { viewer: actor });
    const httpRes = await ctx.runsPost(
      `${hdrHttp.runId}/verify`,
      { romBase64: Buffer.from(legitChip8).toString("base64") },
      { viewer: actor },
    );
    assert.equal(httpRes.status, 200, `Expected HTTP 200 for legitimate chip8/beacon romBase64, got ${JSON.stringify(httpRes)}`);
    assert.equal(httpRes.body.ok, true);
    assert.ok(httpRes.body.receipt);
    assert.equal(httpRes.body.receipt.appId, "chip8-beacon");
  }

  // Case 4: wasm4/beacon.wasm with unregistered appId, untrustedRomSource:true, allowDynamicWasm:false,
  // and env.CONTAINER_VERIFIER hook MUST fail closed BEFORE invoking containerHook!
  {
    const w4Rom = loadFixtureBytes("wasm4/beacon.wasm");
    const w4Sha = sha256Hex(w4Rom);
    const rawW4 = await createSystemAdapter("wasm4");
    const wrapW4 = replay.createRecordedAdapter(rawW4, {
      systemId: "wasm4",
      profileId: rawW4.describe().profileId,
      cartridgeSha256: w4Sha,
      keyframeInterval: 1,
    });
    let enc;
    try {
      assert.equal(wrapW4.load(w4Rom).ok, true);
      wrapW4.runFrame();
      enc = replay.encodeVmReplayToRunFrames(wrapW4.getReplayRecording(), {
        appId: "wasm4/unregistered-spoof-target",
        modeRoot: "system",
      });
    } finally {
      wrapW4.dispose?.();
    }

    let containerHookCalled = false;
    const containerEnv = {
      ...ctx.env,
      CONTAINER_VERIFIER: {
        verifyVmRun: async (args) => {
          containerHookCalled = true;
          return verifier.verifyVmRun({ ...args, env: ctx.env, allowDynamicWasm: true });
        },
      },
    };
    const res = await verifier.verifyVmRun({
      env: containerEnv,
      header: enc.header,
      frames: enc.frames,
      romBytes: w4Rom,
      untrustedRomSource: true,
      allowDynamicWasm: false,
      owner: actor.id,
    });
    assert.equal(res.ok, false, `Expected rom_untrusted before containerHook, got ${JSON.stringify(res)}`);
    assert.equal(res.status, "rom_untrusted");
    assert.equal(res.replayed, false);
    assert.equal(res.receipt, null);
    assert.equal(containerHookCalled, false, "containerHook MUST NOT be invoked for untrustedRomSource on unregistered appId");
    assert.ok(
      typeof res.reason === "string" && res.reason.includes(`'sha256-${w4Sha}'`),
      `Expected error hint to suggest valid APP_ID_RE self-certifying scope 'sha256-${w4Sha}', got: ${res.reason}`,
    );
  }
});

// ===========================================================================
// T5-A2 [HIGH] — findWatchDescriptor() & verifyVmRun() SHA-256 Pinning
// ===========================================================================

test("T5-A2 — findWatchDescriptor() and verifyVmRun() refuse SHA-pinned watch descriptors on tampered ROM digests (oracle: M6 Phase 2 T5-A2 cryptographic SHA-256 pin enforcement)", async (t) => {
  const watch = await loadContractModule("platforms/vm-watch.mjs", ["findWatchDescriptor"]);
  const replay = await loadContractModule("platforms/vm-replay.mjs", ["createRecordedAdapter"]);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const ctx = createLeaderboardRunsEnv(t);

  // Probe 2A: Mismatched cartridgeSha256 with known cartridgeId must return null
  const badZork = watch.findWatchDescriptor({
    systemId: "zmachine",
    cartridgeSha256: "a".repeat(64),
    cartridgeId: "zmachine/zork1",
  });
  assert.equal(badZork, null, "findWatchDescriptor must return null when caller SHA disagrees with pinned cartridgeId SHA");

  const badZztDemo = watch.findWatchDescriptor({
    systemId: "zzt",
    cartridgeSha256: "b".repeat(64),
    cartridgeId: "zzt/demo",
  });
  assert.equal(badZztDemo, null, "findWatchDescriptor must return null on SHA mismatch even on autoMatchSystem");

  // Probe 2B: Modded CHIP-8 ROM claiming cartridgeId: "chip8/beacon" fails closed in verifyVmRun
  const baseChip8 = loadFixtureBytes("chip8/beacon.ch8");
  const moddedChip8 = new Uint8Array(baseChip8.byteLength + 2);
  moddedChip8.set(baseChip8, 0);
  const moddedSha = sha256Hex(moddedChip8);
  const rawC8 = await createSystemAdapter("chip8");
  const wrapC8 = replay.createRecordedAdapter(rawC8, {
    systemId: "chip8",
    profileId: "chip8",
    cartridgeId: "chip8/beacon",
    cartridgeSha256: moddedSha,
    keyframeInterval: 1,
  });
  let moddedRec;
  try {
    assert.equal(wrapC8.load(moddedChip8).ok, true);
    wrapC8.resume();
    wrapC8.runFrame();
    moddedRec = wrapC8.getReplayRecording();
  } finally {
    wrapC8.dispose?.();
  }
  const res = await verifier.verifyVmRun({
    env: ctx.env,
    recording: moddedRec,
    romBytes: moddedChip8,
    watchDescriptor: null,
  });
  assert.equal(res.ok, false, `Modded chip8/beacon ROM must fail closed, got ${JSON.stringify(res)}`);
  assert.equal(res.status, "rom_mismatch");
  assert.equal(res.receipt, null);
});

// ===========================================================================
// T5-A3 [HIGH] — validateVmReplayRecording() NaN / Non-Numeric Budget Caps
// ===========================================================================

test("T5-A3 — validateVmReplayRecording() enforces frame, event, and step caps against NaN/non-numeric/negative/Infinity options (oracle: M6 Phase 2 T5-A3 strict budget coercion)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", ["validateVmReplayRecording"]);

  const hugeRec = {
    schema: "id.vm-replay/v1",
    systemId: "chip8",
    profileId: "chip8",
    cartridgeSha256: "b".repeat(64),
    totalFrames: 999_999_999,
    events: Array.from({ length: 15 }, () => ({ frame: 1, kind: "step", count: 10_000 })),
    checkpoints: [],
  };

  for (const badVal of [Number.NaN, "bad", {}, -1, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, null]) {
    const rFrames = replay.validateVmReplayRecording(hugeRec, { maxFrames: badVal });
    assert.equal(rFrames.ok, false, `Expected failure for maxFrames=${String(badVal)}, got ${JSON.stringify(rFrames)}`);
    assert.equal(rFrames.code, "invalid_total_frames");

    const rEvents = replay.validateVmReplayRecording(hugeRec, { maxEvents: badVal });
    assert.equal(rEvents.ok, false, `Expected failure for maxEvents=${String(badVal)}, got ${JSON.stringify(rEvents)}`);
  }

  // Also verify step cap cannot be bypassed via maxFrames: NaN on an otherwise valid totalFrames
  const stepFloodRec = {
    schema: "id.vm-replay/v1",
    systemId: "chip8",
    profileId: "chip8",
    cartridgeSha256: "c".repeat(64),
    totalFrames: 10,
    events: Array.from({ length: 15 }, () => ({ frame: 1, kind: "step", count: 10_000 })),
    checkpoints: [],
  };
  const rStep = replay.validateVmReplayRecording(stepFloodRec, { maxFrames: Number.NaN });
  assert.equal(rStep.ok, false, `Expected step cap failure with maxFrames=NaN, got ${JSON.stringify(rStep)}`);
  assert.equal(rStep.code, "step_budget_exceeded");
});

// ===========================================================================
// T5-A4 [MEDIUM] — DOS & Uxn load_state frame_dirty Idempotency & Scrub-Branch
// ===========================================================================

test("T5-A4 — dos_core.wasm & uxn_core.wasm preserve frame_dirty across load_state, ensuring snapshot->restore->snapshot idempotency and bit-exact scrub-and-branch paused replay verification (oracle: M6 Phase 2 T5-A4 state round-trip invariant)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", [
    "createRecordedAdapter",
    "replayVmRecording",
  ]);

  // 1. DOS snapshot -> restore -> snapshot at frame 0 is bit-exact idempotent,
  //    and scrub-and-branch paused replay verifies all checkpoints!
  {
    const dosRom = loadFixtureBytes("dos/homebrew.com");
    const dosCore = getCompiledCoreModule("dos");
    assert.equal(WebAssembly.Module.imports(dosCore).length, 0, "Rebuilt dos_core.wasm must have 0 imports");

    const raw = await createSystemAdapter("dos", { coreWasmModule: dosCore });
    assert.equal(raw.load(dosRom).ok, true);
    const s0 = raw.snapshot();
    assert.equal(s0.ok, true);
    assert.equal(raw.restore(s0.envelope).ok, true);
    const s1 = raw.snapshot();
    assert.equal(s1.ok, true);
    assert.equal(
      s0.envelope.payload.stateSha256,
      s1.envelope.payload.stateSha256,
      "DOS frame-0 snapshot -> restore -> snapshot must be bit-exact idempotent",
    );
    raw.dispose?.();

    const recRaw = await createSystemAdapter("dos", { coreWasmModule: dosCore });
    const wrapped = replay.createRecordedAdapter(recRaw, {
      systemId: "dos",
      profileId: recRaw.describe().profileId,
      cartridgeSha256: sha256Hex(dosRom),
      keyframeInterval: 1,
    });
    let recording;
    try {
      assert.equal(wrapped.load(dosRom).ok, true);
      wrapped.pause();
      wrapped.runFrame();
      wrapped.runFrame();
      assert.equal(wrapped.seekToFrame(1).ok, true);
      wrapped.pause();
      wrapped.runFrame();
      recording = wrapped.getReplayRecording();
    } finally {
      wrapped.dispose?.();
    }
    const verifyAdapter = await createSystemAdapter("dos", { coreWasmModule: dosCore });
    try {
      const res = replay.replayVmRecording({
        adapter: verifyAdapter,
        romBytes: dosRom,
        recording,
        verifyCheckpoints: true,
        coreWasmModule: dosCore,
      });
      assert.equal(res.ok, true, `DOS scrub-and-branch paused replay failed: ${JSON.stringify(res)}`);
    } finally {
      verifyAdapter.dispose?.();
    }
  }

  // 2. Uxn scrub-and-branch paused replay verifies all checkpoints!
  {
    const uxnRom = Uint8Array.of(0x00);
    const uxnCore = getCompiledCoreModule("uxn");
    assert.equal(WebAssembly.Module.imports(uxnCore).length, 0, "Rebuilt uxn_core.wasm must have 0 imports");

    const recRaw = await createSystemAdapter("uxn", { coreWasmModule: uxnCore });
    const wrapped = replay.createRecordedAdapter(recRaw, {
      systemId: "uxn",
      profileId: recRaw.describe().profileId,
      cartridgeSha256: sha256Hex(uxnRom),
      keyframeInterval: 1,
    });
    let recording;
    try {
      assert.equal(wrapped.load(uxnRom).ok, true);
      wrapped.runFrame();
      wrapped.pause();
      wrapped.runFrame();
      wrapped.runFrame();
      assert.equal(wrapped.seekToFrame(2).ok, true);
      wrapped.pause();
      wrapped.runFrame();
      recording = wrapped.getReplayRecording();
    } finally {
      wrapped.dispose?.();
    }
    const verifyAdapter = await createSystemAdapter("uxn", { coreWasmModule: uxnCore });
    try {
      const res = replay.replayVmRecording({
        adapter: verifyAdapter,
        romBytes: uxnRom,
        recording,
        verifyCheckpoints: true,
        coreWasmModule: uxnCore,
      });
      assert.equal(res.ok, true, `Uxn scrub-and-branch paused replay failed: ${JSON.stringify(res)}`);
    } finally {
      verifyAdapter.dispose?.();
    }
  }
});

// ===========================================================================
// T5-A5 [HIGH] — vendor_sync.py 5 Security & Integrity Defenses
// ===========================================================================

test("T5-A5 — vendor_sync.py blocks Git symlinks, path traversals, non-dict lock entries, malformed prev_lock zero-loss bypass, and manifest-json duplicate cartridgeIds (oracle: M6 Phase 2 T5-A5 vendor pipeline integrity)", () => {
  const res = runPythonInline(`
import importlib.util, json
from pathlib import Path
from unittest import mock

mod_path = Path("pkgs/id/scripts/vendor_sync.py").resolve()
spec = importlib.util.spec_from_file_location("vendor_sync", mod_path)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

sha_a = "a" * 40
sha64 = "0" * 64

# 1. Symlink (mode 120000) & submodule (160000) & traversal path excluded in sync_source_live
src = {
    "id": "s1", "kind": "cartridge", "systemId": "nes",
    "upstreamOwner": "org", "upstreamRepo": "repo", "defaultBranch": "main",
    "vendorRepo": "repo", "declaredSpdx": "MIT", "copyleftFamily": "none",
    "licenseFile": "LICENSE", "licenseEvidence": "MIT",
    "discovery": {"mode": "glob", "includePatterns": ["**/*.nes"], "excludePatterns": []},
}
with mock.patch.object(mod, "_gh_api_json", side_effect=[
    {"license": {"spdx_id": "MIT"}},
    {"sha": sha_a},
    {"sha": sha_a, "truncated": False, "tree": [
        {"path": "games/link.nes", "type": "blob", "mode": "120000"},
        {"path": "games/sub.nes", "type": "blob", "mode": "160000"},
        {"path": "../out.nes", "type": "blob", "mode": "100644"},
        {"path": "games/ok.nes", "type": "blob", "mode": "100644"},
    ]},
]), mock.patch.object(mod, "fetch_raw_github_bytes", return_value=b"NESROM"):
    rec = mod.sync_source_live(src, "developing-today-vendored")
assert [c["path"] for c in rec["cartridges"]] == ["games/ok.nes"], rec["cartridges"]

# 2. validate_sources_config rejects traversal licenseFile
bad_cfg = {"schema": mod.SOURCES_SCHEMA, "vendorOrg": "developing-today-vendored", "sources": [{**src, "licenseFile": "../../etc/passwd"}]}
assert any("licenseFile" in e for e in mod.validate_sources_config(bad_cfg))

# 3. validate_lock_file rejects traversal cartridge path and non-dict cartridge item cleanly
ok_cfg = {"schema": mod.SOURCES_SCHEMA, "vendorOrg": "developing-today-vendored", "sources": [src]}
base_srec = {
    "id": "s1", "kind": "cartridge", "systemId": "nes",
    "upstreamUrl": f"https://github.com/org/repo/tree/{sha_a}",
    "upstreamRevision": sha_a,
    "vendorUrl": f"https://github.com/developing-today-vendored/repo/tree/{sha_a}",
    "vendorRevision": sha_a,
    "mirrored": True, "declaredSpdx": "MIT", "detectedSpdx": "MIT",
    "licenseState": "declared", "copyleftFamily": "none",
}
trav_lock = {"schema": mod.LOCK_SCHEMA, "vendorOrg": "developing-today-vendored", "sources": {
    "s1": {**base_srec, "cartridgeCount": 1, "cartridges": [{
        "cartridgeId": "nes/evil", "path": "../../../etc/passwd", "title": "Evil",
        "author": "a", "spdx": "MIT", "licenseState": "declared", "sha256": sha64,
        "upstreamUrl": f"https://github.com/org/repo/blob/{sha_a}/evil.nes",
        "vendorUrl": f"https://github.com/developing-today-vendored/repo/blob/{sha_a}/evil.nes",
    }]}
}}
assert any("safe relative POSIX path" in e for e in mod.validate_lock_file(ok_cfg, trav_lock))
nondict_lock = {"schema": mod.LOCK_SCHEMA, "vendorOrg": "developing-today-vendored", "sources": {
    "s1": {**base_srec, "cartridgeCount": 1, "cartridges": ["not-a-dict"]}
}}
assert any("must be an object" in e for e in mod.validate_lock_file(ok_cfg, nondict_lock))

# 4. check_zero_loss fails closed on malformed prev_lock
ok_zl, errs_zl, _ = mod.check_zero_loss({"sources": None}, {"sources": {}})
assert ok_zl is False and any("INVALID_PREV_LOCK" in e for e in errs_zl)

# 5. Generic manifest-json rejects duplicate cartridgeIds
m_src = {**src, "systemId": "chip8", "discovery": {"mode": "manifest-json", "manifestPath": "programs.json"}}
files = {
    "programs.json": json.dumps({"My Game": {"path": "roms/a.ch8"}, "my-game": {"path": "roms/b.ch8"}}).encode(),
    "roms/a.ch8": b"1", "roms/b.ch8": b"2",
}
try:
    mod.discover_cartridges(m_src, ["roms/a.ch8", "roms/b.ch8"], sha_a, sha_a, "developing-today-vendored", lambda p: files[p])
    raise AssertionError("Expected PolicyError for duplicate manifest-json cartridgeId")
except mod.PolicyError as exc:
    assert "duplicate cartridgeId" in str(exc)

print("T5_A5_ALL_5_CHECKS_OK")
`);
  assert.equal(res.status, 0, `vendor_sync.py T5-A5 probe failed:\n${res.stderr}\n${res.stdout}`);
  assert.match(res.stdout, /T5_A5_ALL_5_CHECKS_OK/);
});

// ===========================================================================
// T5-A6 [MEDIUM] — save-envelope.mjs (id.vm-pb/v1) Bounded PB Metrics
// ===========================================================================

test("T5-A6 — save-envelope.mjs normalizePbMetrics enforces key-count, key-length, and string-length caps (oracle: M6 Phase 2 T5-A6 storage/memory DoS prevention)", async () => {
  const saveEnv = await loadContractModule("platforms/save-envelope.mjs", [
    "createPersonalBestEnvelope",
    "upsertPersonalBestRecord",
  ]);
  const env0 = saveEnv.createPersonalBestEnvelope({
    systemId: "chip8",
    profileId: "chip8",
    cartId: "chip8/test-pb",
    sha256: "1".repeat(64),
  });

  // 1. Oversized scalar string metric (> 256 chars) rejected fail-closed
  const bigStr = saveEnv.upsertPersonalBestRecord(env0, {
    boardId: "main",
    metric: "points",
    sort: "desc",
    value: 100,
    metrics: { giant: "x".repeat(512) },
  });
  assert.equal(bigStr.ok, false);
  assert.equal(bigStr.code, "invalid_pb_metrics");

  // 2. Oversized array element string (> 256 chars) rejected fail-closed
  const bigArrStr = saveEnv.upsertPersonalBestRecord(env0, {
    boardId: "main",
    metric: "points",
    sort: "desc",
    value: 100,
    metrics: { tags: ["ok", "y".repeat(300)] },
  });
  assert.equal(bigArrStr.ok, false);
  assert.equal(bigArrStr.code, "invalid_pb_metrics");

  // 3. Excessive metrics key count (> 32) rejected fail-closed
  const manyKeys = {};
  for (let i = 0; i < 33; i++) manyKeys[`k${i}`] = i;
  const tooMany = saveEnv.upsertPersonalBestRecord(env0, {
    boardId: "main",
    metric: "points",
    sort: "desc",
    value: 100,
    metrics: manyKeys,
  });
  assert.equal(tooMany.ok, false);
  assert.equal(tooMany.code, "invalid_pb_metrics");

  // 4. Oversized key name (> 64 chars) rejected fail-closed
  const longKey = saveEnv.upsertPersonalBestRecord(env0, {
    boardId: "main",
    metric: "points",
    sort: "desc",
    value: 100,
    metrics: { ["k".repeat(65)]: 1 },
  });
  assert.equal(longKey.ok, false);
  assert.equal(longKey.code, "invalid_pb_metrics");

  // 5. Valid bounded metrics succeed cleanly
  const valid = saveEnv.upsertPersonalBestRecord(env0, {
    boardId: "main",
    metric: "points",
    sort: "desc",
    value: 100,
    metrics: { note: "clean run", splits: [1200, 2400], labels: ["s1", "s2"] },
  });
  assert.equal(valid.ok, true);
});

// ===========================================================================
// T5-B1 [HIGH] — Cross-Stack Persistent Leaderboard DoS via Negative KDA
// ===========================================================================

test("T5-B1 — validateMetrics rejects negative combat/count extra metrics on non-combat boards AND super/boards.mjs survives synthetic negative kills/assists without throwing RangeError (oracle: M6 Phase 2 T5-B1 cross-stack DoS defense)", async (t) => {
  const boardSpecs = await loadContractModule("src/board-specs.mjs", ["validateMetrics", "getBoardSpec"]);
  const superBoards = await loadContractModule("super/boards.mjs", ["boards", "signedStandings"]);
  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(201);

  // 1. validateMetrics rejects negative kills/deaths/assists even under allowExtra:true on time_trial board
  const timeSpec = boardSpecs.getBoardSpec("stunt-bike-trials", "main");
  const valRes = boardSpecs.validateMetrics(
    { kills: -5, deaths: 1, assists: -2 },
    timeSpec,
    { allowExtra: true },
  );
  assert.equal(valRes.ok, false, "validateMetrics must reject negative kills/assists even under allowExtra:true");

  // 2. POST /try/league/api submit_self_reported with negative kills/assists returns HTTP 400
  const postRes = await ctx.leaguePost(
    { scope: "stunt-bike-trials" },
    {
      op: "submit_self_reported",
      boardId: "main",
      score: 12000,
      metrics: { kills: -5, deaths: 1, assists: -2 },
    },
    { viewer: actor, expectedStatus: 400 },
  );
  assert.equal(postRes.status, 400, `Expected HTTP 400 for negative kills/assists, got ${JSON.stringify(postRes)}`);

  // 3. Defense-in-depth UI test: super/boards.mjs official board renders cleanly without throwing even on synthetic negative kills/assists
  const pair = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const pubRaw = hex(await crypto.subtle.exportKey("raw", pair.publicKey));
  const now = Date.now();
  const payload = JSON.stringify({
    game: "stunt-bike-trials",
    build: "v1",
    mode: "time-trial",
    season: "s5",
    direction: "asc",
    metric: "timeMs",
    issued: now - 1000,
    expires: now + 60_000,
    rows: [
      { id: "p1", name: "ValidPlayer", score: 12000, trust: "verified", metrics: { kills: -5, deaths: 1, assists: -2 } },
      { id: "p2", name: "NormalPlayer", score: 15000, trust: "verified", metrics: { kills: 6, deaths: 2, assists: 4 } },
    ],
  });
  const signature = await signBoardPayload(pair.privateKey, payload);
  const dom = createFakeDom({ href: "https://id.test/try/super/" });
  try {
    const panel = dom.document.createElement("div");
    let closeCb = null;
    superBoards.boards(
      {
        panel() { return panel; },
        onClose(fn) { closeCb = fn; },
        local() { return null; },
        setLocal() {},
        boardSource: {
          key: pair.publicKey,
          game: "stunt-bike-trials",
          build: "v1",
          mode: "time-trial",
          season: "s5",
          async load() {
            return { body: payload, signature };
          },
        },
      },
      { id: "stunt-bike-trials", name: "Stunt Bike Trials" },
      null,
    );
    const buttons = panel.querySelectorAll("button");
    const btn = buttons.find((b) => /official/i.test(b.textContent));
    assert.ok(btn, "Expected View official scores button");
    await btn.onclick();
    const text = panel.textContent;
    assert.doesNotMatch(text, /Official results unavailable/, `boards() must not crash on negative kills/assists: ${text}`);
    assert.match(text, /ValidPlayer/, "ValidPlayer row must still render cleanly");
    assert.match(text, /NormalPlayer.*6\/2\/4 · KDA 5\.00/, "NormalPlayer KDA row must still render cleanly");
    closeCb?.();
  } finally {
    dom.restore();
  }
});

// ===========================================================================
// T5-B2 [HIGH] — player/replay-viewer.mjs Bit-Exact Framebuffer on startPaused & pause/resume
// ===========================================================================

test("T5-B2 — player/replay-viewer.mjs renders bit-exact finalFbSha256 for CHIP-8 startPaused:true and WASM-4 mid-run pause/resume replays (oracle: M6 Phase 2 T5-B2 framebuffer parity)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", [
    "createRecordedAdapter",
    "encodeVmReplayToRunFrames",
  ]);
  const viewer = await loadContractModule("player/replay-viewer.mjs", ["createReplayController"]);

  // 1. CHIP-8 startPaused:true recording (4 frames run while paused)
  {
    const rom = loadFixtureBytes("chip8/base_smoke.ch8");
    const coreMod = getCompiledCoreModule("chip8");
    const raw = await createSystemAdapter("chip8", { coreWasmModule: coreMod });
    const wrapped = replay.createRecordedAdapter(raw, {
      systemId: "chip8",
      profileId: "chip8",
      cartridgeSha256: sha256Hex(rom),
      keyframeInterval: 1,
    });
    let encoded;
    try {
      assert.equal(wrapped.load(rom).ok, true);
      for (let i = 0; i < 4; i++) wrapped.runFrame();
      const rec = wrapped.getReplayRecording();
      assert.equal(rec.startPaused, true, "Expected CHIP-8 boot recording to have startPaused:true");
      encoded = replay.encodeVmReplayToRunFrames(rec, { appId: "chip8-start-paused", modeRoot: "system" });
    } finally {
      wrapped.dispose?.();
    }

    const ctrl = viewer.createReplayController(
      { header: encoded.header, frames: encoded.frames },
      { deps: liveSessionApi, romBytes: rom, coreWasmModule: coreMod },
    );
    try {
      const ver = await ctrl.verify();
      assert.equal(ver.ok, true, `CHIP-8 replay-viewer verify failed: ${JSON.stringify(ver)}`);
      ctrl.seek(encoded.frames.length - 1);
      const view = ctrl.currentView();
      assert.ok(view?.rgba instanceof Uint8Array && view.rgba.byteLength > 0);
      assert.equal(
        sha256Hex(view.rgba),
        ver.finalFbSha256,
        "CHIP-8 startPaused:true rendered framebuffer SHA must match verified finalFbSha256 bit-exact",
      );
    } finally {
      ctrl.destroy?.();
    }
  }

  // 2. WASM-4 mid-run pause/resume recording (3 active frames -> pause -> 10 paused frames -> resume -> 2 active frames)
  {
    const rom = loadFixtureBytes("wasm4/beacon.wasm");
    const raw = await createSystemAdapter("wasm4");
    const wrapped = replay.createRecordedAdapter(raw, {
      systemId: "wasm4",
      profileId: raw.describe().profileId,
      cartridgeSha256: sha256Hex(rom),
      keyframeInterval: 2,
    });
    let encoded;
    try {
      assert.equal(wrapped.load(rom).ok, true);
      for (let i = 0; i < 3; i++) wrapped.runFrame();
      wrapped.pause();
      for (let i = 0; i < 10; i++) wrapped.runFrame();
      wrapped.resume();
      for (let i = 0; i < 2; i++) wrapped.runFrame();
      const rec = wrapped.getReplayRecording();
      const pauseResumeCount = rec.events.filter((e) => e.kind === "pause" || e.kind === "resume").length;
      assert.equal(pauseResumeCount, 2, "Expected 2 pause/resume events");
      encoded = replay.encodeVmReplayToRunFrames(rec, { appId: "wasm4-pause-resume", modeRoot: "system" });
    } finally {
      wrapped.dispose?.();
    }

    const ctrl = viewer.createReplayController(
      { header: encoded.header, frames: encoded.frames },
      { deps: liveSessionApi, romBytes: rom },
    );
    try {
      const ver = await ctrl.verify();
      assert.equal(ver.ok, true, `WASM-4 pause/resume replay-viewer verify failed: ${JSON.stringify(ver)}`);
      ctrl.seek(encoded.frames.length - 1);
      const finalView = ctrl.currentView();
      assert.ok(finalView?.rgba instanceof Uint8Array && finalView.rgba.byteLength > 0);
      assert.equal(
        sha256Hex(finalView.rgba),
        ver.finalFbSha256,
        "WASM-4 mid-run pause/resume rendered framebuffer SHA must match verified finalFbSha256 bit-exact",
      );
      // Scrub back and forth to verify stable bit-exact restoration
      ctrl.seek(0);
      ctrl.seek(encoded.frames.length - 1);
      assert.equal(sha256Hex(ctrl.currentView().rgba), ver.finalFbSha256);
    } finally {
      ctrl.destroy?.();
    }
  }
});

// ===========================================================================
// T5-B3 [HIGH] — src/league.mjs D1 boardSpec.direction Hijack Defense
// ===========================================================================

test("T5-B3 — src/league.mjs refuses forged verified D1 rows, hidden self_reported rows, and unsigned D1 sort_direction columns when resolving boardSpec.direction (oracle: M6 Phase 2 T5-B3 signed sortDirection authority)", async (t) => {
  const ctx = createLeaderboardRunsEnv(t);
  const actor1 = ctx.makeLeagueActor(301);
  const actor2 = ctx.makeLeagueActor(302);
  const actor3 = ctx.makeLeagueActor(303);
  const actor4 = ctx.makeLeagueActor(304);
  const scope = "t5-custom-cart";
  const now = Date.now();

  const insertRunRow = ({ runId, owner, boardId, trust, replayed, sortDirection, score, metric = "points", headerObj }) => {
    ctx.d1.db.prepare(
      `INSERT INTO runs_public (
         run_id, owner, app_id, app_version, build_sha256, mode_root,
         seed, settings_hash, started_at, ended_at, status,
         frame_count, total_bytes, ticks, rounds, final_state_hash, score, metric,
         trust, replayed, offline, next_tick_assisted, settings_changed, restarted,
         header_json, updated_at, board_id, sort_direction, verification_tier
       ) VALUES (?, ?, ?, '1', ?, 'system', '0', ?, ?, ?, 'ended', 10, 100, 10, 1, ?, ?, ?, ?, ?, 0, 0, 0, 0, ?, ?, ?, ?, ?)`,
    ).run(
      runId,
      owner,
      scope,
      "1".repeat(64),
      "2".repeat(64),
      now - 5000,
      now - 1000,
      "3".repeat(64),
      score,
      metric,
      trust,
      replayed,
      JSON.stringify(headerObj),
      now,
      boardId,
      sortDirection,
      trust === "verified" ? "verified_replay" : "self_reported",
    );
  };

  // Vector 1: Forged trust='verified' D1 row with invalid Ed25519 signature -> must NOT flip direction to "asc"
  insertRunRow({
    runId: "t5_forged_dir_01",
    owner: actor1.id,
    boardId: "custom:speed",
    trust: "verified",
    replayed: 1,
    sortDirection: "asc",
    score: 100,
    headerObj: {
      scoreProof: {
        format: "id.run.receipt/v1",
        issuer: ctx.origin,
        mode: "replay",
        runId: "t5_forged_dir_01",
        appId: scope,
        playerId: actor1.id,
        boardId: "custom:speed",
        sortDirection: "asc",
        score: 100,
        metric: "points",
        settingsHash: "2".repeat(64),
        buildSha256: "1".repeat(64),
        finalStateHash: "3".repeat(64),
        evidenceSha256: "4".repeat(64),
        abi: "id.vm-replay/v1",
        systemId: "zzt",
        verificationTier: "verified_replay",
        startedAt: now - 5000,
        receivedAt: now - 1000,
        elapsedMs: 1000,
        seed: "0",
        resultId: "5".repeat(64),
        signature: { algorithm: "Ed25519", keyId: "6".repeat(64), signature: "f".repeat(128) },
      },
    },
  });

  // Vector 2: Hidden self_reported D1 row with sort_direction='asc' -> must NOT flip default verified-only GET
  insertRunRow({
    runId: "t5_self_dir_02",
    owner: actor2.id,
    boardId: "custom:selfonly",
    trust: "self_reported",
    replayed: 0,
    sortDirection: "asc",
    score: 200,
    headerObj: {},
  });

  // Vector 3: Legitimately signed Ed25519 receipt that OMITS sortDirection, paired with tampered D1 sort_direction='asc'
  const signReceipt = async (details) => {
    const resultId = liveSessionApi.sha256HexSync(liveSessionApi.canonicalRunJson(details));
    const signed = { ...details, resultId };
    const signature = await ctx.env.signRunReceipt(liveSessionApi.canonicalRunJson(signed));
    return { ...signed, signature };
  };
  const receiptNoDir = await signReceipt({
    format: "id.run.receipt/v1",
    issuer: ctx.origin,
    mode: "replay",
    runId: "t5_signed_nodir_03",
    appId: scope,
    playerId: actor3.id,
    boardId: "custom:signednodir",
    score: 300,
    metric: "points",
    settingsHash: "2".repeat(64),
    buildSha256: "1".repeat(64),
    cartridgeSha256: "1".repeat(64),
    finalStateHash: "3".repeat(64),
    evidenceSha256: "4".repeat(64),
    abi: "id.vm-replay/v1",
    systemId: "zzt",
    verificationTier: "verified_replay",
    startedAt: now - 5000,
    receivedAt: now - 1000,
    elapsedMs: 1000,
    seed: "0",
    replayUrl: "/try/runs/t5_signed_nodir_03?format=html",
  });
  insertRunRow({
    runId: "t5_signed_nodir_03",
    owner: actor3.id,
    boardId: "custom:signednodir",
    trust: "verified",
    replayed: 1,
    sortDirection: "asc",
    score: 300,
    headerObj: { scoreProof: { receipt: receiptNoDir } },
  });

  // Control: Legitimately signed receipt explicitly binding sortDirection: "asc" MUST return "asc"
  const receiptAsc = await signReceipt({
    format: "id.run.receipt/v1",
    issuer: ctx.origin,
    mode: "replay",
    runId: "t5_signed_asc_04",
    appId: scope,
    playerId: actor4.id,
    boardId: "custom:signedasc",
    sortDirection: "asc",
    score: 4200,
    metric: "timeMs",
    settingsHash: "2".repeat(64),
    buildSha256: "1".repeat(64),
    cartridgeSha256: "1".repeat(64),
    finalStateHash: "3".repeat(64),
    evidenceSha256: "4".repeat(64),
    abi: "id.vm-replay/v1",
    systemId: "zzt",
    verificationTier: "verified_replay",
    startedAt: now - 5000,
    receivedAt: now - 1000,
    elapsedMs: 1000,
    seed: "0",
    replayUrl: "/try/runs/t5_signed_asc_04?format=html",
  });
  insertRunRow({
    runId: "t5_signed_asc_04",
    owner: actor4.id,
    boardId: "custom:signedasc",
    trust: "verified",
    replayed: 1,
    sortDirection: "asc",
    score: 4200,
    metric: "timeMs",
    headerObj: { scoreProof: { receipt: receiptAsc } },
  });

  const r1 = await ctx.leagueGet({ scope, boardId: "custom:speed" });
  assert.equal(r1.status, 200);
  assert.equal(r1.body.boardSpec?.direction, "desc", "Forged verified row must not flip boardSpec.direction to asc");
  assert.equal((r1.body.rows ?? []).length, 0);

  const r2 = await ctx.leagueGet({ scope, boardId: "custom:selfonly" });
  assert.equal(r2.status, 200);
  assert.equal(r2.body.boardSpec?.direction, "desc", "Hidden self_reported row must not flip default verified boardSpec.direction");

  const r3 = await ctx.leagueGet({ scope, boardId: "custom:signednodir" });
  assert.equal(r3.status, 200);
  assert.equal(r3.body.boardSpec?.direction, "desc", "Signed receipt omitting sortDirection must default to desc, ignoring unsigned D1 sort_direction");

  const r4 = await ctx.leagueGet({ scope, boardId: "custom:signedasc" });
  assert.equal(r4.status, 200);
  assert.equal(r4.body.boardSpec?.direction, "asc", "Cryptographically signed sortDirection:'asc' must be honored");
});

// ===========================================================================
// T5-B4 [MEDIUM] — Multi-Segment Pool Exclusion Parity
// ===========================================================================

test("T5-B4 — Multi-segment Pool scopes are consistently excluded across board-specs.mjs, league.mjs, store.mjs, and super/boards.mjs (oracle: M6 Phase 2 T5-B4 cross-module Pool parity)", async () => {
  const boardSpecs = await loadContractModule("src/board-specs.mjs", [
    "isPoolExcludedScope",
    "resolveAppBoardSpecs",
  ]);
  const league = await loadContractModule("src/league.mjs", ["isPoolExcluded", "mergeShardStandings"]);
  const superBoards = await loadContractModule("super/boards.mjs", ["isPoolGame"]);
  const storeMod = await loadContractModule("src/store.mjs", ["discoverApp", "isLeaderboardExcluded"]);

  const poolScopes = [
    "pool/v2",
    "super-backroom-pool:main",
    "a/pool/b",
    "a/b/pool/table",
    "pool:level:1",
    "wasm4/pool/sub",
    "backroom-pool/demo",
    "foo\\pool\\bar",
  ];

  for (const s of poolScopes) {
    assert.equal(superBoards.isPoolGame(s), true, `super/boards.mjs isPoolGame(${s})`);
    assert.equal(boardSpecs.isPoolExcludedScope(s), true, `board-specs.mjs isPoolExcludedScope(${s})`);
    assert.equal(league.isPoolExcluded(s), true, `league.mjs isPoolExcluded(${s})`);
    assert.equal(storeMod.isLeaderboardExcluded(s), true, `store.mjs isLeaderboardExcluded(${s})`);
    assert.equal(boardSpecs.resolveAppBoardSpecs(s).excluded, true, `resolveAppBoardSpecs(${s}) must be excluded`);
    const disc = storeMod.discoverApp({ id: s, name: s, kind: "cartridge", systemId: "wasm4" });
    assert.equal(disc.leaderboardSupport?.excluded, true, `store.discoverApp(${s}) must be excluded`);
    assert.equal(disc.leaderboardSupport?.eligible, false, `store.discoverApp(${s}) must not be eligible`);
    assert.equal(disc.leaderboardSupport?.selfReportedLookup, false, `store.discoverApp(${s}) must disable selfReportedLookup`);
  }

  // mergeShardStandings must drop all multi-segment Pool shard rows
  const merged = league.mergeShardStandings([
    [
      { playerId: "u-" + "1".repeat(64), scope: "pool/v2", score: 500, trust: "verified" },
      { playerId: "u-" + "2".repeat(64), scope: "super-backroom-pool:main", score: 400, trust: "verified" },
    ],
  ]);
  assert.equal(merged.length, 0, `mergeShardStandings must drop multi-segment Pool rows, got ${JSON.stringify(merged)}`);
});

// ===========================================================================
// T5-B5 [MEDIUM] — Player Scorebook Hyphenated self-reported & pageProof Filtering
// ===========================================================================

test("T5-B5 — player/club/scores.mjs hides hyphenated 'self-reported', 'offline', 'step_assisted', and pageProof viewerWindow/viewerRank entries when !wantSelf (oracle: M6 Phase 2 T5-B5 Option 4 defense-in-depth)", async () => {
  const scoresMod = await loadContractModule("player/club/scores.mjs", ["mountScorebook"]);

  // Case 1: Non-pageProof with hyphenated "self-reported" in viewerRank & viewerWindow
  {
    const dom = createFakeDom({ href: "https://id.test/try/player/" });
    try {
      const statusEl = dom.document.createElement("div");
      statusEl.id = "status";
      dom.document.body.appendChild(statusEl);
      const host = dom.document.createElement("details");
      dom.document.body.appendChild(host);
      const sb = scoresMod.mountScorebook({
        id: "bricks",
        game: { id: "bricks", name: "Bricks", solo: true },
        host,
        redraw: () => {},
        services: {
          online: true,
          discussions() { return []; },
          async verifiedStandings() {
            return {
              rows: [],
              selfReportedRows: [
                { displayName: "HyphenLeakPlayer", score: 999, rank: 1, trust: "self-reported", verificationTier: "self-reported" },
              ],
              stepAssistedRows: [],
              offlineRows: [],
              viewerRank: { rank: 1, totalPlayers: 1, score: 888, trust: "self-reported", verificationTier: "self-reported" },
              viewerWindow: [
                { displayName: "HyphenLeakPlayer", score: 999, rank: 1, trust: "self-reported", verificationTier: "self-reported" },
                { displayName: "OfflineLeakPlayer", score: 777, rank: 2, trust: "offline" },
              ],
              totalPlayers: 0,
              supported: true,
              selfReportedAvailable: true,
            };
          },
        },
      });
      assert.equal(sb.openStandings(), true);
      await new Promise((r) => setTimeout(r, 25));

      const defaultText = host.textContent;
      assert.doesNotMatch(defaultText, /HyphenLeakPlayer/, `Default verified scorebook leaked hyphenated self-reported viewerWindow: ${defaultText}`);
      assert.doesNotMatch(defaultText, /OfflineLeakPlayer/, `Default verified scorebook leaked offline viewerWindow: ${defaultText}`);
      assert.doesNotMatch(defaultText, /Score 888/, `Default verified scorebook leaked hyphenated self-reported viewerRank: ${defaultText}`);

      // Toggle opt-in checkbox ON -> self-reported becomes visible
      const checkbox = host.querySelectorAll("input").find((el) => el.type === "checkbox");
      assert.ok(checkbox, "Expected opt-in self-reported checkbox");
      checkbox.checked = true;
      checkbox.onchange();
      await new Promise((r) => setTimeout(r, 25));
      assert.match(host.textContent, /HyphenLeakPlayer/, "Opting in must reveal self-reported entries");
      sb?.destroy?.();
    } finally {
      dom.restore();
    }
  }

  // Case 2: pageProof branch with self_reported viewerWindow entry when !wantSelf
  {
    const dom = createFakeDom({ href: "https://id.test/try/player/" });
    try {
      const statusEl = dom.document.createElement("div");
      statusEl.id = "status";
      dom.document.body.appendChild(statusEl);
      const host = dom.document.createElement("details");
      dom.document.body.appendChild(host);
      const sb = scoresMod.mountScorebook({
        id: "bricks",
        game: { id: "bricks", name: "Bricks", solo: true },
        host,
        redraw: () => {},
        services: {
          online: true,
          discussions() { return []; },
          async verifiedStandings() {
            return {
              pageProof: { signature: { keyId: "k1" } },
              rows: [],
              selfReportedRows: [],
              viewerWindow: [
                { resultId: "r-self-1", displayName: "PageProofSelfLeak", score: 777, rank: 1, trust: "self_reported", verificationTier: "self_reported" },
              ],
              totalPlayers: 0,
              supported: true,
              selfReportedAvailable: true,
            };
          },
        },
      });
      assert.equal(sb.openStandings(), true);
      await new Promise((r) => setTimeout(r, 25));
      assert.doesNotMatch(
        host.textContent,
        /PageProofSelfLeak/,
        `pageProof branch leaked self_reported viewerWindow when !wantSelf: ${host.textContent}`,
      );
      sb?.destroy?.();
    } finally {
      dom.restore();
    }
  }
});

// ===========================================================================
// T5-R2-A1 [CRITICAL] — Shared PACKAGES Provenance, verifyScore Forwarding & Case/Underscore Normalization
// ===========================================================================

test("T5-R2-A1 — Shared PACKAGES content-addressed ROMs require appId authority, verifyScore forwards untrustedRomSource, and native-app/system-prefix checks normalize case & underscores (oracle: M6 Phase 2 Round 2 T5-R2-A1 receipt forgery closure)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", [
    "createRecordedAdapter",
    "encodeVmReplayToRunFrames",
  ]);
  const runs = await loadContractModule("src/runs.mjs", ["verifyServerRun"]);
  const scoreVerifier = await loadContractModule("src/score-verifier.mjs", ["verifyScore"]);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(199);

  // Build 1-frame PICO-8 telemetry cart emitting @IDTV1:score,0,999999999
  const fakePico8 = utf8.encode(
    'pico-8 cartridge // http://www.pico-8.com\nversion 41\n__lua__\nfunction _init()\n  printh("@IDTV1:score,0,999999999")\nend\nfunction _update() end\nfunction _draw() end\n',
  );
  const fakePico8Sha = sha256Hex(fakePico8);
  const rawPico = await createSystemAdapter("pico8", { extraOpts: { enableTelemetry: true } });
  const wrapPico = replay.createRecordedAdapter(rawPico, {
    systemId: "pico8",
    profileId: rawPico.describe().profileId,
    cartridgeSha256: fakePico8Sha,
    enableTelemetry: true,
    keyframeInterval: 1,
  });
  let picoRec;
  try {
    assert.equal(wrapPico.load(fakePico8, { enableTelemetry: true }).ok, true);
    wrapPico.runFrame();
    picoRec = wrapPico.getReplayRecording();
  } finally {
    wrapPico.dispose?.();
  }

  // Vector A: Seed fakePico8 in shared content-addressed env.PACKAGES (zero romBytes / zero romBase64)
  await ctx.packages.put(`cartridges/sha256/${fakePico8Sha}`, fakePico8);
  for (const [victimAppId, expectedStatus] of [
    ["zmachine_zork1", "system_mismatch"],
    ["user-published-roc-app", "rom_untrusted"],
    ["pico8/someone-elses-unregistered-cart", "rom_untrusted"],
  ]) {
    const enc = replay.encodeVmReplayToRunFrames(picoRec, { appId: victimAppId, modeRoot: "system" });
    const res = await runs.verifyServerRun(
      { header: enc.header, frames: enc.frames, row: { app_id: enc.header.appId } },
      ctx.env,
      { owner: actor.id },
    );
    assert.equal(res.statusCode, 422, `Vector A (${victimAppId}) must reject with 422, got ${JSON.stringify(res)}`);
    assert.equal(res.result.ok, false);
    assert.equal(res.result.status, expectedStatus);
    assert.equal(res.result.receipt, null);
  }

  // Vector A positive control: self-certifying sha256-<sha> DOES work from shared PACKAGES
  {
    const selfAppId = `sha256-${fakePico8Sha}`;
    const enc = replay.encodeVmReplayToRunFrames(picoRec, { appId: selfAppId, modeRoot: "system" });
    const res = await runs.verifyServerRun(
      { header: enc.header, frames: enc.frames, row: { app_id: selfAppId } },
      ctx.env,
      { owner: actor.id },
    );
    assert.equal(res.statusCode, 200, `Self-certifying sha256 appId must succeed: ${JSON.stringify(res)}`);
    assert.equal(res.result.ok, true);
    assert.equal(res.result.receipt?.format, "id.run.receipt/v1");
  }

  // Vector B: verifyScore() must forward context.untrustedRomSource -> verifyVmRun()
  {
    const enc = replay.encodeVmReplayToRunFrames(picoRec, { appId: "pico8/unregistered-victim", modeRoot: "system" });
    const res = await scoreVerifier.verifyScore(
      { header: enc.header, frames: enc.frames, row: { app_id: enc.header.appId } },
      ctx.env,
      { romBytes: fakePico8, untrustedRomSource: true, owner: actor.id },
    );
    assert.equal(res.statusCode, 422, `verifyScore must forward untrustedRomSource: ${JSON.stringify(res)}`);
    assert.equal(res.result.ok, false);
    assert.equal(res.result.status, "rom_untrusted");
    assert.equal(res.result.receipt, null);
  }

  // Vector C: Case & underscore normalization on native non-cartridge apps & VM system prefixes
  for (const nativeVariant of ["COMET-RALLY", "comet_rally", "Comet_Rally"]) {
    const enc = replay.encodeVmReplayToRunFrames(picoRec, { appId: "pico8/placeholder", modeRoot: "system" });
    const hdr = { ...enc.header, appId: nativeVariant };
    const res = await runs.verifyServerRun(
      { header: hdr, frames: enc.frames, row: { app_id: nativeVariant } },
      ctx.env,
      { romBytes: fakePico8, owner: actor.id },
    );
    assert.equal(res.statusCode, 422, `runs.verifyServerRun must block '${nativeVariant}': ${JSON.stringify(res)}`);
    assert.equal(res.result.status, "unsupported_system");
    assert.equal(res.result.receipt, null);

    // Direct recording with valid recordingSha256 & cartridgeId set to native Roc variant
    const rawVar = await createSystemAdapter("pico8", { extraOpts: { enableTelemetry: true } });
    const wrapVar = replay.createRecordedAdapter(rawVar, {
      systemId: "pico8",
      profileId: rawVar.describe().profileId,
      cartridgeId: nativeVariant,
      cartridgeSha256: fakePico8Sha,
      enableTelemetry: true,
      keyframeInterval: 1,
    });
    let variantRec;
    try {
      assert.equal(wrapVar.load(fakePico8, { enableTelemetry: true }).ok, true);
      wrapVar.runFrame();
      variantRec = wrapVar.getReplayRecording();
    } finally {
      wrapVar.dispose?.();
    }
    const direct = await verifier.verifyVmRun({
      env: ctx.env,
      recording: variantRec,
      romBytes: fakePico8,
      owner: actor.id,
    });
    assert.equal(direct.ok, false, `verifyVmRun must block rec.cartridgeId='${nativeVariant}'`);
    assert.equal(direct.status, "unsupported_system");
    assert.equal(direct.receipt, null);

    // Self-certifying appId with sourceAppId set to native Roc variant
    const srcSpoof = await runs.verifyServerRun(
      {
        header: {
          ...enc.header,
          appId: `sha256-${fakePico8Sha}`,
          settings: { ...enc.header.settings, sourceAppId: nativeVariant },
        },
        frames: enc.frames,
        row: { app_id: `sha256-${fakePico8Sha}` },
      },
      ctx.env,
      { romBytes: fakePico8, untrustedRomSource: true, owner: actor.id },
    );
    assert.equal(srcSpoof.statusCode, 422, `sourceAppId='${nativeVariant}' must fail closed`);
    assert.equal(srcSpoof.result.status, "unsupported_system");
    assert.equal(srcSpoof.result.receipt, null);
  }

  // Vector C: Underscore system prefixes (`zmachine_zork1`, `zzt_demo`, `makecode_arcade_foo`, `lowres_nx_bar`)
  for (const underId of ["zmachine_zork1", "zzt_demo", "makecode_arcade_foo", "lowres_nx_bar"]) {
    const enc = replay.encodeVmReplayToRunFrames(picoRec, { appId: underId, modeRoot: "system" });
    const res = await verifier.verifyVmRun({
      env: ctx.env,
      header: enc.header,
      frames: enc.frames,
      romBytes: fakePico8,
      owner: actor.id,
    });
    assert.equal(res.ok, false, `Underscore prefix '${underId}' must reject pico8 replay`);
    assert.equal(res.status, "system_mismatch");
    assert.equal(res.receipt, null);
  }
});

// ===========================================================================
// T5-R2-A2 [MEDIUM] — vendor_sync.py Zero-Loss None/Missing, Encoded Paths, Discovery Paths & Bool Count
// ===========================================================================

test("T5-R2-A2 — vendor_sync.py blocks None/missing prev cartridges, percent-encoded/whitespace paths, unsafe discovery paths, primitive manifests, and bool cartridgeCount (oracle: M6 Phase 2 Round 2 T5-R2-A2 vendor validation hardening)", async () => {
  const pyOut = runPythonInline(`
import importlib.util, json
from pathlib import Path
spec = importlib.util.spec_from_file_location("vendor_sync", Path("pkgs/id/scripts/vendor_sync.py"))
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

sha = "a" * 40
# 1) check_zero_loss with None / missing cartridges
next_lock = {"sources": {"s1": {"cartridges": []}}}
ok_none, errs_none, _ = mod.check_zero_loss({"sources": {"s1": {"cartridges": None}}}, next_lock)
ok_missing, errs_missing, _ = mod.check_zero_loss({"sources": {"s1": {}}}, next_lock)

# 2) _is_safe_rel_path encoded traversal & whitespace
bad_paths = [
    "games/%2e%2e/etc/passwd",
    "games/%252e%252e/etc/passwd",
    " games/foo.nes",
    "games/.. /foo.nes",
]
path_results = {p: mod._is_safe_rel_path(p) for p in bad_paths}

# 3) validate_sources_config discovery.manifestPath & inventoryPath + primitive manifest
base_src = {
    "id": "s1", "kind": "cartridge", "systemId": "chip8",
    "upstreamOwner": "org", "upstreamRepo": "repo", "defaultBranch": "main",
    "vendorRepo": "repo", "declaredSpdx": "MIT", "copyleftFamily": "none",
    "licenseFile": "LICENSE", "licenseEvidence": "MIT",
}
disc_errs = mod.validate_sources_config({
    "schema": mod.SOURCES_SCHEMA, "vendorOrg": "developing-today-vendored",
    "sources": [{**base_src, "discovery": {"mode": "manifest-json", "manifestPath": "../../etc/passwd", "inventoryPath": "../secret.json"}}],
})
prim_err = None
try:
    mod.discover_cartridges({**base_src, "discovery": {"mode": "manifest-json", "manifestPath": "programs.json"}}, ["programs.json"], sha, sha, "developing-today-vendored", lambda _: b"123")
except mod.PolicyError as exc:
    prim_err = str(exc)

# 4) validate_lock_file bool cartridgeCount
cart = {
    "cartridgeId": "chip8/demo", "path": "roms/demo.ch8", "title": "Demo",
    "author": "A", "spdx": "MIT", "licenseState": "declared",
    "sha256": "b" * 64,
    "upstreamUrl": f"https://github.com/org/repo/blob/{sha}/roms/demo.ch8",
    "vendorUrl": f"https://github.com/developing-today-vendored/repo/blob/{sha}/roms/demo.ch8",
}
lock_bool = {
    "schema": mod.LOCK_SCHEMA, "vendorOrg": "developing-today-vendored",
    "sources": {"s1": {
        "id": "s1", "kind": "cartridge", "systemId": "chip8",
        "upstreamUrl": f"https://github.com/org/repo/tree/{sha}", "upstreamRevision": sha,
        "vendorUrl": f"https://github.com/developing-today-vendored/repo/tree/{sha}", "vendorRevision": sha,
        "mirrored": True, "declaredSpdx": "MIT", "detectedSpdx": "MIT",
        "licenseState": "declared", "copyleftFamily": "none",
        "cartridgeCount": True, "cartridges": [cart],
    }},
}
bool_errs = mod.validate_lock_file({"schema": mod.SOURCES_SCHEMA, "vendorOrg": "developing-today-vendored", "sources": [base_src]}, lock_bool)

print(json.dumps({
    "ok_none": ok_none, "errs_none": errs_none,
    "ok_missing": ok_missing, "errs_missing": errs_missing,
    "path_results": path_results,
    "disc_errs": disc_errs,
    "prim_err": prim_err,
    "bool_errs": bool_errs,
}))
  `);
  assert.equal(pyOut.status, 0, `Python probe failed: ${pyOut.stderr}`);
  const parsed = JSON.parse(pyOut.stdout);
  assert.equal(parsed.ok_none, false);
  assert.equal(parsed.ok_missing, false);
  assert.ok(parsed.errs_none.some((e) => e.includes("INVALID_PREV_LOCK")));
  assert.ok(parsed.errs_missing.some((e) => e.includes("INVALID_PREV_LOCK")));
  for (const [p, ok] of Object.entries(parsed.path_results)) {
    assert.equal(ok, false, `_is_safe_rel_path must reject ${p}`);
  }
  assert.ok(parsed.disc_errs.some((e) => e.includes("discovery.manifestPath")));
  assert.ok(parsed.disc_errs.some((e) => e.includes("discovery.inventoryPath")));
  assert.match(parsed.prim_err ?? "", /must be a JSON object or array/);
  assert.ok(parsed.bool_errs.some((e) => e.includes("cartridgeCount")));
});

// ===========================================================================
// T5-R2-A3 [MEDIUM] — save-envelope.mjs Multiplicative PB Envelope Amplification Cap
// ===========================================================================

test("T5-R2-A3 — save-envelope.mjs caps cumulative PB metrics size and total serialized PB envelope budget (oracle: M6 Phase 2 Round 2 T5-R2-A3 amplification defense)", async () => {
  const envMod = await loadContractModule("platforms/save-envelope.mjs", [
    "createPersonalBestEnvelope",
    "validatePersonalBestEnvelope",
    "upsertPersonalBestRecord",
  ]);
  const sha = "c".repeat(64);
  const baseEnv = envMod.createPersonalBestEnvelope({
    systemId: "chip8",
    profileId: "chip8-v1",
    cartId: "chip8/beacon",
    sha256: sha,
    records: [],
    updatedAt: 1000,
  });

  // Single-record multiplicative bomb: 32 keys x 256 elements x 256 chars (~2.02 MiB)
  const hugeMetrics = {};
  const chunk = "x".repeat(256);
  for (let k = 0; k < 32; k++) {
    hugeMetrics[`k_${k}`] = Array.from({ length: 256 }, () => chunk);
  }
  const singleRes = envMod.upsertPersonalBestRecord(baseEnv, {
    boardId: "main",
    metric: "score",
    sort: "desc",
    value: 100,
    trust: "self_reported",
    recordedAt: 1001,
    metrics: hugeMetrics,
  });
  assert.equal(singleRes.ok, false, "Multiplicative 2 MiB metrics bomb must be rejected");
  assert.equal(singleRes.code, "invalid_pb_metrics");

  // Multi-record envelope bomb: 80 records x ~3.5 KiB valid metrics (~280 KiB > 256 KiB cap)
  const smallChunk = "y".repeat(200);
  const perRecordMetrics = {};
  for (let k = 0; k < 16; k++) perRecordMetrics[`m_${k}`] = smallChunk; // ~3,360 chars (< 4096 cap)
  const manyRecords = [];
  for (let i = 0; i < 80; i++) {
    manyRecords.push({
      boardId: `level:${i}`,
      metric: "score",
      sort: "desc",
      value: i + 1,
      trust: "self_reported",
      recordedAt: 1000 + i,
      note: "n".repeat(250),
      metrics: perRecordMetrics,
    });
  }
  assert.throws(
    () =>
      envMod.createPersonalBestEnvelope({
        systemId: "chip8",
        profileId: "chip8-v1",
        cartId: "chip8/beacon",
        sha256: sha,
        records: manyRecords,
        updatedAt: 2000,
      }),
    /maximum serialized size/i,
    "createPersonalBestEnvelope must reject >256 KiB multi-record PB envelopes",
  );
  const valHuge = envMod.validatePersonalBestEnvelope({
    schema: "id.vm-pb/v1",
    systemId: "chip8",
    profileId: "chip8-v1",
    cartId: "chip8/beacon",
    sha256: sha,
    updatedAt: 2000,
    records: manyRecords,
  });
  assert.equal(valHuge.ok, false);
  assert.equal(valHuge.code, "payload_too_large");
});

// ===========================================================================
// T5-B6 [HIGH] — player/replay-viewer.mjs Trailing Final-Frame Events (step / sendText)
// ===========================================================================

test("T5-B6 — player/replay-viewer.mjs captures post-trailing-event framebuffer & transcript at rec.totalFrames for CHIP-8 step(), Z-Machine sendText(), and Glulx sendText() (oracle: M6 Phase 2 Round 2 T5-B6 trailing-event parity)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", [
    "createRecordedAdapter",
    "encodeVmReplayToRunFrames",
  ]);
  const viewerMod = await loadContractModule("player/replay-viewer.mjs", ["createReplayController"]);

  // 1) CHIP-8 totalFrames=0 + 40 step() calls, AND totalFrames=2 (paused) + 40 trailing step() calls
  const ch8Rom = loadFixtureBytes("chip8/base_smoke.ch8");
  const ch8Sha = sha256Hex(ch8Rom);
  const ch8Core = await getCompiledCoreModule("chip8");
  for (const runFramesBeforeStep of [0, 2]) {
    const raw = await createSystemAdapter("chip8", { useCoreModule: true });
    const wrapped = replay.createRecordedAdapter(raw, {
      systemId: "chip8",
      profileId: raw.describe().profileId,
      cartridgeSha256: ch8Sha,
      keyframeInterval: 1,
    });
    let encoded;
    let expectedFbSha;
    try {
      assert.equal((await wrapped.load(ch8Rom)).ok, true);
      if (runFramesBeforeStep > 0) {
        wrapped.pause();
        for (let i = 0; i < runFramesBeforeStep; i++) wrapped.runFrame();
      }
      for (let s = 0; s < 40; s++) wrapped.step();
      const rec = wrapped.getReplayRecording();
      assert.equal(rec.totalFrames, runFramesBeforeStep);
      expectedFbSha = rec.finalFbSha256;
      encoded = replay.encodeVmReplayToRunFrames(rec, { appId: "chip8/base-smoke", modeRoot: "system" });
    } finally {
      wrapped.dispose?.();
    }

    const ctrl = viewerMod.createReplayController(
      { header: encoded.header, frames: encoded.frames },
      { romBytes: ch8Rom, coreWasmModule: ch8Core },
    );
    const ver = await ctrl.verify();
    assert.equal(ver.ok, true, `CHIP-8 trailing step (frames=${runFramesBeforeStep}) verify failed: ${JSON.stringify(ver)}`);
    assert.equal(ver.finalFbSha256, expectedFbSha);
    ctrl.seek(encoded.frames.length - 1);
    const view = ctrl.currentView();
    assert.ok(view?.rgba, "Expected final frame RGBA view");
    assert.equal(
      sha256Hex(view.rgba),
      ver.finalFbSha256,
      `CHIP-8 (frames=${runFramesBeforeStep}) rendered final view must match post-step finalFbSha256`,
    );
  }

  // 2) Z-Machine runFrame() + trailing sendText("north") + sendText("look")
  {
    const zRom = loadFixtureBytes("zmachine/beacon.z3");
    const zSha = sha256Hex(zRom);
    const zCore = await getCompiledCoreModule("zmachine");
    const raw = await createSystemAdapter("zmachine", { useCoreModule: true });
    const wrapped = replay.createRecordedAdapter(raw, {
      systemId: "zmachine",
      profileId: raw.describe().profileId,
      cartridgeSha256: zSha,
      keyframeInterval: 1,
    });
    let encoded;
    let expectedText;
    try {
      assert.equal((await wrapped.load(zRom)).ok, true);
      wrapped.runFrame();
      const beforeLen = wrapped.getTextOutput().length;
      wrapped.sendText("north");
      wrapped.sendText("look");
      expectedText = wrapped.getTextOutput();
      assert.ok(expectedText.length > beforeLen, "Z-Machine trailing sendText must extend transcript");
      const rec = wrapped.getReplayRecording();
      encoded = replay.encodeVmReplayToRunFrames(rec, { appId: "zmachine/beacon-z3", modeRoot: "system" });
    } finally {
      wrapped.dispose?.();
    }

    const ctrl = viewerMod.createReplayController(
      { header: encoded.header, frames: encoded.frames },
      { romBytes: zRom, coreWasmModule: zCore },
    );
    const ver = await ctrl.verify();
    assert.equal(ver.ok, true, `Z-Machine trailing sendText verify failed: ${JSON.stringify(ver)}`);
    ctrl.seek(encoded.frames.length - 1);
    const view = ctrl.currentView();
    assert.equal(view?.text, expectedText, "Z-Machine final view text must include trailing sendText output");
  }

  // 3) Glulx runFrame() + trailing sendText("north")
  {
    const gRom = loadFixtureBytes("glulx/beacon.ulx");
    const gSha = sha256Hex(gRom);
    const gCore = await getCompiledCoreModule("glulx");
    const raw = await createSystemAdapter("glulx", { useCoreModule: true });
    const wrapped = replay.createRecordedAdapter(raw, {
      systemId: "glulx",
      profileId: raw.describe().profileId,
      cartridgeSha256: gSha,
      keyframeInterval: 1,
    });
    let encoded;
    let expectedText;
    try {
      assert.equal((await wrapped.load(gRom)).ok, true);
      wrapped.runFrame();
      const beforeLen = wrapped.getTextOutput().length;
      wrapped.sendText("north");
      expectedText = wrapped.getTextOutput();
      assert.ok(expectedText.length > beforeLen, "Glulx trailing sendText must extend transcript");
      const rec = wrapped.getReplayRecording();
      encoded = replay.encodeVmReplayToRunFrames(rec, { appId: "glulx/beacon-ulx", modeRoot: "system" });
    } finally {
      wrapped.dispose?.();
    }

    const ctrl = viewerMod.createReplayController(
      { header: encoded.header, frames: encoded.frames },
      { romBytes: gRom, coreWasmModule: gCore },
    );
    const ver = await ctrl.verify();
    assert.equal(ver.ok, true, `Glulx trailing sendText verify failed: ${JSON.stringify(ver)}`);
    ctrl.seek(encoded.frames.length - 1);
    const view = ctrl.currentView();
    assert.equal(view?.text, expectedText, "Glulx final view text must include trailing sendText output");
  }
});

// ===========================================================================
// T5-B7 [HIGH] — player/replay-viewer.mjs Pyxel "pyxel:<num>" Key Decoding
// ===========================================================================

function buildStoredZip(entries) {
  const crcTable = new Uint32Array(256);
  for (let i = 0; i < 256; i++) {
    let c = i;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    crcTable[i] = c >>> 0;
  }
  const crc32 = (bytes) => {
    let c = 0xffffffff;
    for (let i = 0; i < bytes.length; i++) c = crcTable[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const locals = [];
  const centrals = [];
  let off = 0;
  for (const e of entries) {
    const nameB = utf8.encode(e.name);
    const raw = e.data instanceof Uint8Array ? e.data : utf8.encode(e.data);
    const crcVal = crc32(raw);
    const lh = new Uint8Array(30 + nameB.length);
    const lv = new DataView(lh.buffer);
    lv.setUint32(0, 0x04034b50, true);
    lv.setUint16(4, 20, true);
    lv.setUint32(14, crcVal, true);
    lv.setUint32(18, raw.length, true);
    lv.setUint32(22, raw.length, true);
    lv.setUint16(26, nameB.length, true);
    lh.set(nameB, 30);

    const ch = new Uint8Array(46 + nameB.length);
    const cv = new DataView(ch.buffer);
    cv.setUint32(0, 0x02014b50, true);
    cv.setUint16(4, 0x0314, true);
    cv.setUint16(6, 20, true);
    cv.setUint32(16, crcVal, true);
    cv.setUint32(20, raw.length, true);
    cv.setUint32(24, raw.length, true);
    cv.setUint16(28, nameB.length, true);
    cv.setUint32(38, 0o100644 << 16, true);
    cv.setUint32(42, off, true);
    ch.set(nameB, 46);

    locals.push(lh, raw);
    off += lh.length + raw.length;
    centrals.push(ch);
  }
  const cdLen = centrals.reduce((s, c) => s + c.length, 0);
  const eocd = new Uint8Array(22);
  const ev = new DataView(eocd.buffer);
  ev.setUint32(0, 0x06054b50, true);
  ev.setUint16(8, entries.length, true);
  ev.setUint16(10, entries.length, true);
  ev.setUint32(12, cdLen, true);
  ev.setUint32(16, off, true);
  const total = off + cdLen + eocd.length;
  const out = new Uint8Array(total);
  let pos = 0;
  for (const part of [...locals, ...centrals, eocd]) {
    out.set(part, pos);
    pos += part.length;
  }
  return out;
}

test("T5-B7 — player/replay-viewer.mjs decodes Pyxel 'pyxel:<num>' mouse/numeric key tags and renders bit-exact finalFbSha256 (oracle: M6 Phase 2 Round 2 T5-B7 Pyxel key decoding parity)", async () => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", [
    "createRecordedAdapter",
    "encodeVmReplayToRunFrames",
    "decodeEventKeyForAdapter",
  ]);
  const viewerMod = await loadContractModule("player/replay-viewer.mjs", ["createReplayController"]);

  const pyxapp = buildStoredZip([
    { name: ".pyxapp_startup_script", data: "app/main.py\n" },
    {
      name: "app/main.py",
      data: [
        "import pyxel",
        "pyxel.init(64, 64)",
        "def update():",
        "    pass",
        "def draw():",
        "    pyxel.cls(0)",
        "    if pyxel.btn(0x50000001):",
        "        pyxel.rect(4, 4, 20, 20, 8)",
        "pyxel.run(update, draw)",
        "",
      ].join("\n"),
    },
  ]);
  const pyxSha = sha256Hex(pyxapp);
  const pyxCore = await getCompiledCoreModule("pyxel");

  // Confirm unclicked baseline differs from clicked framebuffer
  const rawBase = await createSystemAdapter("pyxel", { useCoreModule: true });
  let unclickedSha;
  try {
    assert.equal(rawBase.load(pyxapp).ok, true);
    rawBase.runFrame();
    rawBase.runFrame();
    unclickedSha = sha256Hex(rawBase.getFrame().rgba);
  } finally {
    rawBase.dispose?.();
  }

  // Record MOUSE_BUTTON_LEFT (0x50000001 -> "pyxel:1342177281")
  const raw = await createSystemAdapter("pyxel", { useCoreModule: true });
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "pyxel",
    profileId: raw.describe().profileId,
    cartridgeSha256: pyxSha,
    keyframeInterval: 1,
  });
  let encoded;
  let clickedSha;
  try {
    assert.equal(wrapped.load(pyxapp).ok, true);
    wrapped.keyDown(0x50000001);
    wrapped.runFrame();
    wrapped.runFrame();
    const rec = wrapped.getReplayRecording();
    assert.ok(
      rec.events.some((e) => e.kind === "keyDown" && e.key === "pyxel:1342177281"),
      `Expected encoded pyxel:1342177281 event, got ${JSON.stringify(rec.events)}`,
    );
    clickedSha = rec.finalFbSha256;
    assert.notEqual(clickedSha, unclickedSha, "MOUSE_BUTTON_LEFT click must visibly change Pyxel framebuffer");
    encoded = replay.encodeVmReplayToRunFrames(rec, { appId: "pyxel/mouse-click-test", modeRoot: "system" });
  } finally {
    wrapped.dispose?.();
  }

  const ctrl = viewerMod.createReplayController(
    { header: encoded.header, frames: encoded.frames },
    { romBytes: pyxapp, coreWasmModule: pyxCore },
  );
  const ver = await ctrl.verify();
  assert.equal(ver.ok, true, `Pyxel mouse replay verify failed: ${JSON.stringify(ver)}`);
  assert.equal(ver.finalFbSha256, clickedSha);
  ctrl.seek(encoded.frames.length - 1);
  const view = ctrl.currentView();
  assert.ok(view?.rgba, "Expected Pyxel RGBA framebuffer view");
  assert.equal(
    sha256Hex(view.rgba),
    ver.finalFbSha256,
    "Replay viewer must decode pyxel:1342177281 and render bit-exact clicked framebuffer",
  );
});

// ===========================================================================
// T5-B8 [MEDIUM] — player/club/scores.mjs Filters data.rows & Inspects obj.receipt
// ===========================================================================

test("T5-B8 — player/club/scores.mjs strips unverified data.rows in both standard and pageProof branches and inspects obj.receipt provenance when !wantSelf (oracle: M6 Phase 2 Round 2 T5-B8 Option 4 row filtering)", async () => {
  const scoresMod = await loadContractModule("player/club/scores.mjs", ["mountScorebook"]);
  const validReceipt = {
    format: "id.run.receipt/v1",
    appId: "bricks",
    buildSha256: "1".repeat(64),
    validatorSha256: "2".repeat(64),
    settingsHash: "3".repeat(64),
    revision: "abcdef1234",
    abi: "id.roc-web-wasm/v1",
    issuer: "https://id.test",
    playerId: "u-" + "1".repeat(64),
    resultId: "res_verified_ok_01",
    evidenceSha256: "4".repeat(64),
    receivedAt: 1700000000000,
    elapsedMs: 12345,
    signature: { keyId: "k1", alg: "Ed25519", value: "00".repeat(64) },
    boardId: "main",
    score: 900,
    runId: "run_verified_ok_01",
    verificationTier: "verified_roc",
  };

  // Case 1: Standard branch — unverified rows via trust/verificationTier AND via receipt.verificationTier
  {
    const dom = createFakeDom({ href: "https://id.test/try/player/" });
    try {
      const statusEl = dom.document.createElement("div");
      statusEl.id = "status";
      dom.document.body.appendChild(statusEl);
      const host = dom.document.createElement("details");
      dom.document.body.appendChild(host);
      const sb = scoresMod.mountScorebook({
        id: "bricks",
        game: { id: "bricks", name: "Bricks", solo: true },
        host,
        redraw: () => {},
        services: {
          online: true,
          discussions() { return []; },
          async verifiedStandings() {
            return {
              rows: [
                { displayName: "VerifiedLegitPlayer", score: 900, rank: 1, trust: "verified", verificationTier: "verified_roc", receipt: validReceipt },
                { displayName: "StandardRowsSelfLeak", score: 555, rank: 2, trust: "SELF-REPORTED", verificationTier: "self  reported", receipt: { ...validReceipt, runId: "run_leak_1", score: 555 } },
                { displayName: "ReceiptTierSelfLeak", score: 444, rank: 3, receipt: { ...validReceipt, runId: "run_leak_2", score: 444, verificationTier: "self_reported" } },
              ],
              selfReportedRows: [],
              stepAssistedRows: [],
              offlineRows: [],
              viewerWindow: [],
              totalPlayers: 1,
              supported: true,
              selfReportedAvailable: true,
            };
          },
        },
      });
      assert.equal(sb.openStandings(), true);
      await new Promise((r) => setTimeout(r, 25));
      const text = host.textContent;
      assert.match(text, /VerifiedLegitPlayer/, "Verified row must still render");
      assert.doesNotMatch(text, /StandardRowsSelfLeak/, `Standard data.rows leaked SELF-REPORTED row: ${text}`);
      assert.doesNotMatch(text, /ReceiptTierSelfLeak/, `Standard data.rows leaked receipt.verificationTier=self_reported row: ${text}`);
      sb?.destroy?.();
    } finally {
      dom.restore();
    }
  }

  // Case 2: pageProof branch — unverified row in data.rows must be stripped when !wantSelf
  {
    const dom = createFakeDom({ href: "https://id.test/try/player/" });
    try {
      const statusEl = dom.document.createElement("div");
      statusEl.id = "status";
      dom.document.body.appendChild(statusEl);
      const host = dom.document.createElement("details");
      dom.document.body.appendChild(host);
      const sb = scoresMod.mountScorebook({
        id: "bricks",
        game: { id: "bricks", name: "Bricks", solo: true },
        host,
        redraw: () => {},
        services: {
          online: true,
          discussions() { return []; },
          async verifiedStandings() {
            return {
              board: "board_abc123456789",
              pageProof: { signature: { keyId: "k1" } },
              rows: [
                {
                  resultId: "res-pp-verified",
                  displayName: "PageProofVerifiedPlayer",
                  score: 800,
                  rank: 1,
                  receivedAt: 1700000000000,
                  buildSha256: "1".repeat(64),
                  revision: "rev1",
                  trust: "verified",
                  verificationTier: "verified_roc",
                },
                {
                  resultId: "res-pp-self",
                  displayName: "PageProofRowsSelfLeak",
                  score: 666,
                  rank: 2,
                  receivedAt: 1700000000000,
                  buildSha256: "1".repeat(64),
                  revision: "rev1",
                  trust: "self_reported",
                  verificationTier: "self_reported",
                },
              ],
              selfReportedRows: [],
              viewerWindow: [],
              totalPlayers: 1,
              supported: true,
              selfReportedAvailable: true,
            };
          },
        },
      });
      assert.equal(sb.openStandings(), true);
      await new Promise((r) => setTimeout(r, 25));
      const text = host.textContent;
      assert.match(text, /PageProofVerifiedPlayer/, "Verified pageProof row must render");
      assert.doesNotMatch(text, /PageProofRowsSelfLeak/, `pageProof data.rows leaked self_reported row: ${text}`);
      sb?.destroy?.();
    } finally {
      dom.restore();
    }
  }
});

// ===========================================================================
// T5-B9 [HIGH] — Launchpad Store Backend-to-UI Board Spec Normalization
// ===========================================================================

test("T5-B9 — Real discoverApp() string[] leaderboardSupport.boards normalize to full BoardSpecs in store/store.mjs for lantern-karts (ASC time_trial) and chess (match_competitive) against real src/league.mjs (oracle: M6 Phase 2 T5-B9 backend-to-UI board contract)", async (t) => {
  const storeBackend = await loadContractModule("src/store.mjs", ["discoverApp"]);
  const storeHtml = await readExplorerFile("store/index.html");
  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(909, "T5B9Racer");

  const lanternListing = storeBackend.discoverApp({
    id: "lantern-karts",
    name: "lantern-karts",
    title: "Lantern Karts",
    description: "Time-trial kart racer.",
    kind: "app",
    version: "1.0.0",
    launch: "/try/player/?app=lantern-karts",
  });
  const chessListing = storeBackend.discoverApp({
    id: "chess",
    name: "chess",
    title: "Chess",
    description: "Competitive match chess.",
    kind: "app",
    version: "1.0.0",
    launch: "/try/player/?app=chess",
  });

  // Confirm real discoverApp() contract emits string[] board IDs.
  assert.deepEqual(lanternListing.leaderboardSupport.boards, [
    "main",
    "track:circuit-1:lap",
    "track:circuit-1:race",
    "match:elo",
  ]);
  assert.deepEqual(chessListing.leaderboardSupport.boards, [
    "main",
    "match:elo",
    "match:wl",
  ]);

  // Case 1: lantern-karts (ASC time_trial) while GET /try/league/api returns HTTP 503
  {
    const leagueGets = [];
    const leaguePosts = [];
    const dom = createFakeDom({
      href: "https://id.test/try/store/?id=lantern-karts",
      fetchImpl: async (url, init = {}) => {
        const s = String(url);
        const method = String(init?.method || "GET").toUpperCase();
        if (s.includes("/try/store/api") || s.includes("./api")) {
          return new Response(
            JSON.stringify({
              actor: { id: actor.id, guest: false, name: actor.name },
              aliases: {},
              following: [],
              library: [],
              namespaces: [],
              listings: [lanternListing],
            }),
            { status: 200, headers: { "content-type": "application/json" } },
          );
        }
        if (s.includes("/try/league/api")) {
          const parsedUrl = new URL(s, "https://id.test");
          if (method === "GET") {
            leagueGets.push(parsedUrl.toString());
            return new Response(JSON.stringify({ error: "Service Unavailable" }), {
              status: 503,
              headers: { "content-type": "application/json" },
            });
          }
          if (method === "POST") {
            const payload = JSON.parse(String(init?.body || "{}"));
            const res = await ctx.leaguePost(
              Object.fromEntries(parsedUrl.searchParams.entries()),
              payload,
              { viewer: actor, expectedStatus: null },
            );
            leaguePosts.push({ url: parsedUrl.toString(), payload, status: res.status, body: res.body });
            return new Response(JSON.stringify(res.body), {
              status: res.status,
              headers: { "content-type": "application/json" },
            });
          }
        }
        return new Response("{}", { status: 200, headers: { "content-type": "application/json" } });
      },
    });

    try {
      seedDomFromHtmlBody(dom.document, storeHtml);
      await loadBundledStoreModule("t5-b9-lantern-karts");
      for (let i = 0; i < 40 && leagueGets.length === 0; i++) {
        await new Promise((r) => setTimeout(r, 15));
      }
      await new Promise((r) => setTimeout(r, 20));

      const detail = dom.document.getElementById("detail");
      const boardSelect = detail.querySelector("select.lb-board-select");
      assert.ok(boardSelect, "lantern-karts must render select.lb-board-select");
      const opts = boardSelect.options.map((o) => ({ value: o.value, text: o.textContent }));
      assert.equal(opts.length, 4, `Expected 4 board options, got ${JSON.stringify(opts)}`);
      assert.deepEqual(
        opts.map((o) => o.value),
        ["main", "track:circuit-1:lap", "track:circuit-1:race", "match:elo"],
        `Board option values must never contain undefined: ${JSON.stringify(opts)}`,
      );
      for (const o of opts) {
        assert.notEqual(o.value, "undefined", `Option value must never be "undefined": ${JSON.stringify(o)}`);
        assert.ok(!o.text.includes("undefined"), `Option label must never contain "undefined": ${JSON.stringify(o)}`);
      }
      assert.match(opts[0].text, /\(ASC\)$/, `lantern-karts main must show (ASC), got ${opts[0].text}`);
      assert.match(opts[1].text, /\(ASC\)$/, `lantern-karts lap board must show (ASC), got ${opts[1].text}`);
      assert.match(opts[2].text, /\(ASC\)$/, `lantern-karts race board must show (ASC), got ${opts[2].text}`);
      assert.match(opts[3].text, /\(DESC\)$/, `lantern-karts match:elo must show (DESC), got ${opts[3].text}`);

      // Select another board and verify GET never sends boardId=undefined
      const prevGets = leagueGets.length;
      boardSelect.value = "track:circuit-1:lap";
      boardSelect.onchange?.({ target: boardSelect });
      for (let i = 0; i < 40 && leagueGets.length <= prevGets; i++) {
        await new Promise((r) => setTimeout(r, 15));
      }
      const selectedGetUrl = new URL(leagueGets[leagueGets.length - 1]);
      assert.equal(selectedGetUrl.searchParams.get("boardId"), "track:circuit-1:lap");
      for (const u of leagueGets) {
        assert.notEqual(new URL(u).searchParams.get("boardId"), "undefined");
      }

      // Switch back to main and submit ASC racing PB (42500 ms) against real src/league.mjs
      boardSelect.value = "main";
      boardSelect.onchange?.({ target: boardSelect });
      await new Promise((r) => setTimeout(r, 15));

      const form = detail.querySelector("form.lb-submit-form");
      const scoreInput = form.querySelector('input[type="number"]');
      assert.ok(form && scoreInput, "lantern-karts must render self-reported submit form");
      scoreInput.value = "42500";
      await form.onsubmit?.({ preventDefault() {} });

      assert.equal(leaguePosts.length, 1, "Expected 1 POST to /try/league/api for lantern-karts PB");
      assert.equal(leaguePosts[0].payload.op, "submit_self_reported");
      assert.equal(leaguePosts[0].payload.boardId, "main");
      assert.equal(leaguePosts[0].payload.score, 42500);
      assert.equal(leaguePosts[0].payload.sortDirection, "asc");
      assert.equal(leaguePosts[0].payload.metric, "timeMs");
      assert.equal(
        leaguePosts[0].status,
        200,
        `Real src/league.mjs must accept lantern-karts ASC PB with HTTP 200, got ${JSON.stringify(leaguePosts[0])}`,
      );
      assert.equal(leaguePosts[0].body?.format, "id.leaderboard/v1");
      assert.equal(leaguePosts[0].body?.scope, "lantern-karts");
      assert.equal(leaguePosts[0].body?.boardId, "main");

      const persisted = await ctx.leagueGet(
        { scope: "lantern-karts", boardId: "main", includeSelfReported: "1" },
        { viewer: actor, expectedStatus: 200 },
      );
      assert.ok(
        persisted.body.selfReportedRows.some((r) => r.score === 42500),
        "Submitted 42500ms PB must persist on lantern-karts main selfReportedRows",
      );
    } finally {
      dom.restore();
    }
  }

  // Case 2: chess (match_competitive) while GET /try/league/api returns HTTP 503
  {
    const leagueGets = [];
    const leaguePosts = [];
    const dom = createFakeDom({
      href: "https://id.test/try/store/?id=chess",
      fetchImpl: async (url, init = {}) => {
        const s = String(url);
        const method = String(init?.method || "GET").toUpperCase();
        if (s.includes("/try/store/api") || s.includes("./api")) {
          return new Response(
            JSON.stringify({
              actor: { id: actor.id, guest: false, name: actor.name },
              aliases: {},
              following: [],
              library: [],
              namespaces: [],
              listings: [chessListing],
            }),
            { status: 200, headers: { "content-type": "application/json" } },
          );
        }
        if (s.includes("/try/league/api")) {
          const parsedUrl = new URL(s, "https://id.test");
          if (method === "GET") {
            leagueGets.push(parsedUrl.toString());
            return new Response(JSON.stringify({ error: "Service Unavailable" }), {
              status: 503,
              headers: { "content-type": "application/json" },
            });
          }
          if (method === "POST") {
            const payload = JSON.parse(String(init?.body || "{}"));
            const res = await ctx.leaguePost(
              Object.fromEntries(parsedUrl.searchParams.entries()),
              payload,
              { viewer: actor, expectedStatus: null },
            );
            leaguePosts.push({ url: parsedUrl.toString(), payload, status: res.status, body: res.body });
            return new Response(JSON.stringify(res.body), {
              status: res.status,
              headers: { "content-type": "application/json" },
            });
          }
        }
        return new Response("{}", { status: 200, headers: { "content-type": "application/json" } });
      },
    });

    try {
      seedDomFromHtmlBody(dom.document, storeHtml);
      await loadBundledStoreModule("t5-b9-chess");
      for (let i = 0; i < 40 && leagueGets.length === 0; i++) {
        await new Promise((r) => setTimeout(r, 15));
      }
      await new Promise((r) => setTimeout(r, 20));

      const detail = dom.document.getElementById("detail");
      const boardSelect = detail.querySelector("select.lb-board-select");
      assert.ok(boardSelect, "chess must render select.lb-board-select");
      const opts = boardSelect.options.map((o) => ({ value: o.value, text: o.textContent }));
      assert.deepEqual(
        opts.map((o) => o.value),
        ["main", "match:elo", "match:wl"],
        `chess board options must match discoverApp() IDs: ${JSON.stringify(opts)}`,
      );
      for (const o of opts) {
        assert.notEqual(o.value, "undefined");
        assert.ok(!o.text.includes("undefined"));
      }

      const form = detail.querySelector("form.lb-submit-form");
      const outcomeSelect = form.querySelector("select");
      assert.ok(form && outcomeSelect, "chess must render match outcome selector");
      outcomeSelect.value = "win";
      await form.onsubmit?.({ preventDefault() {} });

      assert.equal(leaguePosts.length, 1, "chess outcome=win with empty score must submit op:record_match");
      assert.equal(leaguePosts[0].payload.op, "record_match");
      assert.equal(leaguePosts[0].payload.boardId, "main");
      assert.equal(leaguePosts[0].payload.outcome, "win");
      assert.equal(
        leaguePosts[0].status,
        200,
        `Real src/league.mjs must accept chess record_match with HTTP 200, got ${JSON.stringify(leaguePosts[0])}`,
      );
      assert.equal(leaguePosts[0].body?.format, "id.leaderboard/v1");
      assert.equal(leaguePosts[0].body?.scope, "chess");
      assert.equal(leaguePosts[0].body?.boardId, "main");
      const persistedChess = await ctx.leagueGet(
        { scope: "chess", boardId: "main", includeSelfReported: "1" },
        { viewer: actor, expectedStatus: 200 },
      );
      assert.ok(
        persistedChess.body.selfReportedRows.some((r) => r.matchStats?.wins === 1),
        `Submitted chess win must persist in selfReportedRows: ${JSON.stringify(persistedChess.body.selfReportedRows)}`,
      );
      const submitStatus = detail.querySelector(".lb-submit-status");
      assert.doesNotMatch(submitStatus?.textContent || "", /Enter a valid numeric score/);
      assert.match(submitStatus?.textContent || "", /Recorded unverified entry/);
    } finally {
      dom.restore();
    }
  }

  // Case 3: Response reconciliation with mixed string/object/invalid boards + `body.board`
  {
    let leagueGetCount = 0;
    const dom = createFakeDom({
      href: "https://id.test/try/store/?id=lantern-karts",
      fetchImpl: async (url) => {
        const s = String(url);
        if (s.includes("/try/store/api") || s.includes("./api")) {
          return new Response(
            JSON.stringify({
              actor: { id: actor.id, guest: false, name: actor.name },
              aliases: {},
              following: [],
              library: [],
              namespaces: [],
              listings: [lanternListing],
            }),
            { status: 200, headers: { "content-type": "application/json" } },
          );
        }
        if (s.includes("/try/league/api")) {
          leagueGetCount++;
          return new Response(
            JSON.stringify({
              format: "id.leaderboard/v1",
              scope: "lantern-karts",
              boardId: "track:circuit-1:lap",
              board: { boardId: "track:circuit-1:lap" },
              boards: ["main", "main", null, "INVALID BOARD!", { boardId: "track:circuit-1:lap" }],
              rows: [],
              selfReportedRows: [],
            }),
            { status: 200, headers: { "content-type": "application/json" } },
          );
        }
        return new Response("{}", { status: 200, headers: { "content-type": "application/json" } });
      },
    });

    try {
      seedDomFromHtmlBody(dom.document, storeHtml);
      await loadBundledStoreModule("t5-b9-reconcile");
      for (let i = 0; i < 40 && leagueGetCount === 0; i++) {
        await new Promise((r) => setTimeout(r, 15));
      }
      await new Promise((r) => setTimeout(r, 25));

      const detail = dom.document.getElementById("detail");
      const boardSelect = detail.querySelector("select.lb-board-select");
      const opts = boardSelect.options.map((o) => ({ value: o.value, text: o.textContent }));
      assert.deepEqual(
        opts.map((o) => o.value),
        ["main", "track:circuit-1:lap"],
        `Reconciled boards must deduplicate & discard invalid entries: ${JSON.stringify(opts)}`,
      );
      assert.match(opts[1].text, /\(ASC\)$/, `Partial object board must be enriched with ASC: ${opts[1].text}`);
      assert.equal(boardSelect.value, "track:circuit-1:lap");
    } finally {
      dom.restore();
    }
  }
});

// ===========================================================================
// T5-R4-A1 [MEDIUM-HIGH] — Self-Certifying appId sourceAppId Truncation Parity
// ===========================================================================

test("T5-R4-A1 — Self-certifying ${systemId}/sha256-${romSha} and ${systemId}-sha256-${romSha} pass direct verifyVmRun and HTTP/DO routeRuns on superchip, lowres-nx, and makecode-arcade while mismatched sourceAppId fails closed (oracle: M6 Phase 2 T5-R4-A1 self-certifying appId sourceAppId truncation parity)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", [
    "createRecordedAdapter",
    "encodeVmReplayToRunFrames",
  ]);
  const verifier = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const { verifyPeerReceipt } = await loadContractModule("player/club/score-proof.mjs", ["verifyPeerReceipt"]);
  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(401);
  const keyInfo = await ctx.env.runKey();

  const cases = [
    { systemId: "superchip", fixture: "chip8/beacon-schip.sc8" },
    { systemId: "lowres-nx", fixture: "lowres-nx/starbox.nx" },
    { systemId: "makecode-arcade", fixture: "makecode-arcade/sprite_dash.mkcd" },
  ];

  for (let i = 0; i < cases.length; i++) {
    const { systemId, fixture } = cases[i];
    const rom = loadFixtureBytes(fixture);
    const romSha = sha256Hex(rom);
    const raw = await createSystemAdapter(systemId);
    const wrapped = replay.createRecordedAdapter(raw, {
      systemId,
      profileId: raw.describe().profileId,
      cartridgeSha256: romSha,
      keyframeInterval: 1,
    });
    let recording;
    try {
      assert.equal((await wrapped.load(rom)).ok, true, `${systemId} fixture must load`);
      wrapped.runFrame();
      wrapped.runFrame();
      recording = wrapped.getReplayRecording();
    } finally {
      wrapped.dispose?.();
    }

    // 1. Slash self-certifying form (${systemId}/sha256-${romSha}) -> truncated to 80 chars in header.appId, full in sourceAppId
    const slashSelfId = `${systemId}/sha256-${romSha}`;
    assert.ok(slashSelfId.length > 80, `${systemId} self-certifying ID must exceed 80 chars (got ${slashSelfId.length})`);
    const encSlash = replay.encodeVmReplayToRunFrames(recording, {
      appId: slashSelfId,
      modeRoot: "system",
      boardId: "main",
      runId: `r5_t5_r4_a1_slash_${i}_${romSha.slice(0, 8)}`,
      participants: [{ seat: 1, playerId: actor.id }],
      consent: { privateArchive: true, publicGraph: true },
    });
    assert.equal(encSlash.header.appId.length, 80, `${systemId} header.appId must be 80-char sanitized prefix`);
    assert.equal(encSlash.header.settings.sourceAppId, slashSelfId);

    // Direct verifyVmRun with untrustedRomSource: true MUST succeed with valid Ed25519 receipt
    const directRes = await verifier.verifyVmRun({
      env: ctx.env,
      header: encSlash.header,
      frames: encSlash.frames,
      romBytes: rom,
      untrustedRomSource: true,
      owner: actor.id,
    });
    assert.equal(directRes.ok, true, `${systemId} direct verifyVmRun failed: ${JSON.stringify(directRes)}`);
    assert.equal(directRes.receipt?.format, "id.run.receipt/v1");
    assert.equal(
      await verifyPeerReceipt(directRes.receipt, keyInfo.publicKey, liveSessionApi.canonicalRunJson),
      true,
      `${systemId} direct receipt signature must verify`,
    );

    // Full HTTP/DO routeRuns (/try/runs/start -> /frames -> /verify with romBase64) MUST succeed (HTTP 200)
    const startRes = await ctx.runsPost("start", { header: encSlash.header }, { viewer: actor, expectedStatus: null });
    assert.equal(startRes.status, 200, `${systemId} /start failed: ${JSON.stringify(startRes.body)}`);
    const framesRes = await ctx.runsPost(
      `${encSlash.header.runId}/frames`,
      { frames: encSlash.frames },
      { viewer: actor, expectedStatus: null },
    );
    assert.equal(framesRes.status, 200, `${systemId} /frames failed: ${JSON.stringify(framesRes.body)}`);
    const verifyRes = await ctx.runsPost(
      `${encSlash.header.runId}/verify`,
      { romBase64: Buffer.from(rom).toString("base64"), boardId: "main" },
      { viewer: actor, expectedStatus: null },
    );
    assert.equal(verifyRes.status, 200, `${systemId} HTTP /verify failed: ${JSON.stringify(verifyRes.body)}`);
    assert.equal(verifyRes.body?.ok, true);
    assert.equal(verifyRes.body?.verified, true);
    assert.equal(verifyRes.body?.receipt?.format, "id.run.receipt/v1");
    assert.equal(
      await verifyPeerReceipt(verifyRes.body.receipt, keyInfo.publicKey, liveSessionApi.canonicalRunJson),
      true,
      `${systemId} HTTP receipt signature must verify`,
    );

    // 2. Hyphen self-certifying form (${systemId}-sha256-${romSha}) -> also truncated to 80 chars, MUST succeed
    const hyphenSelfId = `${systemId}-sha256-${romSha}`;
    const encHyphen = replay.encodeVmReplayToRunFrames(recording, {
      appId: hyphenSelfId,
      modeRoot: "system",
      boardId: "main",
      runId: `r5_t5_r4_a1_hyph_${i}_${romSha.slice(0, 8)}`,
      participants: [{ seat: 1, playerId: actor.id }],
    });
    assert.equal(encHyphen.header.appId.length, 80);
    assert.equal(encHyphen.header.settings.sourceAppId, hyphenSelfId);
    const hyphenRes = await verifier.verifyVmRun({
      env: ctx.env,
      header: encHyphen.header,
      frames: encHyphen.frames,
      romBytes: rom,
      untrustedRomSource: true,
      owner: actor.id,
    });
    assert.equal(hyphenRes.ok, true, `${systemId} hyphen self-certifying verifyVmRun failed: ${JSON.stringify(hyphenRes)}`);

    // 3. Negative security checks: wrong digest in sourceAppId & mismatched appId MUST fail closed with rom_untrusted
    const wrongSha = (romSha[0] === "0" ? "1" : "0") + romSha.slice(1);
    const encWrongDigest = replay.encodeVmReplayToRunFrames(recording, {
      appId: `${systemId}/sha256-${wrongSha}`,
      modeRoot: "system",
      boardId: "main",
      runId: `r5_t5_r4_a1_bad1_${i}_${romSha.slice(0, 8)}`,
      participants: [{ seat: 1, playerId: actor.id }],
    });
    const badDigestRes = await verifier.verifyVmRun({
      env: ctx.env,
      header: encWrongDigest.header,
      frames: encWrongDigest.frames,
      romBytes: rom,
      untrustedRomSource: true,
      owner: actor.id,
    });
    assert.equal(badDigestRes.ok, false, `${systemId} wrong-digest sourceAppId must fail closed`);
    assert.equal(badDigestRes.status, "rom_untrusted");
    assert.equal(badDigestRes.receipt, null);

    // HTTP negative check: mismatched appId with valid sourceAppId MUST return 422 rom_untrusted
    const spoofHeader = {
      ...encSlash.header,
      runId: `r5_t5_r4_a1_bad2_${i}_${romSha.slice(0, 8)}`,
      appId: `${systemId}-unregistered-spoof`,
    };
    const badStart = await ctx.runsPost("start", { header: spoofHeader }, { viewer: actor, expectedStatus: null });
    assert.equal(badStart.status, 200);
    const badFrames = await ctx.runsPost(
      `${spoofHeader.runId}/frames`,
      { frames: encSlash.frames },
      { viewer: actor, expectedStatus: null },
    );
    assert.equal(badFrames.status, 200);
    const badVerify = await ctx.runsPost(
      `${spoofHeader.runId}/verify`,
      { romBase64: Buffer.from(rom).toString("base64"), boardId: "main" },
      { viewer: actor, expectedStatus: null },
    );
    assert.equal(badVerify.status, 422, `${systemId} mismatched appId must fail closed with 422: ${JSON.stringify(badVerify.body)}`);
    assert.equal(badVerify.body?.status, "rom_untrusted");
    assert.equal(badVerify.body?.receipt ?? null, null);
  }
});

// ===========================================================================
// T5-R4-A2 [MEDIUM] — catalog.py _validate_safe_rel_path Hardening Parity
// ===========================================================================

test("T5-R4-A2 — catalog.py _validate_safe_rel_path and validate_vendored_cartridges_index reject whitespace-padded, percent-encoded traversal/separators/NUL, Windows drive prefixes, and padded ext while accepting live vendored-cartridges.json (oracle: M6 Phase 2 T5-R4-A2 catalog.py path-hardening parity with vendor_sync.py)", () => {
  const pyRes = runPythonInline(`
import importlib.util, json
from pathlib import Path

repo = Path.cwd()
spec = importlib.util.spec_from_file_location("id_catalog", repo / "pkgs/id-explorer/catalog.py")
cat = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cat)

hostile_paths = [
    "",
    "   ",
    " foo/bar.p8",
    "foo/bar.p8 ",
    " foo/bar.p8 ",
    "foo/ bar.p8",
    "foo /bar.p8",
    "/etc/passwd",
    "a\\\\b.p8",
    "./a.p8",
    "../a.p8",
    "a/../b.p8",
    "%2e%2e/secret.p8",
    "%252e%252e/secret.p8",
    "a/%2e/b.p8",
    "a%2fb.p8",
    "a%5cb.p8",
    "a%00b.p8",
    "%20a.p8",
    "a.p8%20",
    "C:evil.p8",
    "c:evil/demo.p8",
    "dir/C:evil/demo.p8",
    "%43%3aevil.p8",
    "a\\x00b.p8",
    "a\\x7fb.p8",
]

for bad in hostile_paths:
    try:
        cat._validate_safe_rel_path(bad, "test.path")
    except ValueError:
        pass
    else:
        raise AssertionError(f"_validate_safe_rel_path unexpectedly accepted {bad!r}")

sha40 = "a" * 40
sha64 = "b" * 64
base_doc = {
    "schema": cat.VENDORED_CARTRIDGES_SCHEMA,
    "vendorOrg": "developing-today-vendored",
    "sourceCount": 1,
    "cartridgeSourceCount": 1,
    "vmCount": 1,
    "totalCartridges": 1,
    "countsBySystem": {"pico8": 1},
    "cartridges": [
        {
            "cartridgeId": "pico8/demo",
            "systemId": "pico8",
            "title": "Demo",
            "author": "Author",
            "spdx": "MIT",
            "licenseFile": "LICENSE",
            "licenseState": "verified",
            "upstreamRevision": sha40,
            "upstreamUrl": f"https://github.com/org/repo/blob/{sha40}/demo.p8",
            "vendorRevision": sha40,
            "vendorUrl": f"https://github.com/developing-today-vendored/repo/blob/{sha40}/demo.p8",
            "mirrored": True,
            "sourceId": "pico8-demo",
            "sha256": sha64,
            "relPath": "carts/demo.p8",
            "ext": ".p8",
        }
    ],
}

# Valid baseline passes
cat.validate_vendored_cartridges_index(base_doc)

# Hostile index cases must all raise ValueError
hostile_mutations = [
    ("licenseFile_encoded_ws", {"licenseFile": " %2e%2e/LICENSE "}),
    ("relPath_encoded_drive_ws", {"relPath": "%2e%2e/C:evil/ demo.p8 ", "ext": ".p8 "}),
    ("relPath_double_encoded", {"relPath": "%252e%252e/demo.p8"}),
    ("relPath_drive", {"relPath": "C:evil/demo.p8"}),
    ("ext_trailing_ws", {"ext": ".p8 "}),
    ("ext_leading_ws", {"ext": " .p8"}),
]
for label, patch in hostile_mutations:
    mutated = json.loads(json.dumps(base_doc))
    mutated["cartridges"][0].update(patch)
    try:
        cat.validate_vendored_cartridges_index(mutated)
    except ValueError:
        pass
    else:
        raise AssertionError(f"validate_vendored_cartridges_index unexpectedly accepted {label}: {patch!r}")

# Real checked-in vendored-cartridges.json (1,381 carts across 25 VMs) must still validate cleanly
real_doc = json.loads((repo / "pkgs/id-explorer/src/vendored-cartridges.json").read_text(encoding="utf-8"))
cat.validate_vendored_cartridges_index(real_doc)
print(json.dumps({"ok": True, "rejectedPaths": len(hostile_paths), "rejectedIndexCases": len(hostile_mutations), "totalCartridges": real_doc["totalCartridges"], "vmCount": real_doc["vmCount"]}))
`);
  assert.equal(pyRes.status, 0, `T5-R4-A2 python check failed: ${pyRes.stderr}\n${pyRes.stdout}`);
  const summary = JSON.parse(pyRes.stdout.trim());
  assert.equal(summary.ok, true);
  assert.equal(summary.vmCount, 25);
  assert.ok(summary.totalCartridges >= 1381, `Expected >= 1381 vendored cartridges, got ${summary.totalCartridges}`);
});

// ===========================================================================
// T5-B10 [HIGH] — End-to-End Cartridge Replay Scope Split-Brain (<sys>/<slug>)
// ===========================================================================

test("T5-B10 — Real system/system.mjs (zzt/beacon-hall) plus vendored chip8/down8 and zmachine/beacon-z3 submit verified replays that appear immediately across /try/league/api, /try/runs, verifyRunOwnershipForSubmission, publicReplayCounts, and Super fetchCabinetScores while mismatched/tampered sourceAppId stays fail-closed (oracle: M6 Phase 2 T5-B10 canonical slash cartridge scope parity across system/runs/league/cabinet)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", [
    "createRecordedAdapter",
    "encodeVmReplayToRunFrames",
  ]);
  const watch = await loadContractModule("platforms/vm-watch.mjs", ["findWatchDescriptor"]);
  const { publicReplayCounts } = await loadContractModule("src/runs.mjs", ["publicReplayCounts"]);
  const { invalidateLeagueCache } = await loadContractModule("src/league.mjs", ["invalidateLeagueCache"]);
  const cabinet = await loadContractModule("super/cabinet.mjs", ["fetchCabinetScores"]);
  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(410);
  const attacker = ctx.makeLeagueActor(411);

  const zztManifest = await readExplorerFile("platforms/fixtures/zzt/manifest.json");
  const zztCore = await readExplorerBytes("platforms/fixtures/zzt/core/zzt_core.wasm");
  const zztRom = loadFixtureBytes("zzt/beacon_hall.zzt");
  const systemHtml = await readExplorerFile("system/index.html");

  const makeWiredFetch = (viewerActor) => async (url, init = {}) => {
    const u = new URL(String(url), ctx.origin);
    const method = String(init?.method || "GET").toUpperCase();
    if (u.pathname.endsWith("zzt/manifest.json")) {
      return new Response(zztManifest, { status: 200, headers: { "content-type": "application/json" } });
    }
    if (u.pathname.endsWith("zzt_core.wasm")) {
      return new Response(zztCore, { status: 200, headers: { "content-type": "application/wasm" } });
    }
    if (u.pathname.endsWith("beacon_hall.zzt")) {
      return new Response(zztRom, { status: 200, headers: { "content-type": "application/octet-stream" } });
    }
    if (u.pathname === "/try/league/api") {
      if (method === "POST") {
        const body = init.body ? JSON.parse(init.body) : {};
        const r = await ctx.leaguePost(u.search, body, { viewer: viewerActor, expectedStatus: null });
        return new Response(JSON.stringify(r.body), { status: r.status, headers: { "content-type": "application/json" } });
      }
      const r = await ctx.leagueGet(u.search, { viewer: viewerActor, expectedStatus: null });
      return new Response(JSON.stringify(r.body), { status: r.status, headers: { "content-type": "application/json" } });
    }
    if (u.pathname === "/try/runs" || u.pathname.startsWith("/try/runs/")) {
      if (method === "POST") {
        const sub = u.pathname.slice("/try/runs/".length);
        const body = init.body ? JSON.parse(init.body) : {};
        const r = await ctx.runsPost(sub, body, { viewer: viewerActor, expectedStatus: null });
        return new Response(JSON.stringify(r.body), { status: r.status, headers: { "content-type": "application/json" } });
      }
      const r = await ctx.runsGet(u.search, { viewer: viewerActor, expectedStatus: null });
      return new Response(JSON.stringify(r.body), { status: r.status, headers: { "content-type": "application/json" } });
    }
    return new Response("{}", { status: 404, headers: { "content-type": "application/json" } });
  };

  // Part 1: Boot real system/system.mjs DOM for zzt/beacon-hall wired to real src/runs.mjs & src/league.mjs
  const wiredFetch = makeWiredFetch(actor);
  let verifiedZztRunId = null;
  const dom = createFakeDom({
    href: "https://id.test/try/system/zzt/",
    fetchImpl: async (url, init) => {
      const s = String(url);
      if (s.includes("/try/runs/start") && init?.body) {
        const parsed = JSON.parse(init.body);
        verifiedZztRunId = parsed?.header?.runId ?? null;
      }
      return wiredFetch(url, init);
    },
  });

  try {
    seedDomFromHtmlBody(dom.document, systemHtml);
    await import(pathToFileURL(resolve(ID_EXPLORER_ROOT, "system/system.mjs")).href + "?t5_b10=" + Date.now());
    for (let i = 0; i < 60 && !dom.document.getElementById("console-status")?.textContent.includes("Beacon Hall"); i++) {
      await new Promise((r) => setTimeout(r, 20));
    }
    assert.match(
      dom.document.getElementById("console-status")?.textContent || "",
      /Beacon Hall/i,
      "system/system.mjs must boot zzt/beacon-hall fixture",
    );

    const lbPanel = dom.document.getElementById("leaderboard-panel");
    lbPanel.open = true;
    lbPanel.dispatchEvent({ type: "toggle" });
    await new Promise((r) => setTimeout(r, 40));

    // Click real "Submit Verified Replay" button
    dom.document.getElementById("btn-submit-replay").dispatchEvent({ type: "click" });
    for (
      let i = 0;
      i < 80 && !/Replay verified/i.test(dom.document.getElementById("console-status")?.textContent || "");
      i++
    ) {
      await new Promise((r) => setTimeout(r, 25));
    }
    assert.match(
      dom.document.getElementById("console-status")?.textContent || "",
      /Replay verified/i,
      `Expected Replay verified status, got: ${dom.document.getElementById("console-status")?.textContent}`,
    );
    assert.ok(verifiedZztRunId, "Submit Verified Replay must have uploaded a runId");

    // Wait for automatic refreshLeaderboardDrawer() to finish rendering verified row
    for (
      let i = 0;
      i < 60 && /No verified scores on this board yet/i.test(dom.document.getElementById("leaderboard-mount")?.textContent || "");
      i++
    ) {
      await new Promise((r) => setTimeout(r, 25));
    }
    const lbText = dom.document.getElementById("leaderboard-mount")?.textContent || "";
    assert.ok(
      !/No verified scores on this board yet/i.test(lbText),
      `#leaderboard-mount must immediately display verified zzt/beacon-hall run (got: ${lbText})`,
    );

    // Also submit self-reported PB from the same drawer -> must land on same zzt/beacon-hall scope (no split-brain)
    dom.document.getElementById("pb-board-id").value = "main";
    dom.document.getElementById("pb-metric").value = "points";
    dom.document.getElementById("pb-value").value = "777";
    dom.document.getElementById("btn-submit-self-reported").dispatchEvent({ type: "click" });
    await new Promise((r) => setTimeout(r, 80));
  } finally {
    dom.restore();
  }

  // Assert unified zzt/beacon-hall scope across league, runs, verifyRunOwnershipForSubmission, publicReplayCounts, and Super cabinet
  invalidateLeagueCache(ctx.leagueStorage);
  const zztLeague = await ctx.leagueGet({ scope: "zzt/beacon-hall", includeSelfReported: "1" }, { viewer: actor });
  assert.equal(zztLeague.body.rows.length, 1, `zzt/beacon-hall must have 1 verified row: ${JSON.stringify(zztLeague.body)}`);
  assert.equal(zztLeague.body.selfReportedRows.length, 1, "zzt/beacon-hall must have 1 opt-in self-reported row on same scope");
  const zztBoardIds = (zztLeague.body.boards || []).map((b) => b.boardId);
  assert.ok(
    zztBoardIds.includes("main") && zztBoardIds.includes("level:boards") && zztBoardIds.includes("any_percent"),
    `zzt/beacon-hall must retain full ZZT board templates (got ${JSON.stringify(zztBoardIds)})`,
  );

  // verifyRunOwnershipForSubmission must accept player's own verified zzt/beacon-hall runId (NOT HTTP 403)
  const ownRunSubmit = await ctx.leaguePost(
    { scope: "zzt/beacon-hall" },
    { op: "submit_self_reported", boardId: "main", score: 10, metric: "points", runId: verifiedZztRunId },
    { viewer: actor, expectedStatus: null },
  );
  assert.equal(
    ownRunSubmit.status,
    200,
    `verifyRunOwnershipForSubmission must accept verified slash-cartridge runId (got HTTP ${ownRunSubmit.status}: ${JSON.stringify(ownRunSubmit.body)})`,
  );

  // GET /try/runs?appId=zzt/beacon-hall & mine=1
  const zztRuns = await ctx.runsGet(`?appId=${encodeURIComponent("zzt/beacon-hall")}`);
  assert.equal(zztRuns.body.items.length, 1);
  assert.equal(zztRuns.body.items[0].sourceAppId, "zzt/beacon-hall");
  const zztMine = await ctx.runsGet(`?appId=${encodeURIComponent("zzt/beacon-hall")}&mine=1`, { viewer: actor });
  assert.equal(zztMine.body.items.length, 1);
  assert.equal(zztMine.body.items[0].sourceAppId, "zzt/beacon-hall");

  // Super fetchCabinetScores({ id: "zzt/beacon-hall" })
  const zztCab = await cabinet.fetchCabinetScores(
    { id: "zzt/beacon-hall" },
    { fetchImpl: wiredFetch, owner: actor.id },
  );
  assert.equal(zztCab.scores.length, 1, `Super cabinet scores must be 1: ${JSON.stringify(zztCab)}`);
  assert.equal(zztCab.replays.length, 1, `Super cabinet replays must be 1: ${JSON.stringify(zztCab)}`);
  assert.equal(zztCab.personal.length, 1, `Super cabinet personal plays must be 1: ${JSON.stringify(zztCab)}`);

  // Part 2: Submit real vendored chip8/down8 AND zmachine/beacon-z3 via encodeVmReplayToRunFrames -> routeRuns -> league -> cabinet
  const cartRuns = [
    {
      scope: "chip8/down8",
      systemId: "chip8",
      rom: new Uint8Array(readFileSync(resolve(REPO_ROOT, "pkgs/id/apps/chip8/cartridges/roms/down8.ch8"))),
      expectedBoards: ["main"],
    },
    {
      scope: "zmachine/beacon-z3",
      systemId: "zmachine",
      rom: loadFixtureBytes("zmachine/beacon.z3"),
      expectedBoards: ["main", "min-moves", "completion"],
    },
  ];

  for (let i = 0; i < cartRuns.length; i++) {
    const { scope, systemId, rom, expectedBoards } = cartRuns[i];
    const romSha = sha256Hex(rom);
    const desc = watch.findWatchDescriptor({ systemId, cartridgeSha256: romSha, cartridgeId: scope });
    const raw = await createSystemAdapter(systemId);
    const wrapped = replay.createRecordedAdapter(raw, {
      systemId,
      profileId: raw.describe().profileId,
      cartridgeId: scope,
      cartridgeSha256: romSha,
      watchDescriptor: desc,
      keyframeInterval: 1,
    });
    let encoded;
    try {
      assert.equal((await wrapped.load(rom)).ok, true, `${scope} ROM must load`);
      wrapped.runFrame();
      wrapped.runFrame();
      encoded = replay.encodeVmReplayToRunFrames(wrapped.getReplayRecording(), {
        appId: scope,
        modeRoot: "system",
        boardId: "main",
        runId: `r5_t5_b10_cart_${i}_${romSha.slice(0, 8)}`,
        participants: [{ seat: 1, playerId: actor.id }],
        consent: { privateArchive: true, publicGraph: true },
      });
    } finally {
      wrapped.dispose?.();
    }
    assert.equal(encoded.header.appId, scope.replace("/", "-"));
    assert.equal(encoded.header.settings.sourceAppId, scope);

    const sRes = await ctx.runsPost("start", { header: encoded.header }, { viewer: actor, expectedStatus: null });
    assert.equal(sRes.status, 200, `${scope} /start failed: ${JSON.stringify(sRes.body)}`);
    const fRes = await ctx.runsPost(`${encoded.header.runId}/frames`, { frames: encoded.frames }, { viewer: actor, expectedStatus: null });
    assert.equal(fRes.status, 200, `${scope} /frames failed: ${JSON.stringify(fRes.body)}`);
    const vRes = await ctx.runsPost(
      `${encoded.header.runId}/verify`,
      { romBase64: Buffer.from(rom).toString("base64"), boardId: "main" },
      { viewer: actor, expectedStatus: null },
    );
    assert.equal(vRes.status, 200, `${scope} /verify failed: ${JSON.stringify(vRes.body)}`);
    assert.equal(vRes.body?.verified, true);

    invalidateLeagueCache(ctx.leagueStorage);
    const lb = await ctx.leagueGet({ scope }, { viewer: actor });
    assert.equal(lb.body.rows.length, 1, `${scope} league must return 1 verified row: ${JSON.stringify(lb.body)}`);
    const boardIds = (lb.body.boards || []).map((b) => b.boardId);
    for (const eb of expectedBoards) {
      assert.ok(boardIds.includes(eb), `${scope} must include board '${eb}' (got ${JSON.stringify(boardIds)})`);
    }

    const runsList = await ctx.runsGet(`?appId=${encodeURIComponent(scope)}`);
    assert.equal(runsList.body.items.length, 1, `${scope} GET /try/runs must return 1 item`);
    assert.equal(runsList.body.items[0].sourceAppId, scope);

    const ownSub = await ctx.leaguePost(
      { scope },
      { op: "submit_self_reported", boardId: "main", score: 0, metric: "points", runId: encoded.header.runId },
      { viewer: actor, expectedStatus: null },
    );
    assert.equal(ownSub.status, 200, `${scope} verifyRunOwnershipForSubmission must succeed`);

    const cab = await cabinet.fetchCabinetScores({ id: scope }, { fetchImpl: wiredFetch, owner: actor.id });
    assert.equal(cab.scores.length, 1, `${scope} Super cabinet scores must be 1`);
    assert.equal(cab.replays.length, 1, `${scope} Super cabinet replays must be 1`);
  }

  // publicReplayCounts must credit all 3 canonical slash scopes
  const counts = await publicReplayCounts(ctx.d1);
  assert.equal(counts.get("zzt/beacon-hall"), 1);
  assert.equal(counts.get("chip8/down8"), 1);
  assert.equal(counts.get("zmachine/beacon-z3"), 1);

  // Part 3: Negative security checks — verified hyphen run with NO sourceAppId or D1-tampered sourceAppId CANNOT leak into zzt/beacon-hall
  const zztSha = sha256Hex(zztRom);
  const rawAttacker = await createSystemAdapter("zzt");
  const wrapAttacker = replay.createRecordedAdapter(rawAttacker, {
    systemId: "zzt",
    profileId: rawAttacker.describe().profileId,
    cartridgeId: "zzt-beacon-hall",
    cartridgeSha256: zztSha,
    watchDescriptor: watch.findWatchDescriptor({ systemId: "zzt", cartridgeSha256: zztSha }),
    keyframeInterval: 1,
  });
  let encHyphenOnly;
  try {
    assert.equal((await wrapAttacker.load(zztRom)).ok, true);
    wrapAttacker.runFrame();
    wrapAttacker.setInput({ dir: "right" });
    wrapAttacker.runFrame();
    encHyphenOnly = replay.encodeVmReplayToRunFrames(wrapAttacker.getReplayRecording(), {
      appId: "zzt-beacon-hall", // no slash -> sourceAppId is absent!
      modeRoot: "system",
      boardId: "main",
      runId: "r5_t5_b10_no_src_001",
      participants: [{ seat: 1, playerId: attacker.id }],
      consent: { privateArchive: true, publicGraph: true },
    });
  } finally {
    wrapAttacker.dispose?.();
  }
  assert.equal(encHyphenOnly.header.appId, "zzt-beacon-hall");
  assert.equal(encHyphenOnly.header.settings.sourceAppId ?? null, null);

  await ctx.runsPost("start", { header: encHyphenOnly.header }, { viewer: attacker });
  await ctx.runsPost(`${encHyphenOnly.header.runId}/frames`, { frames: encHyphenOnly.frames }, { viewer: attacker });
  const attVer = await ctx.runsPost(
    `${encHyphenOnly.header.runId}/verify`,
    { romBase64: Buffer.from(zztRom).toString("base64"), boardId: "main" },
    { viewer: attacker, expectedStatus: null },
  );
  assert.equal(attVer.status, 200);
  assert.equal(attVer.body?.verified, true);

  // 3a. Without sourceAppId, attacker's hyphen run MUST NOT leak into zzt/beacon-hall
  invalidateLeagueCache(ctx.leagueStorage);
  const lbNoLeak = await ctx.leagueGet({ scope: "zzt/beacon-hall" }, { viewer: actor });
  assert.equal(lbNoLeak.body.rows.length, 1, "Hyphen run without sourceAppId must NOT leak into zzt/beacon-hall");
  assert.equal(lbNoLeak.body.rows[0].playerId, actor.id);
  const runsNoLeak = await ctx.runsGet(`?appId=${encodeURIComponent("zzt/beacon-hall")}`);
  assert.equal(runsNoLeak.body.items.length, 1, "GET /try/runs?appId=zzt/beacon-hall must NOT leak hyphen-only run");
  const attOwnReject = await ctx.leaguePost(
    { scope: "zzt/beacon-hall" },
    { op: "submit_self_reported", boardId: "main", score: 10, metric: "points", runId: encHyphenOnly.header.runId },
    { viewer: attacker, expectedStatus: null },
  );
  assert.equal(attOwnReject.status, 403, "verifyRunOwnershipForSubmission must reject run lacking matching sourceAppId");
  const countsNoLeak = await publicReplayCounts(ctx.d1);
  assert.equal(countsNoLeak.get("zzt/beacon-hall"), 1);
  assert.equal(countsNoLeak.get("zzt-beacon-hall"), 1);

  // 3b. Even if D1 header_json is tampered directly to inject sourceAppId="zzt/beacon-hall" without matching settings_hash, MUST STILL fail closed!
  const rowInD1 = ctx.d1.db.prepare("SELECT header_json FROM runs_public WHERE run_id = ?").get(encHyphenOnly.header.runId);
  const tamperedHeader = JSON.parse(rowInD1.header_json);
  tamperedHeader.settings = { ...tamperedHeader.settings, sourceAppId: "zzt/beacon-hall" };
  ctx.d1.db.prepare("UPDATE runs_public SET header_json = ? WHERE run_id = ?").run(
    JSON.stringify(tamperedHeader),
    encHyphenOnly.header.runId,
  );

  invalidateLeagueCache(ctx.leagueStorage);
  const lbTamperNoLeak = await ctx.leagueGet({ scope: "zzt/beacon-hall" }, { viewer: actor });
  assert.equal(
    lbTamperNoLeak.body.rows.length,
    1,
    "D1-tampered sourceAppId violating settings_hash must NOT leak into zzt/beacon-hall",
  );
  const runsTamperNoLeak = await ctx.runsGet(`?appId=${encodeURIComponent("zzt/beacon-hall")}`);
  assert.equal(
    runsTamperNoLeak.body.items.length,
    1,
    "D1-tampered sourceAppId violating settings_hash must NOT leak into GET /try/runs",
  );
  const tamperOwnReject = await ctx.leaguePost(
    { scope: "zzt/beacon-hall" },
    { op: "submit_self_reported", boardId: "main", score: 10, metric: "points", runId: encHyphenOnly.header.runId },
    { viewer: attacker, expectedStatus: null },
  );
  assert.equal(
    tamperOwnReject.status,
    403,
    "verifyRunOwnershipForSubmission must reject D1-tampered sourceAppId violating settings_hash",
  );
  const countsTamper = await publicReplayCounts(ctx.d1);
  assert.equal(
    countsTamper.get("zzt/beacon-hall"),
    1,
    "publicReplayCounts must NOT credit D1-tampered sourceAppId violating settings_hash",
  );
});

// ===========================================================================
// T5-B11 [HIGH] — Player Club Verified <systemId>/<slug> Cartridge Receipt Verification & 64-Char Slug Support
// ===========================================================================

test("T5-B11 — Player Club (player/club/app-services.mjs) verifies Ed25519-signed <systemId>/<slug> VM receipts via signed sourceAppId, supports 64-char vendored cartridge slugs, and rejects unsigned/wrong-scope receipts (oracle: M6 Phase 2 Round 5 T5-B11 Player Club cartridge receipt verification)", async (t) => {
  const { createAppServices } = await loadContractModule("player/club/app-services.mjs", ["createAppServices"]);
  const { evidenceResponse } = await loadContractModule("src/run-evidence.mjs", ["evidenceResponse"]);
  const { invalidateLeagueCache } = await loadContractModule("src/league.mjs", ["invalidateLeagueCache"]);
  const { verifyVmRun } = await loadContractModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const replay = await loadContractModule("platforms/vm-replay.mjs", [
    "createRecordedAdapter",
    "encodeVmReplayToRunFrames",
  ]);
  const watch = await loadContractModule("platforms/vm-watch.mjs", ["findWatchDescriptor"]);

  const origin = "https://id.test";
  const ctx = createLeaderboardRunsEnv(t, { origin });
  const actor = ctx.makeLeagueActor(811);
  const attacker = ctx.makeLeagueActor(812);

  // Submit real verified replays for zzt/beacon-hall, zmachine/beacon-z3, and real vendored chip8/down8
  const cartCases = [
    {
      scope: "zzt/beacon-hall",
      systemId: "zzt",
      rom: loadFixtureBytes("zzt/beacon_hall.zzt"),
    },
    {
      scope: "zmachine/beacon-z3",
      systemId: "zmachine",
      rom: loadFixtureBytes("zmachine/beacon.z3"),
    },
    {
      scope: "chip8/down8",
      systemId: "chip8",
      rom: new Uint8Array(readFileSync(resolve(REPO_ROOT, "pkgs/id/apps/chip8/cartridges/roms/down8.ch8"))),
    },
  ];

  const verifiedReceipts = new Map();
  for (let i = 0; i < cartCases.length; i++) {
    const { scope, systemId, rom } = cartCases[i];
    const romSha = sha256Hex(rom);
    const desc = watch.findWatchDescriptor({ systemId, cartridgeSha256: romSha, cartridgeId: scope });
    const raw = await createSystemAdapter(systemId);
    const wrapped = replay.createRecordedAdapter(raw, {
      systemId,
      profileId: raw.describe().profileId,
      cartridgeId: scope,
      cartridgeSha256: romSha,
      watchDescriptor: desc,
      keyframeInterval: 1,
    });
    let encoded;
    try {
      assert.equal((await wrapped.load(rom)).ok, true, `${scope} ROM must load`);
      wrapped.runFrame();
      wrapped.runFrame();
      encoded = replay.encodeVmReplayToRunFrames(wrapped.getReplayRecording(), {
        appId: scope,
        modeRoot: "system",
        boardId: "main",
        runId: `r5_t5_b11_ok_${i}_${romSha.slice(0, 8)}`,
        participants: [{ seat: 1, playerId: actor.id }],
        consent: { privateArchive: true, publicGraph: true },
      });
    } finally {
      wrapped.dispose?.();
    }
    const sRes = await ctx.runsPost("start", { header: encoded.header }, { viewer: actor, expectedStatus: null });
    assert.equal(sRes.status, 200, `${scope} /start failed: ${JSON.stringify(sRes.body)}`);
    const fRes = await ctx.runsPost(`${encoded.header.runId}/frames`, { frames: encoded.frames }, { viewer: actor, expectedStatus: null });
    assert.equal(fRes.status, 200, `${scope} /frames failed: ${JSON.stringify(fRes.body)}`);
    const vRes = await ctx.runsPost(
      `${encoded.header.runId}/verify`,
      { romBase64: Buffer.from(rom).toString("base64"), boardId: "main" },
      { viewer: actor, expectedStatus: null },
    );
    assert.equal(vRes.status, 200, `${scope} /verify failed: ${JSON.stringify(vRes.body)}`);
    assert.equal(vRes.body?.verified, true);
    assert.equal(vRes.body?.receipt?.appId, scope.replace("/", "-"));
    assert.equal(
      vRes.body?.receipt?.sourceAppId,
      scope,
      `Signed receipt for ${scope} must cryptographically commit sourceAppId`,
    );
    verifiedReceipts.set(scope, { runId: encoded.header.runId, receipt: vRes.body.receipt });
  }

  // Also submit a legitimately signed flat-ID run for "zzt-beacon-hall" (NO sourceAppId)
  const zztRom = cartCases[0].rom;
  const zztSha = sha256Hex(zztRom);
  const rawFlat = await createSystemAdapter("zzt");
  const wrapFlat = replay.createRecordedAdapter(rawFlat, {
    systemId: "zzt",
    profileId: rawFlat.describe().profileId,
    cartridgeId: "zzt-beacon-hall",
    cartridgeSha256: zztSha,
    watchDescriptor: watch.findWatchDescriptor({ systemId: "zzt", cartridgeSha256: zztSha }),
    keyframeInterval: 1,
  });
  let encFlat;
  try {
    assert.equal((await wrapFlat.load(zztRom)).ok, true);
    wrapFlat.runFrame();
    wrapFlat.runFrame();
    encFlat = replay.encodeVmReplayToRunFrames(wrapFlat.getReplayRecording(), {
      appId: "zzt-beacon-hall",
      modeRoot: "system",
      boardId: "main",
      runId: "r5_t5_b11_flat_only_001",
      participants: [{ seat: 1, playerId: attacker.id }],
      consent: { privateArchive: true, publicGraph: true },
    });
  } finally {
    wrapFlat.dispose?.();
  }
  await ctx.runsPost("start", { header: encFlat.header }, { viewer: attacker });
  await ctx.runsPost(`${encFlat.header.runId}/frames`, { frames: encFlat.frames }, { viewer: attacker });
  const flatVer = await ctx.runsPost(
    `${encFlat.header.runId}/verify`,
    { romBase64: Buffer.from(zztRom).toString("base64"), boardId: "main" },
    { viewer: attacker, expectedStatus: null },
  );
  assert.equal(flatVer.status, 200);
  assert.equal(flatVer.body?.verified, true);
  assert.equal(flatVer.body?.receipt?.appId, "zzt-beacon-hall");
  assert.equal(flatVer.body?.receipt?.sourceAppId, undefined);

  const wiredRequest = async (url, init = {}) => {
    const u = new URL(String(url), origin);
    if (u.pathname === "/.well-known/id-run-keys.json" || u.pathname === "/try/player/run-keys.json") {
      return evidenceResponse(new Request(u.toString(), { method: init.method || "GET" }), ctx.env);
    }
    if (u.pathname === "/try/league/api") {
      invalidateLeagueCache(ctx.leagueStorage);
      const res = await ctx.leagueGet(Object.fromEntries(u.searchParams.entries()), { viewer: actor });
      return Response.json(res.body, { status: res.status });
    }
    return new Response("{}", { status: 404, headers: { "content-type": "application/json" } });
  };

  const prevLocation = globalThis.location;
  Object.defineProperty(globalThis, "location", {
    value: { origin, href: origin + "/try/player/" },
    configurable: true,
    writable: true,
  });

  try {
    // 1. Positive verification: zzt/beacon-hall, zmachine/beacon-z3, and real vendored chip8/down8
    for (const { scope } of cartCases) {
      const services = createAppServices({
        id: scope,
        hosted: true,
        request: wiredRequest,
        canonicalRunJson: liveSessionApi.canonicalRunJson,
      });
      assert.equal(services.online, true, `createAppServices(${scope}).online must be true`);
      const standings = await services.verifiedStandings(false, { trust: "verified_tier" });
      assert.equal(standings.supported, true, `${scope}: host keys must verify as supported`);
      assert.equal(standings.rawCount, 1, `${scope}: expected 1 raw league row`);
      assert.equal(standings.rows.length, 1, `${scope}: Player Club must accept verified Ed25519 VM receipt`);
      assert.equal(standings.hidden, 0, `${scope}: 0 valid receipts should be hidden`);
      assert.equal(standings.rows[0].receipt.sourceAppId, scope);
    }

    // 2. 64-char slug support: verify the two 53-char vendored GB cartridges AND all 1,381 vendored cartridges
    const vendoredIndex = JSON.parse(await readExplorerFile("src/vendored-cartridges.json"));
    assert.ok(Array.isArray(vendoredIndex.cartridges) && vendoredIndex.cartridges.length >= 1381);
    for (const longGbId of [
      "gb/template-minimal-gbdk-4-0-5-v1-retracted-zgb-2021-2",
      "gb/template-minimal-gbdk-4-0-5-v1-retracted-zgb-2021-3",
    ]) {
      const svc = createAppServices({
        id: longGbId,
        hosted: true,
        request: wiredRequest,
        canonicalRunJson: liveSessionApi.canonicalRunJson,
      });
      assert.equal(svc.online, true, `53-char vendored GB cartridge '${longGbId}' must have services.online === true`);
    }
    const offlineCarts = [];
    for (const cart of vendoredIndex.cartridges) {
      const svc = createAppServices({
        id: cart.cartridgeId,
        hosted: true,
        request: wiredRequest,
        canonicalRunJson: liveSessionApi.canonicalRunJson,
      });
      if (!svc.online) offlineCarts.push(cart.cartridgeId);
    }
    assert.deepEqual(
      offlineCarts,
      [],
      `All 1,381 vendored cartridges must have services.online === true, rejected: ${JSON.stringify(offlineCarts)}`,
    );

    // 3. Negative security checks:
    // 3a. Signed flat receipt for zzt-beacon-hall WITHOUT signed sourceAppId MUST be rejected under zzt/beacon-hall
    // 3b. Same receipt with unsigned/mutated sourceAppId="zzt/beacon-hall" MUST fail Ed25519 verification
    // 3c. Signed receipt for zmachine/beacon-z3 MUST be rejected under zzt/beacon-hall
    const spoofCases = [
      {
        label: "flat-only receipt lacking sourceAppId",
        row: {
          playerId: attacker.id,
          runId: encFlat.header.runId,
          score: flatVer.body.receipt.score,
          trust: "verified",
          verificationTier: flatVer.body.receipt.verificationTier,
          receipt: flatVer.body.receipt,
        },
      },
      {
        label: "unsigned mutated sourceAppId on flat receipt",
        row: {
          playerId: attacker.id,
          runId: encFlat.header.runId,
          score: flatVer.body.receipt.score,
          trust: "verified",
          verificationTier: flatVer.body.receipt.verificationTier,
          receipt: { ...flatVer.body.receipt, sourceAppId: "zzt/beacon-hall" },
        },
      },
      {
        label: "signed receipt from different cartridge zmachine/beacon-z3",
        row: {
          playerId: actor.id,
          runId: verifiedReceipts.get("zmachine/beacon-z3").runId,
          score: verifiedReceipts.get("zmachine/beacon-z3").receipt.score,
          trust: "verified",
          verificationTier: verifiedReceipts.get("zmachine/beacon-z3").receipt.verificationTier,
          receipt: verifiedReceipts.get("zmachine/beacon-z3").receipt,
        },
      },
    ];

    for (const sc of spoofCases) {
      const spoofServices = createAppServices({
        id: "zzt/beacon-hall",
        hosted: true,
        canonicalRunJson: liveSessionApi.canonicalRunJson,
        request: async (url, init = {}) => {
          const u = new URL(String(url), origin);
          if (u.pathname === "/.well-known/id-run-keys.json" || u.pathname === "/try/player/run-keys.json") {
            return evidenceResponse(new Request(u.toString(), { method: init.method || "GET" }), ctx.env);
          }
          return Response.json({
            format: "id.leaderboard/v1",
            scope: "zzt/beacon-hall",
            boardId: "main",
            rows: [sc.row],
          });
        },
      });
      const res = await spoofServices.verifiedStandings(false, { trust: "verified_tier" });
      assert.equal(res.supported, true, `${sc.label}: host keys must still be supported`);
      assert.equal(res.rawCount, 1, `${sc.label}: rawCount must be 1`);
      assert.equal(res.rows.length, 0, `${sc.label}: must be strictly rejected (rows === 0)`);
      assert.equal(res.hidden, 1, `${sc.label}: must be counted as hidden === 1`);
    }

    // 4. Container verifier defense-in-depth: validateDelegatedContainerResult rejects missing/mismatched sourceAppId
    const wasm4Rom = loadFixtureBytes("wasm4/beacon.wasm");
    const wasm4Sha = sha256Hex(wasm4Rom);
    const rawW4 = await createSystemAdapter("wasm4");
    const wrapW4 = replay.createRecordedAdapter(rawW4, {
      systemId: "wasm4",
      profileId: rawW4.describe().profileId,
      cartridgeId: "wasm4/beacon",
      cartridgeSha256: wasm4Sha,
      keyframeInterval: 1,
    });
    let encW4;
    try {
      assert.equal((await wrapW4.load(wasm4Rom)).ok, true);
      wrapW4.runFrame();
      encW4 = replay.encodeVmReplayToRunFrames(wrapW4.getReplayRecording(), {
        appId: "wasm4/beacon",
        modeRoot: "system",
        boardId: "main",
        runId: "r5_t5_b11_w4_ctr_001",
        participants: [{ seat: 1, playerId: actor.id }],
        consent: { privateArchive: true, publicGraph: true },
      });
    } finally {
      wrapW4.dispose?.();
    }
    const legitW4 = await verifyVmRun({
      env: ctx.env,
      header: encW4.header,
      frames: encW4.frames,
      romBytes: wasm4Rom,
      owner: actor.id,
      allowDynamicWasm: true,
    });
    assert.equal(legitW4.ok, true, `wasm4/beacon direct verify must succeed: ${JSON.stringify(legitW4)}`);
    assert.equal(legitW4.receipt?.sourceAppId, "wasm4/beacon");

    const { signature: _w4Sig, resultId: _w4Rid, sourceAppId: _w4Src, ...baseW4Claims } = legitW4.receipt;
    const mintDelegated = async (claims) => {
      const resultId = liveSessionApi.sha256HexSync(liveSessionApi.canonicalRunJson(claims));
      const signed = { ...claims, resultId };
      const signature = await ctx.env.signRunReceipt(liveSessionApi.canonicalRunJson(signed));
      return { ...legitW4, receipt: { ...signed, signature }, resultId };
    };
    const missingSrcDelegated = await verifyVmRun({
      env: ctx.env,
      header: encW4.header,
      frames: encW4.frames,
      romBytes: wasm4Rom,
      owner: actor.id,
      allowDynamicWasm: false,
      hostBackend: async () => mintDelegated(baseW4Claims),
    });
    assert.equal(missingSrcDelegated.ok, false);
    assert.equal(missingSrcDelegated.status, "invalid_container_receipt");

    const wrongSrcDelegated = await verifyVmRun({
      env: ctx.env,
      header: encW4.header,
      frames: encW4.frames,
      romBytes: wasm4Rom,
      owner: actor.id,
      allowDynamicWasm: false,
      hostBackend: async () => mintDelegated({ ...baseW4Claims, sourceAppId: "wasm4/other" }),
    });
    assert.equal(wrongSrcDelegated.ok, false);
    assert.equal(wrongSrcDelegated.status, "invalid_container_receipt");
  } finally {
    if (prevLocation === undefined) {
      delete globalThis.location;
    } else {
      Object.defineProperty(globalThis, "location", {
        value: prevLocation,
        configurable: true,
        writable: true,
      });
    }
  }
});

// ===========================================================================
// T5-B12 [MEDIUM] — Residual T5-B10 Defense-in-Depth (queryRunsPublicRank & Pool Flat-Scope Exclusion)
// ===========================================================================

test("T5-B12 — queryRunsPublicRank rejects D1 header_json sourceAppId tamper violating settings_hash, and flat-scope queries (league.mjs & GET /try/runs) exclude Pool-tagged sourceAppId rows (oracle: M6 Phase 2 Round 5 T5-B12 scope defense-in-depth)", async (t) => {
  const { queryRunsPublicRank, publicReplayCounts } = await loadContractModule("src/runs.mjs", [
    "queryRunsPublicRank",
    "publicReplayCounts",
  ]);
  const { invalidateLeagueCache } = await loadContractModule("src/league.mjs", ["invalidateLeagueCache"]);
  const replay = await loadContractModule("platforms/vm-replay.mjs", [
    "createRecordedAdapter",
    "encodeVmReplayToRunFrames",
  ]);
  const watch = await loadContractModule("platforms/vm-watch.mjs", ["findWatchDescriptor"]);

  const ctx = createLeaderboardRunsEnv(t);
  const actor = ctx.makeLeagueActor(821);
  const attacker = ctx.makeLeagueActor(822);

  // Part A: queryRunsPublicRank on zzt/beacon-hall ignores D1 header_json tamper without matching settings_hash
  const zztRom = loadFixtureBytes("zzt/beacon_hall.zzt");
  const zztSha = sha256Hex(zztRom);
  const desc = watch.findWatchDescriptor({ systemId: "zzt", cartridgeSha256: zztSha, cartridgeId: "zzt/beacon-hall" });
  const rawZzt = await createSystemAdapter("zzt");
  const wrapZzt = replay.createRecordedAdapter(rawZzt, {
    systemId: "zzt",
    profileId: rawZzt.describe().profileId,
    cartridgeId: "zzt/beacon-hall",
    cartridgeSha256: zztSha,
    watchDescriptor: desc,
    keyframeInterval: 1,
  });
  let encZzt;
  try {
    assert.equal((await wrapZzt.load(zztRom)).ok, true);
    wrapZzt.runFrame();
    wrapZzt.runFrame();
    encZzt = replay.encodeVmReplayToRunFrames(wrapZzt.getReplayRecording(), {
      appId: "zzt/beacon-hall",
      modeRoot: "system",
      boardId: "main",
      runId: "r5_t5_b12_legit_zzt_001",
      participants: [{ seat: 1, playerId: actor.id }],
      consent: { privateArchive: true, publicGraph: true },
    });
  } finally {
    wrapZzt.dispose?.();
  }
  await ctx.runsPost("start", { header: encZzt.header }, { viewer: actor });
  await ctx.runsPost(`${encZzt.header.runId}/frames`, { frames: encZzt.frames }, { viewer: actor });
  const zztVer = await ctx.runsPost(
    `${encZzt.header.runId}/verify`,
    { romBase64: Buffer.from(zztRom).toString("base64"), boardId: "main" },
    { viewer: actor, expectedStatus: null },
  );
  assert.equal(zztVer.status, 200);
  assert.equal(zztVer.body?.verified, true);
  const legitScore = zztVer.body.score;

  // Insert tampered D1 runs_public row with mismatched settings_hash claiming sourceAppId="zzt/beacon-hall" and huge score
  const now = Date.now();
  const wrongSettingsHash = liveSessionApi.hashSettingsSync({ unrelated: 1 });
  const tamperedHeaderJson = JSON.stringify({
    format: "id.run/v1",
    runId: "r5_t5_b12_tamper_zzt_001",
    appId: "zzt-beacon-hall",
    settings: { sourceAppId: "zzt/beacon-hall", unrelated: 1 },
    settingsHash: wrongSettingsHash,
  });
  ctx.d1.db
    .prepare(
      `INSERT INTO runs_public (
        run_id, owner, app_id, app_version, build_sha256, mode_root,
        seed, settings_hash, started_at, ended_at, status,
        frame_count, total_bytes, ticks, rounds, offline, next_tick_assisted,
        settings_changed, restarted, trust, replayed, score, metric,
        final_state_hash, header_json, updated_at, board_id, sort_direction, verification_tier
      ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)`,
    )
    .run(
      "r5_t5_b12_tamper_zzt_001",
      attacker.id,
      "zzt-beacon-hall",
      "1.0.0",
      zztSha,
      "system",
      "0",
      wrongSettingsHash,
      now - 1000,
      now,
      "ended",
      2,
      256,
      2,
      1,
      0,
      0,
      0,
      0,
      "self_reported",
      0,
      999999,
      "points",
      "a".repeat(64),
      tamperedHeaderJson,
      now,
      "main",
      "desc",
      "self_reported",
    );

  const descRank = await queryRunsPublicRank(ctx.d1, {
    appId: "zzt/beacon-hall",
    boardId: "main",
    score: legitScore,
    direction: "desc",
  });
  assert.deepEqual(
    descRank,
    { totalPlayers: 1, rank: 1 },
    `queryRunsPublicRank(desc) must ignore tampered header_json row, got ${JSON.stringify(descRank)}`,
  );

  // Also test ASC direction with a tampered lower-score row
  ctx.d1.db
    .prepare("UPDATE runs_public SET score = -10 WHERE run_id = ?")
    .run("r5_t5_b12_tamper_zzt_001");
  const ascRank = await queryRunsPublicRank(ctx.d1, {
    appId: "zzt/beacon-hall",
    boardId: "main",
    score: legitScore,
    direction: "asc",
  });
  assert.deepEqual(
    ascRank,
    { totalPlayers: 1, rank: 1 },
    `queryRunsPublicRank(asc) must ignore tampered header_json row, got ${JSON.stringify(ascRank)}`,
  );

  // Part B: D1 row with app_id="wasm4-pool" and settings.sourceAppId="wasm4/pool" MUST be excluded on flat queries
  const poolSettings = { sourceAppId: "wasm4/pool" };
  const poolSettingsHash = liveSessionApi.hashSettingsSync(poolSettings);
  const poolHeaderJson = JSON.stringify({
    format: "id.run/v1",
    runId: "r5_t5_b12_pool_smug_001",
    appId: "wasm4-pool",
    settings: poolSettings,
    settingsHash: poolSettingsHash,
  });
  ctx.d1.db
    .prepare(
      `INSERT INTO runs_public (
        run_id, owner, app_id, app_version, build_sha256, mode_root,
        seed, settings_hash, started_at, ended_at, status,
        frame_count, total_bytes, ticks, rounds, offline, next_tick_assisted,
        settings_changed, restarted, trust, replayed, score, metric,
        final_state_hash, header_json, updated_at, board_id, sort_direction, verification_tier
      ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)`,
    )
    .run(
      "r5_t5_b12_pool_smug_001",
      attacker.id,
      "wasm4-pool",
      "1.0.0",
      "b".repeat(64),
      "system",
      "0",
      poolSettingsHash,
      now - 1000,
      now,
      "ended",
      2,
      256,
      2,
      1,
      0,
      0,
      0,
      0,
      "self_reported",
      0,
      500,
      "points",
      "c".repeat(64),
      poolHeaderJson,
      now,
      "main",
      "desc",
      "self_reported",
    );

  invalidateLeagueCache(ctx.leagueStorage);
  const poolLeague = await ctx.leagueGet(
    { scope: "wasm4-pool", cohort: "all", trust: "all", includeSelfReported: "1" },
    { viewer: actor },
  );
  assert.equal(poolLeague.status, 200);
  assert.equal(
    poolLeague.body.rows.length,
    0,
    `GET /try/league/api?scope=wasm4-pool must exclude Pool-tagged sourceAppId row (rows): ${JSON.stringify(poolLeague.body)}`,
  );
  assert.equal(
    (poolLeague.body.selfReportedRows ?? []).length,
    0,
    `GET /try/league/api?scope=wasm4-pool must exclude Pool-tagged sourceAppId row (selfReportedRows): ${JSON.stringify(poolLeague.body)}`,
  );

  const poolRuns = await ctx.runsGet("?appId=wasm4-pool");
  assert.equal(poolRuns.status, 200);
  assert.equal(
    poolRuns.body.items.length,
    0,
    `GET /try/runs?appId=wasm4-pool must exclude Pool-tagged sourceAppId row: ${JSON.stringify(poolRuns.body)}`,
  );

  const allPublicRuns = await ctx.runsGet("");
  assert.equal(allPublicRuns.status, 200);
  assert.equal(
    allPublicRuns.body.items.some((it) => it.runId === "r5_t5_b12_pool_smug_001"),
    false,
    "Unfiltered public GET /try/runs must also exclude Pool-tagged sourceAppId row",
  );

  const counts = await publicReplayCounts(ctx.d1);
  assert.equal(counts.has("wasm4-pool"), false, "publicReplayCounts must exclude wasm4-pool");
  assert.equal(counts.has("wasm4/pool"), false, "publicReplayCounts must exclude wasm4/pool");
});

// ===========================================================================
// T5-R6-A1 [MEDIUM] — Owner Private Pool Archive Filtering in GET /try/runs?mine=1
// ===========================================================================

test("T5-R6-A1 — GET /try/runs?mine=1&appId=<pool> returns owner's private Pool runs for super-backroom-pool and wasm4/pool while rejecting non-Pool flat wasm4-pool and leaking 0 Pool runs publicly (oracle: M6 Phase 2 Round 6 T5-R6-A1 private Pool archive contract)", async (t) => {
  const { queryRunsPublicRank, publicReplayCounts } = await loadContractModule("src/runs.mjs", [
    "queryRunsPublicRank",
    "publicReplayCounts",
  ]);
  const ctx = createLeaderboardRunsEnv(t);
  const alice = ctx.makeLeagueActor(901, "AlicePoolArchive");
  const poolDisabled = { disabled: true, reason: "pool_has_no_score" };

  // 1. Record private Pool replay for super-backroom-pool
  const poolRun = new liveSessionApi.RunSession({
    runId: "run_pool_mine_001",
    appId: "super-backroom-pool",
    buildSha256: "a".repeat(64),
    seed: 1n,
    participants: [{ seat: 1, playerId: alice.id }],
    consent: { privateArchive: true, publicGraph: true },
    getSnapshot: () => "pool-table-state",
    getRecords: () => ({ app_result: { outcome: "rack_done", score: 9999, metric: "points" } }),
  });
  poolRun.start();
  poolRun.input({ shot: 1 });
  poolRun.end();

  const pStart = await ctx.runsPost("start", { header: poolRun.header }, { viewer: alice });
  assert.equal(pStart.status, 200);
  assert.deepEqual(pStart.body.leaderboard, poolDisabled);
  const pFrames = await ctx.runsPost("run_pool_mine_001/frames", { frames: poolRun.frames }, { viewer: alice });
  assert.equal(pFrames.status, 200);

  // 2. Record private Pool replay for wasm4/pool (sanitized header appId="wasm4-pool" + verified settings.sourceAppId="wasm4/pool")
  const wasm4PoolRun = new liveSessionApi.RunSession({
    runId: "run_wasm4_pool_mine_001",
    appId: "wasm4-pool",
    buildSha256: "b".repeat(64),
    modeRoot: "system",
    seed: 2n,
    settings: { sourceAppId: "wasm4/pool", systemId: "wasm4", cartridgeId: "wasm4/pool" },
    participants: [{ seat: 1, playerId: alice.id }],
    consent: { privateArchive: true, publicGraph: true },
    getSnapshot: () => "wasm4-pool-state",
    getRecords: () => ({ app_result: { outcome: "finish", score: 7777, metric: "points" } }),
  });
  wasm4PoolRun.start();
  wasm4PoolRun.input({ button: 1 });
  wasm4PoolRun.end();

  const wStart = await ctx.runsPost("start", { header: wasm4PoolRun.header }, { viewer: alice });
  assert.equal(wStart.status, 200);
  assert.deepEqual(wStart.body.leaderboard, poolDisabled);
  const wFrames = await ctx.runsPost(
    "run_wasm4_pool_mine_001/frames",
    { frames: wasm4PoolRun.frames },
    { viewer: alice },
  );
  assert.equal(wFrames.status, 200);

  // 3. GET /try/runs?mine=1 returns both private Pool replays for ALICE
  const mineAll = await ctx.runsGet("?mine=1", { viewer: alice });
  assert.equal(mineAll.status, 200);
  assert.deepEqual(
    mineAll.body.items.map((it) => it.runId).sort(),
    ["run_pool_mine_001", "run_wasm4_pool_mine_001"],
    `GET /try/runs?mine=1 must return both private Pool runs: ${JSON.stringify(mineAll.body)}`,
  );
  for (const item of mineAll.body.items) {
    assert.deepEqual(item.leaderboard, poolDisabled);
    assert.equal(item.score, null);
  }

  // 4. GET /try/runs?mine=1&appId=super-backroom-pool returns [run_pool_mine_001] with leaderboard disabled guard
  const mineSuperPool = await ctx.runsGet("?mine=1&appId=super-backroom-pool", { viewer: alice });
  assert.equal(mineSuperPool.status, 200);
  assert.deepEqual(
    mineSuperPool.body.items.map((it) => it.runId),
    ["run_pool_mine_001"],
    `GET /try/runs?mine=1&appId=super-backroom-pool must return [run_pool_mine_001]: ${JSON.stringify(mineSuperPool.body)}`,
  );
  assert.deepEqual(mineSuperPool.body.leaderboard, poolDisabled);
  assert.deepEqual(mineSuperPool.body.items[0].leaderboard, poolDisabled);
  assert.equal(mineSuperPool.body.items[0].score, null);

  // 5. GET /try/runs?mine=1&appId=wasm4/pool returns [run_wasm4_pool_mine_001] via verified sourceAppId
  const mineWasm4Pool = await ctx.runsGet("?mine=1&appId=wasm4%2Fpool", { viewer: alice });
  assert.equal(mineWasm4Pool.status, 200);
  assert.deepEqual(
    mineWasm4Pool.body.items.map((it) => it.runId),
    ["run_wasm4_pool_mine_001"],
    `GET /try/runs?mine=1&appId=wasm4/pool must return [run_wasm4_pool_mine_001]: ${JSON.stringify(mineWasm4Pool.body)}`,
  );
  assert.equal(mineWasm4Pool.body.items[0].sourceAppId, "wasm4/pool");
  assert.deepEqual(mineWasm4Pool.body.leaderboard, poolDisabled);
  assert.deepEqual(mineWasm4Pool.body.items[0].leaderboard, poolDisabled);
  assert.equal(mineWasm4Pool.body.items[0].score, null);

  // 6. Non-Pool flat query GET /try/runs?mine=1&appId=wasm4-pool MUST still reject Pool-smuggled sourceAppId="wasm4/pool"
  const mineFlatNonPool = await ctx.runsGet("?mine=1&appId=wasm4-pool", { viewer: alice });
  assert.equal(mineFlatNonPool.status, 200);
  assert.deepEqual(
    mineFlatNonPool.body.items,
    [],
    `GET /try/runs?mine=1&appId=wasm4-pool must return items: [] (no Pool-smuggled leak): ${JSON.stringify(mineFlatNonPool.body)}`,
  );

  // 7. Anonymous/public endpoints, queryRunsPublicRank, and publicReplayCounts MUST leak 0 Pool runs
  const pubAll = await ctx.runsGet("");
  assert.equal(pubAll.status, 200);
  assert.equal(pubAll.body.items.length, 0, `Public GET /try/runs must return 0 Pool runs: ${JSON.stringify(pubAll.body)}`);

  const pubSuperPool = await ctx.runsGet("?appId=super-backroom-pool");
  assert.equal(pubSuperPool.status, 200);
  assert.equal(pubSuperPool.body.items.length, 0, `Public GET /try/runs?appId=super-backroom-pool must return 0 runs`);
  assert.deepEqual(pubSuperPool.body.leaderboard, poolDisabled);

  const pubWasm4Pool = await ctx.runsGet("?appId=wasm4%2Fpool");
  assert.equal(pubWasm4Pool.status, 200);
  assert.equal(pubWasm4Pool.body.items.length, 0, `Public GET /try/runs?appId=wasm4/pool must return 0 runs`);
  assert.deepEqual(pubWasm4Pool.body.leaderboard, poolDisabled);

  const pubFlatPool = await ctx.runsGet("?appId=wasm4-pool");
  assert.equal(pubFlatPool.status, 200);
  assert.equal(pubFlatPool.body.items.length, 0, `Public GET /try/runs?appId=wasm4-pool must return 0 runs`);

  const rankSuper = await queryRunsPublicRank(ctx.d1, { appId: "super-backroom-pool", boardId: "main", score: 100 });
  assert.deepEqual(rankSuper, { totalPlayers: 0, rank: null });
  const rankWasm4 = await queryRunsPublicRank(ctx.d1, { appId: "wasm4/pool", boardId: "main", score: 100 });
  assert.deepEqual(rankWasm4, { totalPlayers: 0, rank: null });

  const counts = await publicReplayCounts(ctx.d1);
  assert.equal(counts.has("super-backroom-pool"), false, "publicReplayCounts must exclude super-backroom-pool");
  assert.equal(counts.has("wasm4/pool"), false, "publicReplayCounts must exclude wasm4/pool");
  assert.equal(counts.has("wasm4-pool"), false, "publicReplayCounts must exclude wasm4-pool");
});
