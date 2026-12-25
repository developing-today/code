// Explicit staged test. Run node test/surf-pilot.mjs first, then
// node --test test/wake-verified.mjs from pkgs/id-explorer.
import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { catalogDb } from "./catalog-db.mjs";
import { leagueResponse } from "../src/league.mjs";
import { runServices } from "../src/run-evidence.mjs";
import { verifyScoreReceipt } from "../player/club/score-proof.mjs";
import { checkWakeProof, checkWakeOutcome } from "../reach/wake-proof.mjs";
import { captureReplay, verifyReplay } from "../reach/surf-replay.mjs";
import { createSurf, stepSurf } from "../reach/surf-world.mjs";
import * as codec from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";

const { file, row } = JSON.parse(readFileSync("../../fleet-output/surf-proof.json"));
const bytes = readFileSync("built/try/player/apps/aurora-reach-web.wasm");
const buildSha256 = createHash("sha256").update(bytes).digest("hex");
const release = { buildSha256, module: await WebAssembly.compile(bytes), revision: "d".repeat(40) };
const origin = "https://id.test";
globalThis.location = new URL(origin);
const viewer = { id: "u-" + "1".repeat(64) };
const legacy = "game=wake-rush&difficulty=0&stage=0&lap=0&control=all&sort=best";
const board = legacy + "&trust=verified";
const download = id => "game=wake-rush&trust=verified&receipt=" + id;
const profile = { action: "profile", name: "Sailor", avatar: "owl" };
const replay = { action: "replay", file, control: "keyboard", consent: true };

function setup(t) {
  const db = catalogDb();
  t.after(db.close);
  const keys = new Map();
  const vault = { get: k => keys.get(k), put: (k, v) => keys.set(k, v), transaction: fn => fn(vault) };
  const env = { WAKE_VALIDATOR: release, ...runServices(vault, { put: () => assert.fail("unexpected replication") }, origin) };
  async function ask(message, params = board, status = 200, options = {}) {
    const body = JSON.stringify(message);
    const req = new Request(origin + "/try/league/api?" + params, body && {
      method: "POST", body, headers: {
        origin: options.origin ?? origin, "content-type": "application/json", "content-length": String(Buffer.byteLength(body)),
      },
    });
    const response = await leagueResponse(req, db, options.actor ?? viewer, () => options.admit !== false, env);
    assert.match(response.headers.get("cache-control"), /no-store/);
    const result = await response.json();
    assert.equal(response.status, status, JSON.stringify(result));
    return result;
  }
  return { db, env, ask };
}

test("oracle: pilot score and time, independent guest and HTTPS key registry agree for voyage and final bay", async t => {
  const { ask, env } = setup(t);
  await ask(profile);
  const game = await WebWasmApp.instantiate(bytes);
  const simulation = verifyReplay(game, file);
  for (const stage of [0, 3]) {
    const params = board.replace("stage=0", "stage=" + stage);
    const result = await ask(replay, params);
    assert.equal(result.selfReported, false);
    assert.equal(result.rows.length, 1);
    const [posted] = result.rows;
    assert.equal(posted.rank, 1);
    assert.equal(posted.trust, "verified");
    assert.equal(posted.score, stage ? simulation.stageScore : row.score);
    assert.equal(posted.frames, stage ? simulation.stageFrames : row.frames);
    assert.equal(posted.receipt.revision, release.revision);
    assert.equal(posted.receipt.buildSha256, buildSha256);
    assert.equal("file" in posted, false);
    const proof = await ask(undefined, download(posted.artifactId));
    assert.deepEqual(proof, { file, receipt: posted.receipt });
    const keys = { issuer: origin, keys: [await env.runKey()] };
    const verify = bundle => checkWakeProof(posted, { level: 0, stage, lap: 0, control: "all" },
      bundle, keys, codec, verifyScoreReceipt);
    await verify(proof);
    checkWakeOutcome(simulation, proof.receipt);
    await assert.rejects(verify({ ...proof, file: { ...file, end: "forged" } }));
    await assert.rejects(verify({ ...proof, receipt: { ...proof.receipt, receivedAt: 1 } }));
    for (const sort of ["fast", "recent"]) {
      const page = await ask(undefined, params.replace("best", sort).replace("all", "keyboard"));
      assert.equal(page.rows[0].artifactId, posted.artifactId);
    }
    assert.deepEqual((await ask(undefined, params.replace("all", "touch"))).rows, []);
  }
  assert.deepEqual((await ask(undefined, legacy)).rows, []);
  env.WAKE_VALIDATOR = { ...release, buildSha256: "a".repeat(64) };
  assert.deepEqual((await ask()).rows, []);
});

test("oracle: legacy claims, lost, divergent and incompatible recordings never earn a receipt", async t => {
  const { ask, env } = setup(t);
  await ask(replay, board, 409);
  await ask(profile);
  await ask(replay, board, 401, { actor: { ...viewer, guest: true } });
  await ask(replay, board, 403, { origin: "https://elsewhere.test" });
  await ask(replay, board, 429, { admit: false });
  await ask({ ...replay, junk: "a".repeat(131072 + 1024) }, board, 413);
  await ask(undefined, board + "&trust=verified", 400);
  await ask(undefined, legacy + "&trust=live", 400);
  await ask(undefined, board + "&receipt=" + "1".repeat(64), 400);
  await ask(replay, download("1".repeat(64)), 405);
  await ask({ action: "result", score: 99, frames: 9, control: "touch" }, legacy);
  for (const change of [{ action: "result" }, { consent: false }, { consent: 1 },
      { control: "unsupported" }, { score: 999 }, { frames: 1 }, { owner: "other" }, { replicate: true }])
    await ask({ ...replay, ...change }, board, 400);
  await ask(replay, board.replace("lap=0", "lap=1"), 422);
  await ask(replay, board.replace("stage=0", "stage=1"), 422);
  for (const change of [{ build: "0".repeat(64) }, { rules: "unsupported" }, { end: "fake" },
      { start: file.end }, { score: 99 }])
    await ask({ ...replay, file: { ...file, ...change } }, board, 422);
  const s = createSurf(await WebWasmApp.instantiate(bytes), { level: 0, seed: 0 });
  while (s.status === "playing" && s.frame < 3240) stepSurf(s, {});
  assert.equal(s.status, "lost");
  await ask({ ...replay, file: captureReplay(s) }, board.replace("stage=0", "stage=1"), 422);
  env.signRunReceipt = async () => null;
  await ask(replay, board, 503);
  assert.deepEqual((await ask()).rows, []);
});

test("oracle: player and run moderation hide both surfaces and withdrawal removes all copies across rejoin", async t => {
  const { db, ask } = setup(t);
  await ask(profile);
  const [published] = (await ask(replay)).rows;
  const artifact = download(published.artifactId);
  for (const [kind, target] of [["player", viewer.id], ["run", published.receipt.runId], ["run", published.artifactId]]) {
    db.sql.exec("INSERT INTO league_moderation VALUES(?,?,'wake-rush',NULL,1)", target, kind);
    assert.deepEqual((await ask()).rows, []);
    await ask(undefined, artifact, 404);
    db.sql.exec("DELETE FROM league_moderation");
  }
  await ask({ action: "withdraw" }, legacy);
  await ask(profile);
  assert.deepEqual((await ask()).rows, []);
  await ask(undefined, artifact, 404);
  for (const name of ["wake_verified", "wake_proofs"])
    assert.deepEqual(db.sql.exec("SELECT * FROM " + name).toArray(), []);
});

test("oracle: withdrawal during signing cannot resurrect a result, even after rejoining", async t => {
  const { env, ask } = setup(t);
  await ask(profile);
  const sign = env.signRunReceipt;
  env.signRunReceipt = async text => {
    await ask({ action: "withdraw" }, legacy);
    await ask(profile);
    return sign(text);
  };
  await ask(replay, board, 409);
  assert.deepEqual((await ask()).rows, []);
});
