// #27951 item 8: a server verdict must not depend on how busy the host is.
// performance.now() is made to jump 50 ms on every read, as on a machine under
// heavy load, and the same Rally run must still verify.
import assert from "node:assert/strict";
import test from "node:test";
import { RunSession } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { verifyServerRun } from "../src/runs.mjs";
import { rallyGame } from "../super/rally.mjs";

function rallyRun(steps) {
  const s = new RunSession({
    runId: "rally-load-001",
    appId: "rally",
    buildSha256: "rally-1",
    seed: 23n,
    settings: { hz: 60, mode: "practice" },
    consent: { privateArchive: true, publicGraph: false },
    guest: rallyGame,
  });
  s.start();
  let now = s.header.startedAt;
  for (let i = 0; i < steps; i++) {
    if (i % 3 === 0) s.input({ direction: i % 2 ? 1 : -1 });
    now += 16;
    s.tick({ interval: 16, mode: "play", now });
  }
  s.end({ nowMs: now + 16 });
  return s.exportBundle();
}

test("a Rally run verifies the same way whether or not the host is busy", async () => {
  const bundle = rallyRun(120);
  assert.ok(bundle.frames.length > 92, `expected a long run, got ${bundle.frames.length} frames`);
  const idle = await verifyServerRun(bundle, {});
  assert.equal(idle.statusCode, 200);
  assert.equal(idle.result.verified, true, JSON.stringify(idle.result));

  const realNow = performance.now;
  let fake = realNow.call(performance);
  performance.now = () => (fake += 50);
  let busy;
  try {
    busy = await verifyServerRun(bundle, {});
  } finally {
    performance.now = realNow;
  }
  assert.equal(busy.statusCode, 200);
  assert.notEqual(busy.result.status, "partial_budget");
  assert.equal(busy.result.verified, true, JSON.stringify(busy.result));
  assert.equal(busy.result.trust, idle.result.trust);
});
