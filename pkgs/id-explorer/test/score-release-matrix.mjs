// Run explicitly alongside score-release-browser.mjs with the same digest-checked
// built/try tree. Exercise the five other validators using normal player actions.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { parseTickIntervals, WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { RunSession, canonicalRunJson, sha256HexSync } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { createAppServices, terminalPoints } from "../player/club/app-services.mjs";
import { launchRelease, revision } from "./score-release-fixture.mjs";
import { origin } from "./launchpad-fixture.mjs";

const catalog = JSON.parse(readFileSync("built/try/player/catalog.json", "utf8"));
const categories = ["ones", "twos", "threes", "fours", "fives", "sixes", "three_kind", "four_kind",
  "full_house", "small_straight", "large_straight", "yacht", "chance"];

async function play(id) {
  const bytes = readFileSync("built/try/player/apps/" + id + "-web.wasm");
  const { version, wasmSha256 } = catalog.find(app => app.id === id);
  assert.equal(sha256HexSync(bytes), wasmSha256);
  const guest = await WebWasmApp.instantiate(bytes, 1n);
  const settings = { appVersion: String(version ?? "1") };
  let bootstrap;
  if (id === "pacifism") {
    const walls = "classic", curve = "ramp-v1";
    Object.assign(settings, { walls, curve, feel: "linear", backdrop: "grid" });
    const text = JSON.stringify({ action: "pacifism.start", walls, curve });
    guest.update(1, text);
    bootstrap = [{ seat: 1, text }];
  }
  let now = 1700000000000;
  const session = new RunSession({
    appId: id, appVersion: settings.appVersion, settings, seed: 1n, guest, buildSha256: wasmSha256,
    startedAt: now, offline: true, participants: [{ seat: 1, playerId: "local" }],
  });
  session.start({ bootstrap });
  const input = text => session.input(text, { nowMs: now += 100 });
  const tick = (interval, held) => session.tick({
    interval, now: now += interval, preInputs: held?.map(text => ({ seat: 1, text })),
  });
  assert.equal(terminalPoints(id, guest.records(), settings), null);
  switch (id) {
    case "yacht":
      for (const category of categories) {
        input("roll");
        input("1");
        input("roll");
        input(category);
      }
      break;
    case "trio-drop":
      for (let i = 0; i < 40 && guest.records().phase !== "over"; i++) input("x");
      break;
    case "space-invaders":
      input("d");
      input(" ");
      assert.deepEqual(parseTickIntervals(guest.wants()), [500]);
      for (let i = 0; i < 500 && guest.records().phase !== "lost"; i++) tick(500);
      assert.deepEqual([guest.records().ticks, guest.records().lives, guest.records().score], [107, 0, 10]);
      break;
    case "asteroids":
      for (let i = 0; i < 2500 && guest.records().phase !== "lost"; i++) {
        const held = i < 36 ? ["d", "w", " "] : undefined;
        tick(33, held);
      }
      // Seed 1 destroys one large (20) and one medium (50) asteroid.
      assert.deepEqual([guest.records().ticks, guest.records().lives, guest.records().score], [556, 0, 70]);
      assert.equal(guest.records().app_result.leaderboard_eligible, true);
      break;
    case "pacifism":
      input(JSON.stringify({ cap: "steer", dx: 30, dy: 12 }));
      for (let i = 0; i < 500 && guest.records().phase !== "lost"; i++) tick(100);
      break;
  }
  const record = guest.records();
  const outcome = ["trio-drop", "yacht"].includes(id) ? "finished" : "game_over";
  assert.equal(record.app_result?.outcome, outcome, JSON.stringify(record));
  const score = id === "yacht" ? record.total : record.score;
  assert.ok(Number.isSafeInteger(score) && score >= 0);
  assert.equal(terminalPoints(id, record, settings), score, JSON.stringify(record));
  session.end({ reason: outcome, nowMs: now });
  return { bundle: session.exportBundle(), score, wasmSha256 };
}

test("Published games produce signed replay scores from terminal records", async t => {
  globalThis.location = { origin };
  t.after(() => { delete globalThis.location; });
  const { mf, account } = await launchRelease(t);
  const request = (path, { method, body, headers }) => mf.dispatchFetch(origin + path, {
    method, body, headers: { ...headers, origin, cookie: account.cookie },
  });
  for (const id of ["yacht", "trio-drop", "space-invaders", "asteroids", "pacifism"]) {
    await t.test(id, async () => {
      const { bundle, score, wasmSha256 } = await play(id);
      const client = createAppServices({ id, hosted: true, request, canonicalRunJson });
      if (id === "space-invaders") {
        // The old one-second clock cannot earn a receipt, even with the
        // original state checkpoints and terminal score.
        const wrong = structuredClone(bundle);
        wrong.frames.find(frame => frame.kind === "tick").payload.interval = 1000;
        const invalid = await client.review(wrong, account.actor);
        await assert.rejects(invalid.publish(), /Replay diverged/);
      }
      const review = await client.review(bundle, account.actor);
      assert.equal(JSON.parse(review.json).frames.at(-1).payload.app_result, undefined);
      const receipt = await review.publish();
      assert.equal(receipt.issuer, origin);
      assert.equal(receipt.mode, "replay");
      assert.equal(receipt.score, score);
      assert.equal(receipt.buildSha256, wasmSha256);
      assert.equal(receipt.validatorSha256, wasmSha256);
      assert.equal(receipt.finalStateHash, bundle.frames.at(-1).stateHash);
      const board = await client.verifiedStandings(false, { build: wasmSha256, revision, trust: "verified_tier" });
      assert.deepEqual(board.rows.map(row => row.receipt), [receipt]);
      console.log("Release", id, JSON.stringify({ score, frames: bundle.frames.length, wasmSha256 }));
    });
  }
});
