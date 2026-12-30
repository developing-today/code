import assert from "node:assert/strict";
import test from "node:test";
import { replayDigest } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import {
  RUN_FORMAT,
  RunSession,
  canonicalRunJson,
  canonicalSeed,
  exportRunJson,
  exportRunPack,
  exportStandaloneReplayHtml,
  fromLiveV1,
  fromSuperSdkV1,
  hashSettingsSync,
  reimportRunBundle,
  sha256HexSync,
  toLiveV1,
  toSuperSdkV1,
  verifyRunTranscript,
} from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { WebWasmApp, computeWasmSha256 } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { createRun } from "../super/sdk.mjs";
import { rallyGame } from "../super/rally.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

function prng(seed) {
  let s = seed >>> 0;
  return () => {
    s = (s + 0x6d2b79f5) | 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

test("PBT oracle: sha256HexSync matches WebCrypto crypto.subtle bit-for-bit across random UTF-8 and binary slices", async () => {
  const rng = prng(20261218);
  const alphabet = "abcXYZ0123456789 \n\t\"'<>&/\\🌿🚀✨éñ中";
  for (let i = 0; i < 60; i++) {
    if (i % 2 === 0) {
      const len = i === 0 ? 0 : Math.floor(rng() * 512);
      let s = "";
      for (let j = 0; j < len; j++) s += alphabet[Math.floor(rng() * alphabet.length)];
      assert.equal(sha256HexSync(s), await replayDigest(s), `UTF-8 mismatch at iter ${i}`);
    } else {
      const offset = Math.floor(rng() * 17);
      const len = i === 1 ? 0 : Math.floor(rng() * 16384);
      const backing = new Uint8Array(offset + len + 13);
      for (let j = 0; j < backing.length; j++) backing[j] = Math.floor(rng() * 256);
      const sub = backing.subarray(offset, offset + len);
      assert.equal(sha256HexSync(sub), await computeWasmSha256(sub), `Binary subarray mismatch at iter ${i}`);
    }
  }
});

test("PBT oracle: canonicalRunJson is key-order invariant and rejects non-finite, cyclic, or non-plain values", () => {
  const rng = prng(4242);
  for (let i = 0; i < 40; i++) {
    const keys = ["alpha", "zeta", "mid", "beta", "omega", "delta"].sort(() => rng() - 0.5);
    const a = {};
    const b = {};
    for (const k of keys) a[k] = { x: Math.floor(rng() * 1000), ok: rng() > 0.5 };
    for (const k of [...keys].reverse()) b[k] = { ok: a[k].ok, x: a[k].x };
    assert.equal(canonicalRunJson(a), canonicalRunJson(b));
    assert.equal(hashSettingsSync(a), hashSettingsSync(b));
  }
  assert.throws(() => canonicalRunJson({ x: NaN }), /finite/);
  assert.throws(() => canonicalRunJson({ x: Infinity }), /finite/);
  assert.throws(() => canonicalRunJson({ x: undefined }), /defined/);
  assert.throws(() => canonicalRunJson({ d: new Date() }), /plain/);
  let deep = 1;
  for (let i = 0; i < 35; i++) deep = { nested: deep };
  assert.throws(() => canonicalRunJson(deep), /complex/);
});

test("MBT oracle: RunSession strict lifecycle state machine prevents illegal transitions and enforces next_tick vs play", () => {
  const rng = prng(98765);
  const actions = ["start", "pause", "resume", "input", "play_tick", "next_tick", "setting", "restart", "checkpoint", "end"];
  for (let seedRun = 0; seedRun < 120; seedRun++) {
    let clockMs = 1_700_000_000_000;
    const session = new RunSession({
      appId: "pbt-mbt",
      seed: (1n << 63n) + BigInt(seedRun),
      settings: { level: 1 },
      clock: () => (clockMs += 17),
      getSnapshot: () => JSON.stringify({ seedRun, seq: session.frames.length }),
    });
    // Reference model state
    const model = {
      lifecycle: "awaiting_start",
      seq: 0,
      nextTickAssisted: false,
      settingsChanged: false,
      restarted: false,
    };

    for (let step = 0; step < 28; step++) {
      const act = actions[Math.floor(rng() * actions.length)];
      if (act === "start") {
        if (model.lifecycle === "awaiting_start") {
          const initPaused = rng() > 0.5;
          session.start({ paused: initPaused });
          model.lifecycle = initPaused ? "paused" : "playing";
          model.seq++;
        } else {
          assert.throws(() => session.start());
        }
      } else if (act === "pause") {
        if (model.lifecycle === "playing") {
          session.pause();
          model.lifecycle = "paused";
          model.seq++;
        } else {
          assert.throws(() => session.pause());
        }
      } else if (act === "resume") {
        if (model.lifecycle === "paused") {
          session.resume();
          model.lifecycle = "playing";
          model.seq++;
        } else {
          assert.throws(() => session.resume());
        }
      } else if (act === "input") {
        if (model.lifecycle === "playing" || model.lifecycle === "paused") {
          session.input("move", { seat: 1 + Math.floor(rng() * 4) });
          model.seq++;
        } else {
          assert.throws(() => session.input("move"));
        }
      } else if (act === "play_tick") {
        if (model.lifecycle === "playing") {
          session.tick({ interval: 40, mode: "play" });
          model.seq++;
        } else {
          assert.throws(() => session.tick({ interval: 40, mode: "play" }));
        }
      } else if (act === "next_tick") {
        if (model.lifecycle === "paused") {
          session.nextTick({ interval: 40 });
          model.nextTickAssisted = true;
          model.seq++;
        } else {
          assert.throws(() => session.nextTick({ interval: 40 }));
        }
      } else if (act === "setting") {
        if (model.lifecycle === "playing" || model.lifecycle === "paused") {
          session.setting({ level: step + 1 });
          model.settingsChanged = true;
          model.seq++;
        } else {
          assert.throws(() => session.setting({ level: 2 }));
        }
      } else if (act === "restart") {
        if (model.lifecycle === "playing" || model.lifecycle === "paused") {
          const pAfter = rng() > 0.5;
          session.restart({ seed: BigInt(seedRun + step), paused: pAfter });
          model.restarted = true;
          model.lifecycle = pAfter ? "paused" : "playing";
          model.seq++;
        } else {
          assert.throws(() => session.restart());
        }
      } else if (act === "checkpoint") {
        if (model.lifecycle === "playing" || model.lifecycle === "paused") {
          session.checkpoint();
          model.seq++;
        } else {
          assert.throws(() => session.checkpoint());
        }
      } else if (act === "end") {
        if (model.lifecycle === "playing" || model.lifecycle === "paused") {
          session.end();
          model.lifecycle = "ended";
          model.seq++;
        } else {
          assert.throws(() => session.end());
        }
      }

      assert.equal(session.lifecycle, model.lifecycle);
      assert.equal(session.frames.length, model.seq);
      assert.equal(session.nextTickAssisted, model.nextTickAssisted);
      assert.equal(session.settingsChanged, model.settingsChanged);
      assert.equal(session.restarted, model.restarted);
    }

    if (model.seq > 0) {
      const bundle = session.exportBundle();
      assert.equal(bundle.header.seed, canonicalSeed((1n << 63n) + BigInt(seedRun)));
      assert.deepEqual(bundle.frames.map((f) => f.seq), Array.from({ length: model.seq }, (_, i) => i + 1));
    }
  }
});

test("Oracle: real WASM guest RunSession records u64 seed, next_tick, multi-seat, restart, and detects tamper at exact update N", async () => {
  const wasmBytes = buildSyntheticRocWasmBytes();
  const buildSha = await computeWasmSha256(wasmBytes);
  const bigSeed = 18446744073709551615n; // u64 max
  const guest = await WebWasmApp.instantiate(wasmBytes, bigSeed);
  assert.equal(guest.buildSha256, buildSha);

  let now = 5000;
  const session = new RunSession({
    appId: "synth-wasm",
    buildSha256: buildSha,
    seed: bigSeed,
    settings: { difficulty: "hard" },
    participants: [{ seat: 1, playerId: "p1" }, { seat: 2, playerId: "ai-club", actorType: "ai", aiMode: "club" }],
    clock: () => (now += 25),
    checkpointStride: 1,
    guest,
  });

  session.start({ paused: true });
  session.nextTick({ interval: 50, now: 5050 });
  session.resume();
  session.input("left", { seat: 1 });
  session.input("right", { seat: 2, actorType: "ai", aiMode: "club" });
  session.tick({ interval: 50, mode: "play", now: 5100 });
  session.pause();
  session.restart({ seed: 42n, paused: false, mode: "reinit" });
  session.input("thrust-on", { seat: 1 });
  session.end();

  const bundle = session.exportBundle();
  assert.equal(bundle.header.seed, "18446744073709551615");
  assert.equal(bundle.summary.nextTickAssisted, true);
  assert.equal(bundle.summary.restarted, true);

  // Never invoke restore() on untrusted replay payloads
  const verifyRes = await verifyRunTranscript(bundle, {
    expectedBuildSha256: buildSha,
    createGuest: async (seed) => {
      const app = await WebWasmApp.instantiate(wasmBytes, seed);
      app.restore = () => assert.fail("Verifier must never call restore() on transcript payloads");
      return app;
    },
  });
  assert.equal(verifyRes.ok, true);
  assert.equal(verifyRes.verified, true);
  assert.equal(verifyRes.updates, 5);
  assert.equal(verifyRes.rounds, 2);
  assert.equal(verifyRes.nextTickAssisted, true);

  // Tamper #1: corrupt stateHash at start (update 0)
  const badStart = structuredClone(bundle);
  badStart.frames[0].stateHash = "0".repeat(64);
  const div0 = await verifyRunTranscript(badStart, {
    expectedBuildSha256: buildSha,
    createGuest: (seed) => WebWasmApp.instantiate(wasmBytes, seed),
  });
  assert.equal(div0.ok, false);
  assert.equal(div0.status, "diverged");
  assert.equal(div0.divergedAtUpdate, 0);
  assert.equal(div0.error, "State diverged at update 0");

  // Tamper #2: alter input text at update 2 -> diverges at update 2
  const badInput = structuredClone(bundle);
  badInput.frames[3].payload.text = "tampered";
  const div2 = await verifyRunTranscript(badInput, {
    expectedBuildSha256: buildSha,
    createGuest: (seed) => WebWasmApp.instantiate(wasmBytes, seed),
  });
  assert.equal(div2.ok, false);
  assert.equal(div2.status, "diverged");
  assert.equal(div2.divergedAtUpdate, 2);
  assert.equal(div2.error, "State diverged at update 2");

  // Tamper #3: disguise next_tick while paused as mode: "play"
  const disguised = structuredClone(bundle);
  disguised.frames[1].mode = "play";
  const modeFail = await verifyRunTranscript(disguised);
  assert.equal(modeFail.ok, false);
  assert.equal(modeFail.status, "invalid_mode");

  // Tamper #4: wrong buildSha256
  const buildFail = await verifyRunTranscript(bundle, { expectedBuildSha256: "f".repeat(64) });
  assert.equal(buildFail.ok, false);
  assert.equal(buildFail.status, "build_mismatch");
});

test("Oracle: rallyGame pure JS reducer runs verify identically and offline/truncated bounds are never silent", async () => {
  const session = new RunSession({
    appId: "rally",
    buildSha256: "rally-1",
    modeRoot: "super",
    seed: 77n,
    settings: { hz: 60, mode: "practice" },
    guest: rallyGame,
  });
  session.start();
  session.input({ direction: 1 });
  session.tick({ interval: 16, mode: "play", now: 100 });
  session.input({ target: 300 });
  session.tick({ interval: 16, mode: "play", now: 116 });
  session.end();

  const bundle = session.exportBundle();
  const res = await verifyRunTranscript(bundle, { createGuest: () => rallyGame });
  assert.equal(res.ok, true);
  assert.equal(res.verified, true);
  assert.equal(res.updates, 4);

  // super/sdk v1 adapter round-trip
  const sdkRun = createRun(rallyGame, { id: "sdk-rally-1", clock: () => 500, seed: 7, settings: { hz: 60, mode: "practice" } });
  sdkRun.pause();
  sdkRun.nextTick();
  sdkRun.resume();
  sdkRun.input({ direction: -1 });
  sdkRun.tick();
  sdkRun.end();
  const exportedSdk = sdkRun.export();
  const converted = fromSuperSdkV1(exportedSdk);
  assert.equal(converted.header.format, RUN_FORMAT);
  assert.equal(converted.frames.some((f) => f.kind === "tick" && f.mode === "next_tick"), true);
  const backToSdk = toSuperSdkV1(converted);
  assert.equal(backToSdk.frames[2].type, "nextTick");
  const sdkVerify = await verifyRunTranscript(converted, { createGuest: () => rallyGame });
  assert.equal(sdkVerify.ok, true);
  assert.equal(sdkVerify.nextTickAssisted, true);

  // Bounded cap truncation never drops silently and refuses verification
  const capped = new RunSession({ appId: "rally", maxFrames: 4, overflow: "ring" });
  capped.start();
  capped.input("a");
  capped.input("b");
  capped.input("c");
  capped.input("d"); // evicts start (seq 1)
  assert.equal(capped.truncated, true);
  assert.equal(capped.summary.firstRetainedSeq, 2);
  assert.equal(capped.summary.truncationBlockedOfficial, true);
  const truncVerify = await verifyRunTranscript(capped.exportBundle());
  assert.equal(truncVerify.ok, false);
  assert.equal(truncVerify.status, "truncated");
});

test("Oracle: export/reimport (.idrun.json, .idpack, bundle.html, id.live.v1) preserves exact bundles and rejects tampering & XSS", () => {
  const session = new RunSession({
    appId: "driftline",
    buildSha256: "a".repeat(64),
    settings: { hz: 25, note: "</script><script>window.pwned=1</script>" },
  });
  session.start();
  session.input("frame 1 0 1");
  session.input("frame 2 0 1");
  session.end();
  const bundle = session.exportBundle();

  // 1. .idrun.json
  const jsonText = exportRunJson(bundle);
  const reJson = reimportRunBundle(jsonText);
  assert.equal(reJson.bundle.header.settings.note, "</script><script>window.pwned=1</script>");
  const badJson = JSON.parse(jsonText);
  badJson.frames[1].payload.text = "tampered";
  assert.throws(() => reimportRunBundle(JSON.stringify(badJson)), /integrity/);

  // 2. .idpack
  const packBytes = exportRunPack(bundle, { chunkSize: 256 });
  const rePack = reimportRunBundle(packBytes);
  assert.equal(rePack.bundle.frames.length, bundle.frames.length);
  const badPack = packBytes.slice();
  badPack[badPack.length - 5] ^= 1;
  assert.throws(() => reimportRunBundle(badPack), /SHA-256/);

  // 3. bundle.html XSS escape check + round-trip
  const html = exportStandaloneReplayHtml(bundle);
  assert.doesNotMatch(html, /<\/script><script>window\.pwned/);
  const reHtml = reimportRunBundle(html);
  assert.equal(reHtml.bundle.header.settings.note, "</script><script>window.pwned=1</script>");

  // 4. id.live.v1 round-trip
  const live = toLiveV1(bundle, (f) => `snap-${f.seq}`);
  assert.equal(live.format, "id.live.v1");
  const fromLive = fromLiveV1(live);
  assert.equal(fromLive.header.appId, "driftline");
});

test("Oracle: Iteration 2 security & parity regressions (Sec #1, BUG-1, BUG-2, BUG-3, F-07, toSuperSdkV1, sendHostEvent)", async () => {
  const wasmBytes = buildSyntheticRocWasmBytes();
  const sha = await computeWasmSha256(wasmBytes);
  const createGuest = (seed) => WebWasmApp.instantiate(wasmBytes, seed);

  // Sec #1: stripped stateHash refused when requireCheckpoints !== false
  const g1 = await createGuest(42n);
  const s1 = new RunSession({ appId: "synth-wasm", buildSha256: sha, seed: 42n, checkpointStride: 1, guest: g1 });
  s1.start();
  s1.input("move", { seat: 1 });
  s1.end();
  const stripped = s1.exportBundle();
  for (const f of stripped.frames) delete f.stateHash;
  const noCkpt = await verifyRunTranscript(stripped, { createGuest, expectedBuildSha256: sha });
  assert.equal(noCkpt.ok, false);
  assert.equal(noCkpt.status, "missing_checkpoint");

  // Sec #1: restoredFromSnapshot marks continuation unverified
  const snapBundle = s1.exportBundle();
  snapBundle.frames[0].payload.restoredFromSnapshot = true;
  const snapRes = await verifyRunTranscript(snapBundle, { createGuest, expectedBuildSha256: sha });
  assert.equal(snapRes.ok, true);
  assert.equal(snapRes.verified, false);
  assert.equal(snapRes.status, "restored_snapshot_continuation");

  // BUG-1: fromLiveV1 -> verifyRunTranscript (3-action & restart) + input({ text, extra })
  const liveGuest = await createGuest(9n);
  const sExtra = new RunSession({ appId: "synth-wasm", buildSha256: sha, seed: 9n, checkpointStride: 1, guest: liveGuest });
  sExtra.start();
  sExtra.input({ text: "hello", extra: 1 }, { seat: 1 });
  sExtra.end();
  const extraVerify = await verifyRunTranscript(sExtra.exportBundle(), { createGuest, expectedBuildSha256: sha });
  assert.equal(extraVerify.ok, true, extraVerify.error);
  assert.equal(extraVerify.verified, true);

  const gLive = await createGuest(12n);
  const sLive = new RunSession({ appId: "synth-wasm", buildSha256: sha, seed: 12n, settings: { hz: 25 }, checkpointStride: 1, guest: gLive });
  sLive.start();
  sLive.input("a", { seat: 1 });
  sLive.input("b", { seat: 1 });
  sLive.input("c", { seat: 1 });
  sLive.end();
  const live3 = toLiveV1(sLive.exportBundle(), () => "snap");
  const fromLive3 = fromLiveV1(live3);
  assert.equal(fromLive3.frames.some((f) => "liveActionIndex" in (f.payload ?? {})), false);
  const live3Verify = await verifyRunTranscript(fromLive3);
  assert.equal(live3Verify.ok, true, live3Verify.error);

  const sdkRun = createRun(rallyGame, { id: "sdk-paused-restart", seed: 7, settings: {} });
  sdkRun.pause();
  sdkRun.nextTick();
  sdkRun.restart(8);
  sdkRun.end();
  const fromSdk = fromSuperSdkV1(sdkRun.export());
  fromSdk.frames.find((f) => f.kind === "restart").payload.paused = true;
  const backSdk = toSuperSdkV1(fromSdk, () => rallyGame.init(7, {}));
  const restartFrame = backSdk.frames.find((f) => f.type === "restart");
  assert.equal(restartFrame.mode, "paused");

  // Missing sendHostEvent guard on RunSession.tick / hostEvent
  let updates = 0;
  const minimalGuest = {
    update() { updates++; },
    snapshot() { return JSON.stringify({ updates }); },
  };
  const sMin = new RunSession({ appId: "minimal", buildSha256: sha, seed: 1n, guest: minimalGuest });
  sMin.start();
  sMin.hostEvent({ cap: "players", event: "joined" });
  sMin.tick({ interval: 16, mode: "play", now: sMin.header.startedAt + 16 });
  sMin.end();
  assert.equal(sMin.frames.length, 4);

  // BUG-2: dtMs tamper, monotonic +1ms nowMs tamper, payload.now mismatch, unhashed setting frame
  const gClock = await createGuest(55n);
  const sClock = new RunSession({ appId: "synth-wasm", buildSha256: sha, seed: 55n, checkpointStride: 1, guest: gClock });
  const t0 = sClock.header.startedAt;
  sClock.start({ nowMs: t0 });
  sClock.tick({ interval: 16, mode: "play", now: t0 + 16 });
  sClock.end({ nowMs: t0 + 32 });

  const badDt = sClock.exportBundle();
  badDt.frames[1].dtMs = 9999;
  assert.equal((await verifyRunTranscript(badDt, { createGuest, expectedBuildSha256: sha })).status, "clock_mismatch");

  const badNow = sClock.exportBundle();
  badNow.frames[1].nowMs = t0 + 17;
  assert.equal((await verifyRunTranscript(badNow, { createGuest, expectedBuildSha256: sha })).status, "clock_mismatch");

  const badPayloadNow = sClock.exportBundle();
  badPayloadNow.frames[1].payload.now = t0 + 99;
  assert.equal((await verifyRunTranscript(badPayloadNow, { createGuest, expectedBuildSha256: sha })).status, "clock_mismatch");

  const noSetHash = sClock.exportBundle();
  noSetHash.frames.splice(1, 0, {
    seq: 2,
    kind: "setting",
    dtMs: 0,
    nowMs: t0,
    seat: 1,
    offline: false,
    payload: { settings: { x: 1 } },
  });
  for (let i = 0; i < noSetHash.frames.length; i++) noSetHash.frames[i].seq = i + 1;
  assert.equal((await verifyRunTranscript(noSetHash, { createGuest, expectedBuildSha256: sha })).status, "settings_hash_mismatch");

  const noSetCkpt = sClock.exportBundle();
  noSetCkpt.frames.splice(1, 0, {
    seq: 2,
    kind: "setting",
    dtMs: 0,
    nowMs: t0,
    seat: 1,
    offline: false,
    payload: { settings: { x: 1 }, settingsHash: hashSettingsSync({ x: 1 }) },
  });
  for (let i = 0; i < noSetCkpt.frames.length; i++) noSetCkpt.frames[i].seq = i + 1;
  assert.equal((await verifyRunTranscript(noSetCkpt, { createGuest, expectedBuildSha256: sha })).status, "missing_checkpoint");

  // BUG-3 & F-07 part 1: __proto__, extra envelope/header keys, unsigned summary, non-array .idpack frames, empty frames: []
  const validJson = JSON.parse(exportRunJson(sClock.exportBundle()));
  const protoText = exportRunJson(sClock.exportBundle()).replace('"settings":{}', '"settings":{"__proto__":{"polluted":true}}');
  assert.throws(() => reimportRunBundle(protoText), /Forbidden|__proto__|unsafe/i);

  const extraEnv = { ...validJson, extraRoot: 1 };
  assert.throws(() => reimportRunBundle(JSON.stringify(extraEnv)), /Unexpected/);

  const extraHdr = structuredClone(validJson);
  extraHdr.header.sneaky = true;
  assert.throws(() => reimportRunBundle(JSON.stringify(extraHdr)), /Unexpected/);

  const forgedSummary = structuredClone(validJson);
  forgedSummary.summary = { ...(forgedSummary.summary || {}), score: 9999999 };
  assert.throws(() => reimportRunBundle(JSON.stringify(forgedSummary)), /mismatch|Unexpected|SHA-256/i);

  const emptyFrames = structuredClone(validJson);
  emptyFrames.frames = [];
  assert.throws(() => reimportRunBundle(JSON.stringify(emptyFrames)), /non-empty|frames/i);

  // Non-array frames inside signed .idpack
  const badPackCore = canonicalRunJson({ header: validJson.header, frames: "NOT_AN_ARRAY" });
  const badPackBytes = new TextEncoder().encode(badPackCore);
  const badPackManifest = JSON.stringify({
    envelope: "id.run-pack/v1",
    format: RUN_FORMAT,
    runId: validJson.header.runId,
    appId: validJson.header.appId,
    totalBytes: badPackBytes.length,
    totalSha256: sha256HexSync(badPackBytes),
    chunks: [{ index: 0, byteLength: badPackBytes.length, sha256: sha256HexSync(badPackBytes) }],
  });
  assert.throws(() => reimportRunBundle(new TextEncoder().encode(`IDRUNPK1\n${badPackManifest}\n${badPackCore}`)), /non-empty|frames/i);
});

test("Oracle: Iteration 3 verifier & import regressions (R2-HIGH-2, R2-HIGH-3, R2-HIGH-4, R2-MED-1..3)", async () => {
  const wasmBytes = buildSyntheticRocWasmBytes();
  const sha = await computeWasmSha256(wasmBytes);
  const createGuest = (seed) => WebWasmApp.instantiate(wasmBytes, seed);

  // R2-HIGH-2: omitted nowMs + dtMs:99999, string payload.now, missing payload.now, startedAt !== f0.nowMs
  const g0 = await createGuest(21n);
  const s0 = new RunSession({ appId: "synth-wasm", buildSha256: sha, seed: 21n, checkpointStride: 1, guest: g0 });
  const t0 = s0.header.startedAt;
  s0.start({ nowMs: t0 });
  s0.tick({ interval: 16, mode: "play", now: t0 + 16 });
  s0.end({ nowMs: t0 + 32 });

  const omitMid = s0.exportBundle();
  delete omitMid.frames[1].nowMs;
  omitMid.frames[1].dtMs = 99999;
  assert.equal((await verifyRunTranscript(omitMid, { createGuest, expectedBuildSha256: sha })).status, "clock_mismatch");

  const omitAll = s0.exportBundle();
  for (const f of omitAll.frames) delete f.nowMs;
  omitAll.frames[1].dtMs = 99999;
  assert.equal((await verifyRunTranscript(omitAll, { createGuest, expectedBuildSha256: sha })).status, "clock_mismatch");

  const strNow = s0.exportBundle();
  strNow.frames[1].payload.now = String(t0 + 16);
  assert.equal((await verifyRunTranscript(strNow, { createGuest, expectedBuildSha256: sha })).status, "clock_mismatch");

  const noPayloadNow = s0.exportBundle();
  delete noPayloadNow.frames[1].payload.now;
  assert.equal((await verifyRunTranscript(noPayloadNow, { createGuest, expectedBuildSha256: sha })).status, "clock_mismatch");

  const badStartedAt = s0.exportBundle();
  badStartedAt.header.startedAt = t0 + 1;
  assert.equal((await verifyRunTranscript(badStartedAt, { createGuest, expectedBuildSha256: sha })).status, "clock_mismatch");

  // R2-HIGH-3: signed forged summary, raw leaderboard, .idpack manifest/index, id.live.v1 tampered sha256
  const makeSigned = (mut) => {
    const core = { header: s0.header, frames: s0.frames, summary: structuredClone(s0.summary) };
    mut(core);
    return JSON.stringify({
      envelope: "id.run.export/v1",
      format: RUN_FORMAT,
      sha256: sha256HexSync(canonicalRunJson(core)),
      ...core,
    });
  };
  assert.throws(() => reimportRunBundle(makeSigned((c) => { c.summary = { replayed: true, trust: "verified", score: 999999 }; })), /replayed|verified|score/i);
  assert.throws(() => reimportRunBundle(makeSigned((c) => { c.summary = { score: 999999, records: { score: 999999 } }; })), /score/i);
  assert.throws(() => reimportRunBundle(makeSigned((c) => { c.summary.totalBytes = 1; })), /totalBytes/i);
  assert.throws(() => reimportRunBundle(makeSigned((c) => { c.summary.lifecycle = "playing"; })), /lifecycle/i);
  assert.throws(() => reimportRunBundle(makeSigned((c) => { c.summary.status = "active"; })), /status/i);
  assert.throws(() => reimportRunBundle(makeSigned((c) => { c.summary.endedAt = 123; })), /endedAt/i);

  assert.throws(() => reimportRunBundle(JSON.stringify({ format: RUN_FORMAT, header: s0.header, frames: s0.frames, leaderboard: { rank: 1 } })), /Unexpected/);
  const poolHdr = { ...s0.header, appId: "super-backroom-pool" };
  assert.ok(reimportRunBundle(JSON.stringify({ format: RUN_FORMAT, header: poolHdr, frames: s0.frames, leaderboard: { disabled: true, reason: "pool_has_no_score" } })));

  const packCore = canonicalRunJson({ header: s0.header, frames: s0.frames });
  const packBytes = new TextEncoder().encode(packCore);
  const badManifestId = JSON.stringify({
    envelope: "id.run-pack/v1", format: RUN_FORMAT, runId: "other-run-id-123", appId: s0.header.appId,
    totalBytes: packBytes.length, totalSha256: sha256HexSync(packBytes),
    chunks: [{ index: 0, byteLength: packBytes.length, sha256: sha256HexSync(packBytes) }],
  });
  assert.throws(() => reimportRunBundle(new TextEncoder().encode(`IDRUNPK1\n${badManifestId}\n${packCore}`)), /runId mismatch/);

  const badChunkIdx = JSON.stringify({
    envelope: "id.run-pack/v1", format: RUN_FORMAT, runId: s0.header.runId, appId: s0.header.appId,
    totalBytes: packBytes.length, totalSha256: sha256HexSync(packBytes),
    chunks: [{ index: 999, byteLength: packBytes.length, sha256: sha256HexSync(packBytes) }],
  });
  assert.throws(() => reimportRunBundle(new TextEncoder().encode(`IDRUNPK1\n${badChunkIdx}\n${packCore}`)), /chunk index/);

  const liveObj = { format: "id.live.v1", build: sha, hz: 25, actions: ["frame 1 0 1"], checks: ["s0"], end: "s1" };
  assert.throws(() => reimportRunBundle(JSON.stringify({ sha256: "0".repeat(64), run: liveObj })), /SHA-256 mismatch/);
  assert.ok(reimportRunBundle(JSON.stringify({ sha256: sha256HexSync(JSON.stringify(liveObj)), run: liveObj })));

  // R2-HIGH-4: unended transcript MUST NOT return verified: true
  const gUn = await createGuest(33n);
  const sUn = new RunSession({ appId: "synth-wasm", buildSha256: sha, seed: 33n, checkpointStride: 1, guest: gUn });
  sUn.start();
  sUn.input("a", { seat: 1 });
  sUn.input("b", { seat: 1 });
  const unEndedHashed = await verifyRunTranscript(sUn.exportBundle(), { createGuest, expectedBuildSha256: sha });
  assert.equal(unEndedHashed.ok, true);
  assert.equal(unEndedHashed.verified, false);
  assert.equal(unEndedHashed.status, "incomplete");

  const unEndedStripped = sUn.exportBundle();
  delete unEndedStripped.frames[1].stateHash;
  delete unEndedStripped.frames[2].stateHash;
  const unEndedMiss = await verifyRunTranscript(unEndedStripped, { createGuest, expectedBuildSha256: sha });
  assert.equal(unEndedMiss.ok, false);
  assert.equal(unEndedMiss.verified, false);
  assert.equal(unEndedMiss.status, "missing_checkpoint");

  // R2-MED-1: RunSession.start({ nowMs }) without explicit startedAt aligns header.startedAt & _lastAtMs
  const gAlign = await createGuest(9n);
  const sAlign = new RunSession({ appId: "synth-wasm", buildSha256: sha, seed: 9n, checkpointStride: 1, guest: gAlign });
  sAlign.start({ nowMs: 1000 });
  sAlign.input("x", { seat: 1 });
  sAlign.end();
  assert.equal(sAlign.header.startedAt, 1000);
  const alignRes = await verifyRunTranscript(sAlign.exportBundle(), { createGuest, expectedBuildSha256: sha });
  assert.equal(alignRes.ok, true, alignRes.error);
  assert.equal(alignRes.verified, true);

  // R2-MED-2: primitive/null/array inputs on regular guest & { text, extra } on super/sdk reducer
  const makeLogGuest = () => {
    const log = [];
    return {
      update(_seat, val) { log.push(val); },
      snapshot() { return JSON.stringify(log); },
    };
  };
  const sPrim = new RunSession({ appId: "prim-test", buildSha256: sha, seed: 1n, checkpointStride: 1, guest: makeLogGuest() });
  sPrim.start();
  sPrim.input(42);
  sPrim.input(true);
  sPrim.input(null);
  sPrim.input([1, 2]);
  sPrim.end();
  const primRes = await verifyRunTranscript(sPrim.exportBundle(), { createGuest: makeLogGuest, expectedBuildSha256: sha });
  assert.equal(primRes.ok, true, primRes.error);
  assert.equal(primRes.verified, true);

  const textObjReducer = {
    id: "text-obj",
    build: "1",
    version: 1,
    init: () => ({ seen: [] }),
    validInput: (i) => typeof i?.text === "string",
    step: (st, inp) => ({ seen: [...st.seen, inp] }),
    finished: () => false,
  };
  const sTxtObj = new RunSession({ appId: "text-obj", buildSha256: "text-obj-1", seed: 1n, checkpointStride: 1, guest: textObjReducer });
  sTxtObj.start();
  sTxtObj.input({ text: "hello", direction: 1 });
  sTxtObj.tick({ interval: 16, mode: "play", now: sTxtObj.header.startedAt + 16 });
  sTxtObj.end({ nowMs: sTxtObj.header.startedAt + 32 });
  const txtObjRes = await verifyRunTranscript(sTxtObj.exportBundle(), { createGuest: () => textObjReducer });
  assert.equal(txtObjRes.ok, true, txtObjRes.error);
  assert.equal(txtObjRes.verified, true);

  const sdkTxtRun = createRun(textObjReducer, { id: "sdk-txt-obj", seed: 1, settings: {} });
  sdkTxtRun.input({ text: "hi", extra: 1 });
  sdkTxtRun.tick();
  sdkTxtRun.end();
  const fromSdkTxt = fromSuperSdkV1(sdkTxtRun.export());
  const sdkTxtRes = await verifyRunTranscript(fromSdkTxt, { createGuest: () => textObjReducer });
  assert.equal(sdkTxtRes.ok, true, sdkTxtRes.error);
  assert.equal(sdkTxtRes.verified, true);

  // R2-MED-3: toSuperSdkV1 rejects > MAX_SAFE_INTEGER restart seed
  const sBigRestart = new RunSession({ appId: "rally", buildSha256: "rally-1", seed: 1n, guest: rallyGame });
  sBigRestart.start();
  sBigRestart.restart({ seed: 9235717715756010375n, paused: false, mode: "reinit" });
  sBigRestart.end();
  assert.throws(() => toSuperSdkV1(sBigRestart.exportBundle()), /safe integer/i);

  // Minor: RunSession.restart({ mode: "reinit" }) throws clearly when guest lacks reset()
  const sNoReset = new RunSession({ appId: "no-reset", buildSha256: sha, seed: 1n, guest: makeLogGuest() });
  sNoReset.start();
  assert.throws(() => sNoReset.restart({ mode: "reinit", seed: 2n }), /reset/);
});

test("Oracle: Iteration 4 regressions (LIVE-Attack-C, R3-MED-1/LIVE-Attack-F summary & id.live.v1, R3-MED-2/R3-BUG-3/R3-BUG-4 input bijectivity)", async () => {
  const wasmBytes = buildSyntheticRocWasmBytes();
  const sha = await computeWasmSha256(wasmBytes);

  // LIVE-Attack-C: explicit startedAt must match start({ nowMs }) exactly (both earlier and later throw)
  const sLater = new RunSession({ appId: "rally", buildSha256: "rally-1", seed: 1n, startedAt: 1000 });
  assert.throws(() => sLater.start({ nowMs: 1500 }), /Start frame nowMs must match header\.startedAt/);
  const sEarlier = new RunSession({ appId: "rally", buildSha256: "rally-1", seed: 1n, startedAt: 1000 });
  assert.throws(() => sEarlier.start({ nowMs: 900 }), /Start frame nowMs must match header\.startedAt/);
  const sExact = new RunSession({ appId: "rally", buildSha256: "rally-1", seed: 1n, startedAt: 1000 });
  sExact.start({ nowMs: 1000 });
  sExact.end({ nowMs: 1010 });
  assert.equal(sExact.frames[0].nowMs, 1000);

  // R3-MED-1 / LIVE-Attack-F: forged summary.records.score (incl. pool), summary.metric w/o endMetric, id.live.v1 sha256 & extra root keys
  const base = new RunSession({ appId: "synth-wasm", buildSha256: sha, seed: 5n, startedAt: 2000 });
  base.start({ nowMs: 2000 });
  base.end({ nowMs: 2020 });
  const signCore = (header, frames, summary) => {
    const core = { header, frames, ...(summary !== undefined ? { summary } : {}) };
    return JSON.stringify({
      envelope: "id.run.export/v1",
      format: RUN_FORMAT,
      sha256: sha256HexSync(canonicalRunJson(core)),
      ...core,
    });
  };
  assert.throws(() => reimportRunBundle(signCore(base.header, base.frames, { records: { score: 999999 } })), /records score/i);
  assert.throws(() => reimportRunBundle(signCore(base.header, base.frames, { metric: "fake_metric" })), /metric mismatch/i);
  assert.throws(() => reimportRunBundle(signCore(base.header, base.frames, { records: { app_result: { metric: "fake_metric" } } })), /metric mismatch/i);
  for (const poolId of ["pool", "super-backroom-pool"]) {
    const poolHdr = { ...base.header, appId: poolId };
    assert.throws(
      () => reimportRunBundle(JSON.stringify({ format: RUN_FORMAT, header: poolHdr, frames: base.frames, summary: { records: { score: 999 } } })),
      /Pool cannot carry summary records score/i,
    );
    assert.throws(
      () => reimportRunBundle(JSON.stringify({ format: RUN_FORMAT, header: poolHdr, frames: base.frames, summary: { records: { app_result: { score: 1 } } } })),
      /Pool cannot carry summary records score/i,
    );
  }
  // Export sanitization strips server-claimed metric & records.score when absent from end frame
  const claimedNoEnd = {
    format: RUN_FORMAT,
    header: base.header,
    frames: base.frames,
    summary: { trust: "verified", replayed: true, score: 42, metric: "pts", records: { score: 42, app_result: { score: 42, metric: "pts" } } },
  };
  const rtNoEnd = reimportRunBundle(exportRunJson(claimedNoEnd));
  assert.equal(rtNoEnd.bundle.summary.trust, "self_reported");
  assert.equal(rtNoEnd.bundle.summary.replayed, false);
  assert.equal(rtNoEnd.bundle.summary.score, undefined);
  assert.equal(rtNoEnd.bundle.summary.metric, undefined);
  assert.equal(rtNoEnd.bundle.summary.records.score, undefined);
  assert.equal(rtNoEnd.bundle.summary.records.app_result.score, undefined);
  assert.equal(rtNoEnd.bundle.summary.records.app_result.metric, undefined);
  // Real end app_result.score=10 + server metric="pts" (without endMetric) exports & reimports cleanly
  const withEndScore = new RunSession({
    appId: "synth-wasm",
    buildSha256: sha,
    seed: 5n,
    startedAt: 2000,
    getRecords: () => ({ app_result: { score: 10 } }),
  });
  withEndScore.start({ nowMs: 2000 });
  withEndScore.end({ nowMs: 2020 });
  const serverWithScoreAndMetric = {
    format: RUN_FORMAT,
    header: withEndScore.header,
    frames: withEndScore.frames,
    summary: { trust: "verified", replayed: true, score: 10, metric: "pts" },
  };
  const rtScore = reimportRunBundle(exportRunJson(serverWithScoreAndMetric));
  assert.equal(rtScore.bundle.summary.score, 10);
  assert.equal(rtScore.bundle.summary.metric, undefined);
  const rtPack = reimportRunBundle(exportRunPack(serverWithScoreAndMetric));
  assert.equal(rtPack.bundle.summary.score, 10);
  assert.equal(rtPack.bundle.summary.metric, undefined);

  // id.live.v1 requires sha256 and exact root keys { sha256, run }
  const liveObj = { format: "id.live.v1", build: sha, hz: 25, actions: ["frame 1 0 1"], checks: ["s0"], end: "s1" };
  const liveSha = sha256HexSync(JSON.stringify(liveObj));
  assert.throws(() => reimportRunBundle(JSON.stringify({ run: liveObj })), /sha256/i);
  assert.throws(() => reimportRunBundle(JSON.stringify({ sha256: liveSha, run: liveObj, leaderboard: { rank: 1 } })), /Unexpected id\.live\.v1 root field/);
  assert.ok(reimportRunBundle(JSON.stringify({ sha256: liveSha, run: liveObj })));

  // R3-MED-2 / R3-BUG-3 / R3-BUG-4: zero input/replay collisions across non-SDK, _sdkObjectInput, and fromSuperSdkV1
  const makeLogGuest = () => {
    const log = [];
    return {
      update(_seat, val) { log.push(val); },
      snapshot() { return JSON.stringify(log); },
    };
  };
  const sNonSdk = new RunSession({ appId: "non-sdk-bij", buildSha256: sha, seed: 1n, checkpointStride: 1, guest: makeLogGuest() });
  sNonSdk.start();
  sNonSdk.input({ value: 42 });
  sNonSdk.input({ value: 42, actorType: "human" });
  sNonSdk.input(42);
  sNonSdk.input(42, { actorType: "human" });
  sNonSdk.input(true);
  sNonSdk.input([1, 2]);
  sNonSdk.input(null);
  sNonSdk.input({ text: "hi", extra: 1 });
  sNonSdk.input({ __idRunRaw: "value", value: 99 });
  sNonSdk.end();
  const nonSdkRes = await verifyRunTranscript(sNonSdk.exportBundle(), { createGuest: makeLogGuest, expectedBuildSha256: sha });
  assert.equal(nonSdkRes.ok, true, nonSdkRes.error);
  assert.equal(nonSdkRes.verified, true);

  const permissiveReducer = {
    id: "perm-sdk",
    build: "1",
    version: 1,
    init: () => ({ seen: [] }),
    step: (st, inp) => ({ seen: [...st.seen, inp] }),
    finished: () => false,
  };
  const sSdk = new RunSession({ appId: "perm-sdk", buildSha256: "perm-sdk-1", seed: 1n, checkpointStride: 1, guest: permissiveReducer });
  sSdk.start();
  const tSdk = sSdk.header.startedAt;
  const sdkInputs = [
    42,
    true,
    [1, 2],
    null,
    "hello",
    '{"direction":1}',
    { text: '{"direction":1}' },
    { text: '{"direction":1}', actorType: "human" },
    { value: 42 },
    { __idRunRaw: "string", text: "literal" },
  ];
  sdkInputs.forEach((inp, idx) => {
    sSdk.input(inp, { nowMs: tSdk + idx * 20 + 1 });
    sSdk.tick({ interval: 16, mode: "play", now: tSdk + idx * 20 + 16 });
  });
  sSdk.end({ nowMs: tSdk + sdkInputs.length * 20 + 20 });
  const sdkRes = await verifyRunTranscript(sSdk.exportBundle(), { createGuest: () => permissiveReducer });
  assert.equal(sdkRes.ok, true, sdkRes.error);
  assert.equal(sdkRes.verified, true);

  const sdkFromV1 = createRun(permissiveReducer, { id: "perm-from-v1", seed: 1, settings: {} });
  sdkFromV1.input({ text: '{"direction":1}' });
  sdkFromV1.tick();
  sdkFromV1.input({ text: "hi", extra: 1 });
  sdkFromV1.tick();
  sdkFromV1.end();
  const fromV1Res = await verifyRunTranscript(fromSuperSdkV1(sdkFromV1.export()), { createGuest: () => permissiveReducer });
  assert.equal(fromV1Res.ok, true, fromV1Res.error);
  assert.equal(fromV1Res.verified, true);
});

test("Oracle: Iteration 5 regressions (R4-HIGH-1 exports, summary.records.metric, R4-MED-1/2 __idRunRaw & actorType, R4-LOW-2/3, fromSuperSdkV1 __idRunRaw)", async () => {
  const wasmBytes = buildSyntheticRocWasmBytes();
  const sha = await computeWasmSha256(wasmBytes);

  // R4-HIGH-1: exportRunJson / exportRunPack / exportStandaloneReplayHtml -> reimportRunBundle on real rally (30 ticks)
  const sRally30 = new RunSession({
    appId: "rally",
    buildSha256: "rally-1",
    seed: 11n,
    settings: { hz: 60 },
    guest: rallyGame,
  });
  sRally30.start();
  const t0 = sRally30.header.startedAt;
  sRally30.input({ direction: 1 }, { nowMs: t0 + 1 });
  for (let i = 1; i <= 30; i++) {
    sRally30.tick({ interval: 16, mode: "play", now: t0 + i * 16 });
  }
  sRally30.end({ nowMs: t0 + 30 * 16 + 10 });
  for (const [name, fn] of [
    ["json", exportRunJson],
    ["pack", exportRunPack],
    ["html", exportStandaloneReplayHtml],
  ]) {
    const rt = reimportRunBundle(fn(sRally30.exportBundle()));
    assert.equal(rt.bundle.summary.trust, undefined, `${name} trust`);
    assert.equal(rt.bundle.summary.replayed, undefined, `${name} replayed`);
    assert.equal(rt.bundle.summary.records?.score, undefined, `${name} unbacked records.score stripped`);
    const vr = await verifyRunTranscript(rt.bundle, { createGuest: () => rallyGame, expectedBuildSha256: "rally-1" });
    assert.equal(vr.ok, true, `${name} verify failed: ${vr.error}`);
    assert.equal(vr.verified, true, `${name} verified`);
  }

  // R4-HIGH-1: custom records().score = 42 & records().metric = "pts" export & reimport cleanly
  const sCustom = new RunSession({
    appId: "custom-rec",
    buildSha256: sha,
    seed: 3n,
    getRecords: () => ({ score: 42, metric: "pts" }),
  });
  sCustom.start();
  sCustom.end();
  for (const fn of [exportRunJson, exportRunPack, exportStandaloneReplayHtml]) {
    const rt = reimportRunBundle(fn(sCustom.exportBundle()));
    assert.equal(rt.bundle.summary.records?.score, undefined);
    assert.equal(rt.bundle.summary.records?.metric, undefined);
    assert.equal(rt.bundle.summary.trust, undefined);
  }

  // R4-HIGH-1: pool and super-backroom-pool s.exportBundle() with records.score/metric export cleanly
  for (const poolId of ["pool", "super-backroom-pool"]) {
    const sPool = new RunSession({
      appId: poolId,
      buildSha256: sha,
      seed: 4n,
      getRecords: () => ({ score: 0, metric: "pts" }),
    });
    sPool.start();
    sPool.end();
    for (const fn of [exportRunJson, exportRunPack, exportStandaloneReplayHtml]) {
      const rt = reimportRunBundle(fn(sPool.exportBundle()));
      assert.equal(rt.bundle.summary.records?.score, undefined);
      assert.equal(rt.bundle.summary.records?.metric, undefined);
    }
  }

  // summary.records.metric: forged rejected on non-pool w/o endMetric and on pool/super-backroom-pool
  const base = new RunSession({ appId: "synth-wasm", buildSha256: sha, seed: 5n, startedAt: 2000 });
  base.start({ nowMs: 2000 });
  base.end({ nowMs: 2020 });
  const signCore = (header, frames, summary) => {
    const core = { header, frames, ...(summary !== undefined ? { summary } : {}) };
    return JSON.stringify({
      envelope: "id.run.export/v1",
      format: RUN_FORMAT,
      sha256: sha256HexSync(canonicalRunJson(core)),
      ...core,
    });
  };
  assert.throws(
    () => reimportRunBundle(signCore(base.header, base.frames, { records: { metric: "fake" } })),
    /records metric mismatch/i,
  );
  assert.throws(
    () => reimportRunBundle(signCore(base.header, base.frames, { records: { metric: "" } })),
    /records metric mismatch/i,
  );
  for (const poolId of ["pool", "super-backroom-pool"]) {
    const poolHdr = { ...base.header, appId: poolId };
    assert.throws(
      () => reimportRunBundle(JSON.stringify({ format: RUN_FORMAT, header: poolHdr, frames: base.frames, summary: { records: { metric: "pts" } } })),
      /Pool cannot carry summary records metric/i,
    );
  }

  // R4-MED-1: non-SDK plain objects with BOTH own __idRunRaw and string text verify identically
  const makeLogGuest = () => {
    const log = [];
    return {
      update(_seat, val) { log.push(val); },
      snapshot() { return JSON.stringify(log); },
    };
  };
  for (const rawInput of [
    { __idRunRaw: "string", text: "hi" },
    { __idRunRaw: "value", text: "hi" },
    { __idRunRaw: "foo", text: "hi" },
    { __idRunRaw: "object", text: "hi" },
  ]) {
    const sRaw = new RunSession({ appId: "non-sdk-r4m1", buildSha256: sha, seed: 1n, checkpointStride: 1, guest: makeLogGuest() });
    sRaw.start();
    sRaw.input(rawInput);
    sRaw.end();
    const res = await verifyRunTranscript(sRaw.exportBundle(), { createGuest: makeLogGuest, expectedBuildSha256: sha });
    assert.equal(res.ok, true, `${JSON.stringify(rawInput)}: ${res.error}`);
    assert.equal(res.verified, true, JSON.stringify(rawInput));
  }
  const strOnlyGuest = {
    last: "",
    update(_seat, val) {
      if (typeof val !== "string") throw new Error("expected string got " + typeof val);
      this.last = val;
    },
    snapshot() { return JSON.stringify(this.last); },
  };
  const sStrOnly = new RunSession({ appId: "str-only", buildSha256: sha, seed: 1n, checkpointStride: 1, guest: strOnlyGuest });
  sStrOnly.start();
  assert.throws(() => sStrOnly.input({ __idRunRaw: "string", text: "hi" }), /expected string got object/);
  assert.equal(sStrOnly.summary.updates, 0);

  // R4-MED-2: options-arg actorType/aiMode never pollutes plain-object guest payloads
  const sRallyActor = new RunSession({ appId: "rally", buildSha256: "rally-1", seed: 7n, guest: rallyGame });
  sRallyActor.start();
  const ta = sRallyActor.header.startedAt;
  sRallyActor.input({ direction: 1 }, { actorType: "human", aiMode: "local", nowMs: ta + 1 });
  sRallyActor.tick({ interval: 16, mode: "play", now: ta + 16 });
  sRallyActor.end({ nowMs: ta + 32 });
  const rActorRes = await verifyRunTranscript(sRallyActor.exportBundle(), { createGuest: () => rallyGame, expectedBuildSha256: "rally-1" });
  assert.equal(rActorRes.ok, true, rActorRes.error);
  assert.equal(rActorRes.verified, true);

  const permissiveReducer = {
    id: "perm-sdk-r4",
    build: "1",
    version: 1,
    init: () => ({ seen: [] }),
    step: (st, inp) => ({ seen: [...st.seen, inp] }),
    finished: () => false,
  };
  const sSdkActor = new RunSession({ appId: "perm-sdk-r4", buildSha256: "perm-sdk-r4-1", seed: 1n, checkpointStride: 1, guest: permissiveReducer });
  sSdkActor.start();
  const ts = sSdkActor.header.startedAt;
  const sdkCases = [
    [{ move: "up" }, { actorType: "human", aiMode: "easy" }],
    [{ a: 1, actorType: "ai" }, { actorType: "human" }],
    [{ text: "hello" }, { actorType: "human" }],
    [{ __idRunRaw: "string", text: "lit" }, { actorType: "human" }],
  ];
  sdkCases.forEach(([inp, opts], idx) => {
    sSdkActor.input(inp, { ...opts, nowMs: ts + idx * 20 + 1 });
    sSdkActor.tick({ interval: 16, mode: "play", now: ts + idx * 20 + 16 });
  });
  sSdkActor.end({ nowMs: ts + sdkCases.length * 20 + 20 });
  const sdkActorRes = await verifyRunTranscript(sSdkActor.exportBundle(), { createGuest: () => permissiveReducer });
  assert.equal(sdkActorRes.ok, true, sdkActorRes.error);
  assert.equal(sdkActorRes.verified, true);

  const sNonSdkActor = new RunSession({ appId: "non-sdk-actor", buildSha256: sha, seed: 1n, checkpointStride: 1, guest: makeLogGuest() });
  sNonSdkActor.start();
  sNonSdkActor.input({ value: 42 }, { actorType: "human" });
  sNonSdkActor.input({ a: 1 }, { actorType: "human" });
  sNonSdkActor.input({ a: 1, actorType: "ai" }, { actorType: "human", aiMode: "club" });
  sNonSdkActor.input({ __idRunRaw: "value", text: "hi", value: 99 }, { actorType: "human" });
  sNonSdkActor.end();
  const nonSdkActorRes = await verifyRunTranscript(sNonSdkActor.exportBundle(), { createGuest: makeLogGuest, expectedBuildSha256: sha });
  assert.equal(nonSdkActorRes.ok, true, nonSdkActorRes.error);
  assert.equal(nonSdkActorRes.verified, true);
  // Ensure literal actorType: "ai" was preserved on replay without overwrite
  assert.equal(sNonSdkActor.frames[3].payload.__idRunRaw, "object");
  assert.equal(sNonSdkActor.frames[3].payload.value.actorType, "ai");
  assert.equal(sNonSdkActor.frames[3].payload.actorType, "human");
  assert.equal(sNonSdkActor.frames[3].payload.aiMode, "club");

  // Close auditor survivor (R3-MED-2-fromSuperSdkV1-escape): own-__idRunRaw objects in fromSuperSdkV1
  const sdkEsc = createRun(permissiveReducer, { id: "perm-esc-v1", seed: 1, settings: {} });
  sdkEsc.input({ __idRunRaw: "string", text: "fake" });
  sdkEsc.tick();
  sdkEsc.input({ __idRunRaw: "value", value: 999 });
  sdkEsc.tick();
  sdkEsc.end();
  const convertedEsc = fromSuperSdkV1(sdkEsc.export());
  assert.equal(convertedEsc.frames[1].payload.__idRunRaw, "object");
  assert.deepEqual(convertedEsc.frames[1].payload.value, { __idRunRaw: "string", text: "fake" });
  const escRes = await verifyRunTranscript(convertedEsc, { createGuest: () => permissiveReducer });
  assert.equal(escRes.ok, true, escRes.error);
  assert.equal(escRes.verified, true);

  // R4-LOW-2: invalid input(undefined, { apply: false }) throws BEFORE incrementing updates/frames
  const sLow2 = new RunSession({ appId: "synth-wasm", buildSha256: sha, seed: 1n, startedAt: 1000 });
  sLow2.start({ nowMs: 1000 });
  assert.throws(() => sLow2.input(undefined, { apply: false }), /Expected plain JSON data/);
  assert.equal(sLow2.summary.updates, 0);
  assert.equal(sLow2.frames.length, 1);
  assert.equal(sLow2.frames.filter((f) => f.kind === "input").length, 0);

  // R4-LOW-3: malformed __idRunRaw tags rejected on reimport; valid metadata wrappers accepted
  const makeInputBundle = (payload) => {
    const start = base.frames[0];
    const inputFrame = { seq: 2, kind: "input", dtMs: 10, nowMs: 2010, seat: 1, offline: false, payload };
    const end = { ...base.frames[1], seq: 3, dtMs: 10, nowMs: 2020 };
    return JSON.stringify({ format: RUN_FORMAT, header: base.header, frames: [start, inputFrame, end] });
  };
  for (const badPayload of [
    { __idRunRaw: "value" },
    { __idRunRaw: "value", value: 99, extra: 1 },
    { __idRunRaw: "string", text: 123 },
    { __idRunRaw: "object", value: 42 },
    { __idRunRaw: "object", value: {}, extra: 1 },
    { __idRunRaw: "bogus" },
    { __idRunRaw: "value", value: 1, actorType: 123 },
    { __idRunRaw: "string", text: "ok", aiMode: 9 },
  ]) {
    assert.throws(
      () => reimportRunBundle(makeInputBundle(badPayload)),
      /__idRunRaw/i,
      `Expected reject for ${JSON.stringify(badPayload)}`,
    );
  }
  assert.ok(reimportRunBundle(makeInputBundle({ __idRunRaw: "value", value: 99, actorType: "human", aiMode: "local" })));
  assert.ok(reimportRunBundle(makeInputBundle({ __idRunRaw: "string", text: "ok", actorType: "human" })));
  assert.ok(reimportRunBundle(makeInputBundle({ __idRunRaw: "object", value: { k: 1 }, aiMode: "club" })));
});

test("Oracle: Iteration 6 schema regressions (R5-CHAL2-VERIFY-RAW, R5-LOW-1 input pre-validation, R5-LOW-3 records metric typing)", async () => {
  // R5-CHAL2-VERIFY-RAW: verifyRunTranscript rejects tampered __idRunRaw wrappers even when stateHash matches guest
  const acceptAnyGuest = () => ({
    state: [],
    update(_seat, val) { this.state.push(val); },
    snapshot() { return JSON.stringify(this.state); },
  });
  const mkRawBundle = (payload, withMatchingHash = true) => {
    const g = acceptAnyGuest();
    const s = new RunSession({ appId: "raw-chk", buildSha256: "b".repeat(64), seed: 1n, startedAt: 5000, guest: g, checkpointStride: 1 });
    s.start({ nowMs: 5000 });
    g.update(1, payload);
    const snapHash = sha256HexSync(g.snapshot());
    const start = s.frames[0];
    const input = { seq: 2, kind: "input", dtMs: 10, nowMs: 5010, seat: 1, offline: false, payload, ...(withMatchingHash ? { stateHash: snapHash } : {}) };
    const end = { seq: 3, kind: "end", dtMs: 10, nowMs: 5020, seat: 1, offline: false, payload: { reason: "complete" }, ...(withMatchingHash ? { stateHash: snapHash } : {}) };
    return { format: RUN_FORMAT, header: s.header, frames: [start, input, end] };
  };
  for (const badPayload of [
    { __idRunRaw: "bogus", extra: 1 },
    { __idRunRaw: "value" },
    { __idRunRaw: "value", value: 99, extra: 1 },
    { __idRunRaw: "string", text: 123 },
    { __idRunRaw: "object", value: null },
    { __idRunRaw: "object", value: [] },
    { __idRunRaw: "object", value: {}, extra: 1 },
    { __idRunRaw: "value", value: 1, actorType: null },
    { __idRunRaw: "string", text: "ok", aiMode: 9 },
    null,
    "not-an-object",
  ]) {
    const bundle = mkRawBundle(badPayload);
    const resDirect = await verifyRunTranscript(bundle, { createGuest: acceptAnyGuest });
    assert.equal(resDirect.ok, false, `verifyRunTranscript(with guest) must reject ${JSON.stringify(badPayload)}`);
    assert.equal(resDirect.verified, false);
    assert.equal(resDirect.status, "invalid_payload");
    const resStruct = await verifyRunTranscript(bundle);
    assert.equal(resStruct.ok, false, `verifyRunTranscript(structural) must reject ${JSON.stringify(badPayload)}`);
    assert.equal(resStruct.status, "invalid_payload");
  }

  // R5-LOW-1: RunSession.input validates nowMs (safe int, monotonic) and coerces actorType/aiMode before guest.update/_updates/_advanceClock
  let guestCalls = 0;
  const spyGuest = {
    update() { guestCalls++; },
    snapshot() { return JSON.stringify({ n: guestCalls }); },
  };
  const sLow1 = new RunSession({ appId: "low1", buildSha256: "c".repeat(64), seed: 1n, startedAt: 1000, guest: spyGuest });
  sLow1.start({ nowMs: 1000 });
  const badInputOpts = [
    { nowMs: -1 },
    { nowMs: Number.NaN },
    { nowMs: 1.5 },
    { nowMs: Number.POSITIVE_INFINITY },
    { nowMs: 999 },
    { actorType: { toString() { throw new Error("bad actorType"); } } },
    { aiMode: Object.create(null) },
  ];
  for (const opts of badInputOpts) {
    assert.throws(() => sLow1.input("go", opts));
    assert.equal(guestCalls, 0, `guest.update must not run for ${Object.keys(opts)[0]}`);
    assert.equal(sLow1.summary.updates, 0);
    assert.equal(sLow1.frames.length, 1);
    assert.equal(sLow1._lastAtMs, 1000);
  }
  const sBadClock = new RunSession({ appId: "low1-clk", buildSha256: "c".repeat(64), seed: 1n, startedAt: 1000, clock: () => -5, guest: spyGuest });
  sBadClock.start({ nowMs: 1000 });
  assert.throws(() => sBadClock.input("go"), /Invalid clock timestamp/);
  assert.equal(guestCalls, 0);
  assert.equal(sBadClock.summary.updates, 0);
  assert.equal(sBadClock.frames.length, 1);

  // R5-LOW-3: validateBundleSummary rejects non-string summary.records.metric and summary.records.app_result.metric
  const sLow3 = new RunSession({ appId: "rally", buildSha256: "rally-1", seed: 3n, startedAt: 2000, guest: rallyGame });
  sLow3.start({ nowMs: 2000 });
  sLow3.tick({ interval: 16, mode: "play", now: 2016 });
  sLow3.end({ nowMs: 2032 });
  const baseLow3 = sLow3.exportBundle();
  for (const badMetric of [123, true, {}, []]) {
    const withRecMetric = JSON.stringify({
      ...baseLow3,
      summary: { ...baseLow3.summary, records: { metric: badMetric } },
    });
    assert.throws(() => reimportRunBundle(withRecMetric), /Invalid summary records metric/i);
    const withRecAppMetric = JSON.stringify({
      ...baseLow3,
      summary: { ...baseLow3.summary, records: { app_result: { metric: badMetric } } },
    });
    assert.throws(() => reimportRunBundle(withRecAppMetric), /Invalid summary records metric/i);
  }
});


test("super/sdk v1 round trip keeps rally inputs that carry actorType and aiMode", async () => {
  // Oracle: the same rally run recorded by the SDK. Its frame states feed the
  // id.run -> super/sdk conversion, and the converted run must re-simulate.
  const settings = { hz: 60, mode: "practice" };
  const session = new RunSession({ appId: "rally", buildSha256: "rally-1", modeRoot: "super", seed: 77n, settings, guest: rallyGame, clock: () => 100 });
  session.start();
  session.input({ direction: 1 }, { actorType: "ai", aiMode: "easy" });
  session.tick({ interval: 16, mode: "play", now: 116 });
  session.input({ target: 300 }, { actorType: "ai" });
  session.end();
  const sdkRun = createRun(rallyGame, { id: "rally-actor", clock: () => 100, seed: 77, settings });
  sdkRun.input({ direction: 1 });
  sdkRun.tick();
  sdkRun.input({ target: 300 });
  sdkRun.end();
  const states = sdkRun.export().frames.map((f) => f.state);
  const sdk = toSuperSdkV1(session.exportBundle(), (f) => states[f.seq - 1]);
  assert.deepEqual(sdk.frames.filter((f) => f.type === "input").map((f) => f.data), [{ direction: 1 }, { target: 300 }]);
  const back = fromSuperSdkV1(sdk);
  assert.deepEqual(back.frames.filter((f) => f.kind === "input").map((f) => f.payload), [{ direction: 1 }, { target: 300 }]);
  const verified = await verifyRunTranscript(back, { createGuest: () => rallyGame });
  assert.equal(verified.status, "verified", verified.error);
  // Raw values unwrap to what the game received, and every payload comes back
  // as recorded apart from the actor notes on wrapped values.
  const raw = new RunSession({ appId: "raw", seed: 1n, clock: () => 100 });
  raw.start();
  raw.input("left", { actorType: "ai" });
  raw.input(7);
  raw.input({ __idRunRaw: "own", n: 1 });
  raw.end();
  const recorded = raw.exportBundle();
  const rawSdk = toSuperSdkV1(recorded);
  assert.deepEqual(rawSdk.frames.filter((f) => f.type === "input").map((f) => f.data),
    [{ text: "left", actorType: "ai" }, 7, { __idRunRaw: "own", n: 1 }]);
  assert.deepEqual(fromSuperSdkV1(rawSdk).frames.filter((f) => f.kind === "input").map((f) => f.payload),
    recorded.frames.filter((f) => f.kind === "input").map((f) => f.payload));
});
