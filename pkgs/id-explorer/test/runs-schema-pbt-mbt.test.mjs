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
