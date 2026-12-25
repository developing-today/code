import assert from "node:assert/strict";
import test from "node:test";
import * as liveSession from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { createReplayController, jsReducerFor } from "../player/replay-viewer.mjs";
import { rallyGame } from "../super/rally.mjs";

function rallyBundle() {
  const s = new liveSession.RunSession({
    runId: "run-standalone-rally-001", appId: "rally", buildSha256: "rally-1", modeRoot: "super", seed: 12n,
    settings: { hz: 60, mode: "practice" }, consent: { privateArchive: true, publicGraph: false }, guest: rallyGame,
  });
  s.start();
  for (let k = 0; k < 45; k++) {
    s.input({ direction: k % 3 - 1 });
    s.tick({ interval: 16, mode: "play", now: s.header.startedAt + (k + 1) * 16 });
  }
  s.end();
  return s.exportBundle();
}

test("#27951 C3C: the standalone viewer finds the first-party reducer only for its exact build", async () => {
  assert.equal(await jsReducerFor({ appId: "rally", buildSha256: `rally-${rallyGame.build}` }), rallyGame);
  for (const header of [
    { appId: "rally", buildSha256: "rally-0" },
    { appId: "rally", buildSha256: "a".repeat(64) },
    { appId: "bricks", buildSha256: "bricks-1" },
    { appId: "__proto__", buildSha256: "__proto__-1" },
    { appId: "constructor", buildSha256: "constructor-1" },
    null,
  ]) assert.equal(await jsReducerFor(header), null, JSON.stringify(header));
});

test("#27951 C3C: a rally run re-simulates in the standalone viewer and a changed checkpoint diverges", async () => {
  const bundle = rallyBundle();
  const reducer = await jsReducerFor(bundle.header);
  const views = [];
  const controller = createReplayController(bundle, {
    deps: liveSession, createGuest: () => reducer, expectedBuildSha256: bundle.header.buildSha256,
    onState: state => views.push(state.verification?.status),
  });
  const result = await controller.verify();
  assert.equal(result.ok, true);
  assert.equal(result.status, "verified");
  assert.ok(result.updates > 0);

  const tampered = structuredClone(bundle);
  const checkpoint = tampered.frames.find(f => typeof f.stateHash === "string");
  assert.ok(checkpoint, "the run records state checkpoints");
  checkpoint.stateHash = "0".repeat(64);
  const bad = await createReplayController(tampered, {
    deps: liveSession, createGuest: () => reducer, expectedBuildSha256: tampered.header.buildSha256,
  }).verify();
  assert.equal(bad.ok, false);
  assert.equal(bad.status, "diverged");
});
