// Replay tests for `../web/run-replay.mjs` over the `WebWasmApp` surface
// (`../ABI.md`, 14 `web_*` exports); guest snapshots and replay frames stay
// opaque UTF-8 payloads per `../ABI.md` and `../../roc-world/ABI.md`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  DEFAULT_MAX_BYTES,
  GAME_RUN_SCHEMA,
  GameRunRecorder,
  VALID_PERSISTENCE_HINTS,
  canonicalJson,
  sha256Hex,
  verifyGameRunReplay,
} from "../web/run-replay.mjs";
import * as liveSession from "../web/live-session.mjs";

const BUILD_SHA = "a".repeat(64);
const OTHER_BUILD_SHA = "b".repeat(64);

/**
 * Deterministic stateful dungeon/duel test guest matching the `WebWasmApp`
 * surface (`snapshot()`, `update(playerId, command)`, `records()`).
 * Uses pure integer math (SplitMix64-inspired BigInt step) so runs are
 * bit-for-bit identical across fresh instantiations of the same seed.
 */
function createDeterministicGuest(seed = 0n, { omitHint = false } = {}) {
  let rng = BigInt(seed) & ((1n << 64n) - 1n);
  const nextRand = (bound) => {
    rng = (rng + 0x9e3779b97f4a7c15n) & ((1n << 64n) - 1n);
    let z = rng;
    z = ((z ^ (z >> 30n)) * 0xbf58476d1ce4e5b9n) & ((1n << 64n) - 1n);
    z = ((z ^ (z >> 27n)) * 0x94d049bb133111ebn) & ((1n << 64n) - 1n);
    z = (z ^ (z >> 31n)) & ((1n << 64n) - 1n);
    return Number(z % BigInt(bound));
  };

  let tick = 0;
  let seq = 0;
  let floor = 1;
  let x = nextRand(10);
  let y = nextRand(10);
  let score = 0;
  let outcome = "in_progress";
  let milestone = false;
  let lastPlayer = 1;
  let lastCmd = "";
  const seenPlayers = new Set(["p1"]);

  const persistenceHint = () => {
    if (omitHint) return undefined;
    return floor >= 2 ? "pinned_permanent" : "auto_saved";
  };

  return {
    update(playerId, command) {
      seq += 1;
      lastPlayer = playerId;
      lastCmd = command;
      milestone = false;

      if (playerId >= 1) {
        seenPlayers.add(`p${playerId}`);
      }

      if (command === "north") {
        tick += 1;
        y += 1;
        score += 10 + nextRand(5);
      } else if (command === "east") {
        tick += 1;
        x += 1;
        score += 15 + playerId;
      } else if (command === "descend") {
        tick += 2;
        floor += 1;
        score += 100 * floor;
        milestone = true;
      } else if (command === "finish") {
        tick += 1;
        outcome = "victory";
        milestone = true;
      } else if (command.startsWith("{")) {
        const evt = JSON.parse(command);
        if (evt.cap === "time.tick") {
          tick += 1;
        }
      }
    },

    snapshot() {
      return canonicalJson({
        floor,
        lastCmd,
        lastPlayer,
        outcome,
        rng: rng.toString(),
        score,
        seq,
        tick,
        x,
        y,
      });
    },

    records() {
      const base = {
        run_schema: GAME_RUN_SCHEMA,
        seed: BigInt(seed).toString(),
        tick,
        seq,
        floor,
        score,
        autosave_milestone: milestone,
        app_result: {
          app_id: "rogue-fov-dungeon",
          result_kind: "completion",
          metric: "score",
          cohort: "default",
          provenance: "self_reported",
          leaderboard_eligible: true,
          players: [...seenPlayers],
          outcome,
          score,
          summary: `floor=${floor} score=${score}`,
        },
        graph_proposal: canonicalJson({
          operations: [
            {
              op: "property",
              subject: "id.run/v1:rogue-fov-dungeon:test",
              key: "floor",
              value: floor,
            },
          ],
        }),
      };
      const hint = persistenceHint();
      if (hint !== undefined) {
        base.persistence_hint = hint;
      }
      return base;
    },
  };
}

async function reSignRun(run) {
  const sha256 = await sha256Hex(canonicalJson(run));
  return canonicalJson({ sha256, run });
}

test("canonicalJson sorts keys deterministically and sha256Hex matches NIST vectors", async () => {
  assert.equal(
    canonicalJson({ z: 1, a: { d: true, b: [3, undefined, -0] }, m: undefined }),
    '{"a":{"b":[3,null,0],"d":true},"z":1}',
  );
  assert.throws(() => canonicalJson(undefined), TypeError);
  assert.throws(() => canonicalJson(1n), TypeError);
  const circular = {};
  circular.self = circular;
  assert.throws(() => canonicalJson(circular), TypeError);

  assert.equal(
    await sha256Hex(""),
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
  );
  assert.equal(
    await sha256Hex("abc"),
    "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
  );
  assert.equal(
    await sha256Hex(new TextEncoder().encode("abc")),
    "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
  );
  assert.deepEqual(
    [...VALID_PERSISTENCE_HINTS].sort(),
    ["auto_saved", "ephemeral", "pinned_permanent"],
  );
});

test("GameRunRecorder constructor and lifecycle bounds reject invalid inputs", async () => {
  assert.throws(() => new GameRunRecorder({ appId: "", buildSha256: BUILD_SHA }), TypeError);
  assert.throws(() => new GameRunRecorder({ appId: "demo", buildSha256: "   " }), TypeError);
  assert.throws(
    () => new GameRunRecorder({ appId: "demo", buildSha256: BUILD_SHA, keyframeInterval: 0 }),
    RangeError,
  );
  assert.throws(
    () => new GameRunRecorder({ appId: "demo", buildSha256: BUILD_SHA, maxActions: 0 }),
    RangeError,
  );
  assert.throws(
    () => new GameRunRecorder({ appId: "demo", buildSha256: BUILD_SHA, seed: -1n }),
    RangeError,
  );

  const rec = new GameRunRecorder({
    appId: "rogue-fov-dungeon",
    buildSha256: BUILD_SHA,
    maxActions: 2,
  });
  const guest = createDeterministicGuest(7n);
  await assert.rejects(() => rec.recordAction(guest, "north"), /must be called first/);
  await assert.rejects(() => rec.exportRunBundle(), /must be called first/);

  await rec.start(guest);
  await assert.rejects(() => rec.start(guest), /already been started/);
  await rec.recordAction(guest, "north", { tick: 5 });
  await assert.rejects(
    () => rec.recordAction(guest, "east", { tick: 4 }),
    /Monotonic tick regression/,
  );
  await rec.recordAction(guest, "east", { tick: 5 });
  await assert.rejects(() => rec.recordAction(guest, "north", { tick: 6 }), /Action limit/);

  // Invalid persistence_hint and empty snapshot fail closed in start()
  const badHintRec = new GameRunRecorder({ appId: "demo", buildSha256: BUILD_SHA });
  await assert.rejects(
    () =>
      badHintRec.start({
        snapshot: () => '{"ok":1}',
        update() {},
        records: () => ({ persistence_hint: "autosaved" }),
      }),
    /Invalid persistence_hint/,
  );

  const emptySnapRec = new GameRunRecorder({ appId: "demo", buildSha256: BUILD_SHA });
  await assert.rejects(
    () =>
      emptySnapRec.start({
        snapshot: () => "",
        update() {},
        records: () => ({}),
      }),
    /empty initial snapshot/i,
  );

  // maxBytes enforced on exportRunBundle()
  const tinyRec = new GameRunRecorder({
    appId: "rogue-fov-dungeon",
    buildSha256: BUILD_SHA,
    maxBytes: 64,
  });
  await tinyRec.start(createDeterministicGuest(1n));
  await assert.rejects(() => tinyRec.exportRunBundle(), /exceeds maxBytes/);
});

test("round-trip recording, milestone auto-keyframes, host events, and independent verification PASS", async () => {
  const seed = 424242n;
  const guest = createDeterministicGuest(seed);
  const recorder = new GameRunRecorder({
    appId: "rogue-fov-dungeon",
    buildSha256: BUILD_SHA,
    seed,
    keyframeInterval: 4,
  });

  const started = await recorder.start(guest);
  assert.equal(started.persistenceHint, "auto_saved");
  assert.equal(started.initialStateSha256.length, 64);

  // seq 0: cadence keyframe (0 % 4 === 0)
  const s0 = await recorder.recordAction(guest, "north", { dtMs: 100 });
  assert.equal(s0.seq, 0);
  assert.equal(s0.keyframeEmitted, true);
  assert.equal(s0.milestone, false);

  // seq 1: regular non-keyframe step by player 2
  const s1 = await recorder.recordAction(guest, "east", { actorId: "p2", dtMs: 50 });
  assert.equal(s1.seq, 1);
  assert.equal(s1.keyframeEmitted, false);

  // seq 2: milestone auto-keyframe (descend -> floor 2 -> pinned_permanent)
  const s2 = await recorder.recordAction(guest, "descend", { dtMs: 250 });
  assert.equal(s2.seq, 2);
  assert.equal(s2.keyframeEmitted, true);
  assert.equal(s2.milestone, true);

  // seq 3: host time.tick event via observeStep (caller applied update(0, ...))
  const hostCmd = JSON.stringify({ cap: "time.tick", interval: 33 });
  guest.update(0, hostCmd);
  const s3 = await recorder.observeStep(guest, hostCmd, {
    actorId: "host",
    kind: "host_event",
    dtMs: 33,
    forceKeyframe: true,
  });
  assert.equal(s3.seq, 3);
  assert.equal(s3.keyframeEmitted, true);

  // seq 4: cadence keyframe (4 % 4 === 0) + milestone finish
  const s4 = await recorder.recordAction(guest, "finish", { dtMs: 80 });
  assert.equal(s4.seq, 4);
  assert.equal(s4.keyframeEmitted, true);
  assert.equal(s4.milestone, true);

  const bundleText = await recorder.exportRunBundle();
  const parsed = JSON.parse(bundleText);
  assert.equal(parsed.run.schema, GAME_RUN_SCHEMA);
  assert.equal(parsed.run.seed, "424242");
  assert.equal(parsed.run.persistence_hint, "pinned_permanent");
  assert.equal(parsed.run.actions.length, 5);
  assert.deepEqual(
    parsed.run.keyframes.map((k) => k.seq),
    [0, 2, 3, 4],
  );

  const verdict = await verifyGameRunReplay(bundleText, BUILD_SHA, (s) =>
    createDeterministicGuest(s),
  );
  assert.equal(verdict.ok, true);
  assert.equal(verdict.actionsVerified, 5);
  assert.equal(verdict.keyframesVerified, 4);
  assert.equal(verdict.persistenceHint, "pinned_permanent");
  assert.equal(verdict.appResult.outcome, "victory");
  assert.deepEqual(verdict.appResult.players, ["p1", "p2"]);
  assert.equal(typeof verdict.graphProposal, "string");
});

test("supports full u64 seeds above MAX_SAFE_INTEGER, zero-action runs, and default auto_saved hint", async () => {
  const maxU64 = (1n << 64n) - 1n;
  const guest = createDeterministicGuest(maxU64, { omitHint: true });
  const recorder = new GameRunRecorder({
    appId: "rogue-fov-dungeon",
    buildSha256: BUILD_SHA,
    seed: maxU64,
  });
  const started = await recorder.start(guest);
  assert.equal(started.persistenceHint, "auto_saved");

  const emptyBundle = await recorder.exportRunBundle();
  let observedSeed = null;
  const res = await verifyGameRunReplay(emptyBundle, BUILD_SHA, (s) => {
    observedSeed = s;
    return createDeterministicGuest(s, { omitHint: true });
  });
  assert.equal(res.ok, true);
  assert.equal(observedSeed, maxU64);
  assert.equal(res.actionsVerified, 0);
  assert.equal(res.keyframesVerified, 0);
  assert.equal(res.persistenceHint, "auto_saved");
});

test("rejects every tamper vector cleanly with ok: false", async () => {
  const seed = 99n;
  const guest = createDeterministicGuest(seed);
  const recorder = new GameRunRecorder({
    appId: "rogue-fov-dungeon",
    buildSha256: BUILD_SHA,
    seed,
    keyframeInterval: 2,
  });
  await recorder.start(guest);
  await recorder.recordAction(guest, "north", { dtMs: 20 });
  await recorder.recordAction(guest, "east", { dtMs: 20 });
  await recorder.recordAction(guest, "descend", { dtMs: 40 });
  const validBundle = await recorder.exportRunBundle();
  const baseEnvelope = JSON.parse(validBundle);
  const cloneRun = () => JSON.parse(JSON.stringify(baseEnvelope.run));
  const factory = (s) => createDeterministicGuest(s);

  // 1. Corrupted sha256
  {
    const badHash =
      (baseEnvelope.sha256[0] === "0" ? "1" : "0") + baseEnvelope.sha256.slice(1);
    const tampered = canonicalJson({ sha256: badHash, run: baseEnvelope.run });
    const r = await verifyGameRunReplay(tampered, BUILD_SHA, factory);
    assert.equal(r.ok, false);
    assert.match(r.error, /sha256/i);
  }

  // 2. Tampered action command (re-signed!)
  {
    const run = cloneRun();
    run.actions[1].command = "north";
    const r = await verifyGameRunReplay(await reSignRun(run), BUILD_SHA, factory);
    assert.equal(r.ok, false);
    assert.equal(r.seq, 1);
    assert.match(r.error, /diverged/i);
  }

  // 3. Swapped buildSha256
  {
    const r = await verifyGameRunReplay(validBundle, OTHER_BUILD_SHA, factory);
    assert.equal(r.ok, false);
    assert.match(r.error, /build_sha256/i);
  }

  // 4. Non-contiguous seq (re-signed!)
  {
    const run = cloneRun();
    run.actions[1].seq = 5;
    const r = await verifyGameRunReplay(await reSignRun(run), BUILD_SHA, factory);
    assert.equal(r.ok, false);
    assert.equal(r.seq, 1);
    assert.match(r.error, /non-contiguous/i);
  }

  // 5. Regressive tick (re-signed!)
  {
    const run = cloneRun();
    run.actions[2].tick = 0;
    const r = await verifyGameRunReplay(await reSignRun(run), BUILD_SHA, factory);
    assert.equal(r.ok, false);
    assert.equal(r.seq, 2);
    assert.match(r.error, /regressive/i);
  }

  // 6. Altered final_snapshot (even with matching forged final_state_sha256 + action hash + outer sha256!)
  {
    const run = cloneRun();
    run.final_snapshot = '{"forged":true}';
    const forgedHash = await sha256Hex(run.final_snapshot);
    run.final_state_sha256 = forgedHash;
    run.actions[2].post_state_sha256 = forgedHash;
    run.keyframes[1].snapshot = run.final_snapshot;
    run.keyframes[1].state_sha256 = forgedHash;
    const r = await verifyGameRunReplay(await reSignRun(run), BUILD_SHA, factory);
    assert.equal(r.ok, false);
    assert.equal(r.seq, 2);
  }

  // 7. Altered final_snapshot only (leaving action hashes untouched, re-signed!)
  {
    const run = cloneRun();
    run.final_snapshot = '{"forged":true}';
    run.final_state_sha256 = await sha256Hex(run.final_snapshot);
    const r = await verifyGameRunReplay(await reSignRun(run), BUILD_SHA, factory);
    assert.equal(r.ok, false);
    assert.match(r.error, /final_state_sha256/i);
  }

  // 8. Altered app_result (inflated score, re-signed!)
  {
    const run = cloneRun();
    run.app_result.score = 9999999;
    const r = await verifyGameRunReplay(await reSignRun(run), BUILD_SHA, factory);
    assert.equal(r.ok, false);
    assert.match(r.error, /app_result/i);
  }

  // 9. Invalid persistence_hint enum tag ("autosaved", re-signed!)
  {
    const run = cloneRun();
    run.persistence_hint = "autosaved";
    const r = await verifyGameRunReplay(await reSignRun(run), BUILD_SHA, factory);
    assert.equal(r.ok, false);
    assert.match(r.error, /persistence_hint/i);
  }

  // 10. Forged valid persistence_hint disagreeing with simulation ("ephemeral" vs "pinned_permanent", re-signed!)
  {
    const run = cloneRun();
    run.persistence_hint = "ephemeral";
    const r = await verifyGameRunReplay(await reSignRun(run), BUILD_SHA, factory);
    assert.equal(r.ok, false);
    assert.match(r.error, /persistence_hint/i);
  }

  // 11. Oversized bundle (> 1 MiB)
  {
    const huge = " ".repeat(DEFAULT_MAX_BYTES + 16);
    const r = await verifyGameRunReplay(huge, BUILD_SHA, factory);
    assert.equal(r.ok, false);
    assert.match(r.error, /maxBytes/i);
  }

  // 12. Extra smuggled top-level key
  {
    const smuggled = canonicalJson({
      extra: 1,
      run: baseEnvelope.run,
      sha256: baseEnvelope.sha256,
    });
    const r = await verifyGameRunReplay(smuggled, BUILD_SHA, factory);
    assert.equal(r.ok, false);
    assert.match(r.error, /only sha256 and run/i);
  }

  // 13. Altered graph_proposal (re-signed!)
  {
    const run = cloneRun();
    run.graph_proposal = '{"operations":[{"op":"property","subject":"evil","key":"k","value":1}]}';
    const r = await verifyGameRunReplay(await reSignRun(run), BUILD_SHA, factory);
    assert.equal(r.ok, false);
    assert.match(r.error, /graph_proposal/i);
  }
});

test("toM2ReplayPayload matches M2 ReplayHeader + ReplayFrame schema exactly", async () => {
  const guest = createDeterministicGuest(17n);
  const recorder = new GameRunRecorder({
    appId: "rogue-fov-dungeon",
    buildSha256: BUILD_SHA,
    seed: 17n,
    keyframeInterval: 3,
  });
  await recorder.start(guest);
  await recorder.recordAction(guest, "north", { actorId: "p1", dtMs: 40 });
  await recorder.recordAction(guest, "east", { actorId: "p2", dtMs: 60 });
  await recorder.recordAction(guest, "descend", { actorId: "p1", dtMs: 100 });

  const payload = recorder.toM2ReplayPayload({
    instanceId: "inst-rogue-001",
    worldId: "world-alpha",
    appVersion: "0.2.0",
    startedAtMonoMs: 1000,
  });

  assert.deepEqual(Object.keys(payload).sort(), [
    "app_id",
    "app_version",
    "frames",
    "initial_seed",
    "initial_state_sha256",
    "instance_id",
    "keyframe_interval",
    "persistence_hint",
    "players",
    "started_at_mono_ms",
    "world_id",
  ]);
  assert.equal(payload.instance_id, "inst-rogue-001");
  assert.equal(payload.app_id, "rogue-fov-dungeon");
  assert.equal(payload.app_version, "0.2.0");
  assert.equal(payload.world_id, "world-alpha");
  assert.equal(payload.initial_seed, 17);
  assert.equal(payload.initial_state_sha256.length, 64);
  assert.deepEqual(payload.players, ["p1", "p2"]);
  assert.equal(payload.started_at_mono_ms, 1000);
  assert.equal(payload.keyframe_interval, 3);
  assert.equal(payload.persistence_hint, "pinned_permanent");
  assert.equal(payload.frames.length, 3);

  // seq 0 (cadence), seq 1 (no keyframe), seq 2 (milestone keyframe)
  assert.deepEqual(
    payload.frames.map((f) => f.seq),
    [0, 1, 2],
  );
  assert.deepEqual(
    payload.frames.map((f) => f.recorded_at_mono_ms),
    [1040, 1100, 1200],
  );
  assert.equal(typeof payload.frames[0].keyframe_snapshot, "string");
  assert.equal(payload.frames[1].keyframe_snapshot, null);
  assert.equal(typeof payload.frames[2].keyframe_snapshot, "string");
  for (const frame of payload.frames) {
    assert.deepEqual(Object.keys(frame).sort(), [
      "action_json",
      "actor_id",
      "keyframe_snapshot",
      "post_state_sha256",
      "recorded_at_mono_ms",
      "seq",
      "tick",
    ]);
    assert.match(frame.post_state_sha256, /^[0-9a-f]{64}$/);
    const parsedAction = JSON.parse(frame.action_json);
    assert.equal(typeof parsedAction.command, "string");
  }

  assert.throws(
    () =>
      recorder.toM2ReplayPayload({
        instanceId: "../escape",
        worldId: "world-alpha",
      }),
    TypeError,
  );
});

test("live-session.mjs re-exports id.run/v1 helpers while preserving id.live.v1 API", () => {
  assert.equal(liveSession.GAME_RUN_SCHEMA, GAME_RUN_SCHEMA);
  assert.equal(liveSession.GameRunRecorder, GameRunRecorder);
  assert.equal(liveSession.verifyGameRunReplay, verifyGameRunReplay);

  // Verify existing id.live.v1 exports remain untouched
  assert.equal(typeof liveSession.LiveSession, "function");
  assert.equal(typeof liveSession.Stepper, "function");
  assert.equal(typeof liveSession.Timeline, "function");
  assert.equal(typeof liveSession.verifyLiveReplay, "function");
  assert.equal(typeof liveSession.newer, "function");
  assert.equal(typeof liveSession.validInput, "function");
  assert.equal(typeof liveSession.replayDigest, "function");
  assert.equal(typeof liveSession.replayBytes, "number");
});

test("web/run-replay.mjs has zero Node-only or DOM-only imports/globals", () => {
  const src = readFileSync(new URL("../web/run-replay.mjs", import.meta.url), "utf8");
  assert.equal(/\bfrom\s+["']node:/.test(src), false);
  assert.equal(/\brequire\s*\(/.test(src), false);
  assert.equal(/\b(?:window|document)\./.test(src), false);
});
