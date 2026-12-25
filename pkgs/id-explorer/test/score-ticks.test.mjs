import assert from "node:assert/strict";
import { cpSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import test from "node:test";
import { RunSession, sha256HexSync, verifyRunTranscript } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { parseTickIntervals, WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { advanceWitness, beginWitness, verifyScore } from "../src/score-verifier.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

test("Oracle: the worker and scoring host admit only the Wasm guest's 50 ms clock, even for matching snapshots", async t => {
  const stage = mkdtempSync(join(tmpdir(), "score-ticks-"));
  t.after(() => rmSync(stage, { recursive: true, force: true }));
  mkdirSync(join(stage, "player/club"), { recursive: true });
  mkdirSync(join(stage, "community"));
  for (const file of ["runtime.mjs", "live-session.mjs", "run-replay.mjs"]) {
    cpSync(new URL("../../id/examples/roc-web-wasm/web/" + file, import.meta.url), join(stage, "player", file));
  }
  for (const file of ["player/replay-worker.mjs", "player/club/app-services.mjs", "player/club/score-proof.mjs", "community/target.mjs"]) {
    cpSync(new URL("../" + file, import.meta.url), join(stage, file));
  }
  const { checkArchivedRun } = await import(pathToFileURL(join(stage, "player/replay-worker.mjs")));
  const bytes = buildSyntheticRocWasmBytes({
    score: 30, lives: 0, bricks_left: 37,
    app_result: { app_id: "bricks", outcome: "finished", players: ["player"], result_kind: "score", score: 30 },
  });
  const digest = sha256HexSync(bytes);
  const release = { module: new WebAssembly.Module(bytes), buildSha256: digest, validatorSha256: digest,
    revision: "1".repeat(40), abi: "id.roc-web-wasm/v1" };
  const createGuest = seed => WebWasmApp.fromModule(release.module, seed, { buildSha256: digest });
  for (const interval of [50, 49, 51, 1, 3600000]) {
    const run = new RunSession({
      runId: "tick-" + interval, appId: "bricks", appVersion: "1", settings: { appVersion: "1" },
      buildSha256: digest, modeRoot: "player", seed: 1n, startedAt: 1000, offline: true,
      participants: [{ seat: 1, playerId: "local" }], guest: await createGuest(1n),
      consent: { publicGraph: true, privateArchive: true },
    });
    run.start();
    run.input("a", { nowMs: 1048 });
    run.tick({ interval, now: 1050 });
    run.end({ nowMs: 1050 });
    const { header, frames } = run.exportBundle();
    delete frames.at(-1).payload.app_result;
    const bundle = { header, frames };
    assert.equal((await verifyRunTranscript(bundle, { createGuest })).verified, true);
    const { result } = await verifyScore(bundle, { RUN_VALIDATORS: { bricks: release } });
    const { verification } = await checkArchivedRun({ bundle, bytes, digest });
    if (interval === 50) {
      assert.equal(result.status, "issuer_unavailable");
      assert.equal(result.replayed, true);
      assert.equal(verification.verified, true);
      assert.equal(verification.score, 30);
    } else {
      assert.equal(result.reason, "effect_mismatch");
      assert.equal(verification.status, result.reason);
      assert.equal(verification.seq, 3);
      assert.equal(verification.score, null);
    }
  }
});

test("Oracle: subscriptions change after input and the player starts only the first eight distinct clocks", async () => {
  function guest() {
    let switched = false;
    return {
      wants: () => ({ subscribe: switched ? ["time.tick:40"] :
        [10, 10, 20, 30, 40, 50, 60, 70, 80, 90].map(n => "time.tick:" + n) }),
      update() { switched = true; },
      sendHostEvent() {},
      snapshot: () => String(switched),
    };
  }
  const run = new RunSession({ appId: "clock", guest: guest() });
  run.start();
  run.tick({ interval: 80, preInputs: [{ seat: 1, text: "switch" }] });
  run.tick({ interval: 40 });
  run.end();
  const bundle = run.exportBundle();
  const verify = () => verifyRunTranscript(bundle, { createGuest: guest, parseTickIntervals, requireEffects: true });
  assert.equal((await verify()).verified, true);
  bundle.frames[2].payload.interval = 80;
  assert.equal((await verify()).seq, 3);
  bundle.frames[1].payload.interval = 90;
  assert.equal((await verify()).seq, 2);
  delete bundle.frames[1].payload.interval;
  assert.equal((await verify()).seq, 2);
});

test("Property oracle: live tick time fits the server clock plus a single delivery allowance per stream", () => {
  function batch(witness, now, intervals) {
    const frames = intervals.map((interval, i) => ({ seq: i + 1, nowMs: now, kind: "tick", payload: { interval } }));
    return advanceWitness(witness, witness.token, frames, now, 0);
  }
  for (const period of [1, 16, 33, 50, 100, 1000]) {
    for (let n = 1; n <= 64; n++) {
      const w = batch(beginWitness(0), 550, Array(n).fill(period));
      assert.equal(Boolean(w), n * Math.max(period, 16) <= 550 + 1500);
    }
  }
  const old = beginWitness(0);
  delete old.tickDue;
  assert.equal(batch(old, 500, [100]), null);
  const first = batch(beginWitness(0), 500, Array(20).fill(100));
  assert.ok(first);
  assert.equal(batch(first, 1000, Array(6).fill(100)), null);
  assert.ok(batch(first, 1000, [...Array(5).fill(100), ...Array(8).fill(200)]));
  const paused = batch(first, 2500, [100]);
  assert.ok(batch(paused, 4500, [100]));
  assert.equal(batch(paused, 2600, Array(30).fill(100)), null);
});
