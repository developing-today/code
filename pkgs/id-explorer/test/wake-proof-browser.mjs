// Explicit staged release test. Run surf-pilot.mjs first, then this file
// after the browser build. All keys and files come from this local test.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { chromium } from "playwright-core";
import { runServices } from "../src/run-evidence.mjs";
import { collect } from "../archive-validators.mjs";
import { validatorResponse, validatorsPath } from "../src/validator-archive.mjs";
import { canonicalRunJson, sha256HexSync } from "../../id/examples/roc-web-wasm/web/live-session.mjs";

const { file, row } = JSON.parse(readFileSync("../../fleet-output/surf-proof.json"));
const hash = value => sha256HexSync(canonicalRunJson(value));
const revision = "2".repeat(40);
const origin = "https://test.invalid";
const { descriptor, objects } = collect(revision);
objects.set("release/" + revision + ".json", Buffer.from(JSON.stringify(descriptor)));
const bucket = { get(key) {
  const bytes = objects.get(key.slice("validators-v1-".length).replace("-", "/"));
  return bytes && new Response(bytes);
}};
const storage = { get: () => null, transaction: callback => callback(storage), put() {} };
const api = runServices(storage, null, origin);
const registry = { issuer: origin, keys: [await api.runKey()] };
const board = { level: row.level, stage: row.stage, lap: row.lap, control: "all" };
const settings = { difficulty: row.level, stage: row.stage, lap: row.lap, control: "touch" };
const claims = { receivedAt: 1797660000000, issuer: origin, format: "id.run.receipt/v1", mode: "replay", appId: "wake-rush",
  playerId: "u-" + "c".repeat(64), score: row.score, metric: "points", seed: file.seed,
  frames: row.frames, elapsedMs: Math.round(row.frames * 1000 / 60), settings, settingsHash: hash(settings),
  abi: file.rules, revision, buildSha256: file.build, validatorSha256: file.build,
  finalStateHash: sha256HexSync(file.end), runId: hash(file), evidenceSha256: hash(file) };
const signed = { ...claims, resultId: hash(claims) };
const receipt = { ...signed, signature: await api.signRunReceipt(canonicalRunJson(signed)) };
Object.assign(row, { posted: receipt.receivedAt, id: receipt.playerId, control: "touch", artifactId: receipt.resultId });
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
try {
  const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
  const unexpected = [];
  let tamper = false, workers = 0;
  await page.route("**/*", async route => {
    const req = route.request(), url = new URL(req.url()), path = url.pathname;
    if (url.origin !== origin || req.method() !== "GET") {
      unexpected.push([req.method(), path]);
      return route.abort();
    }
    if (path === "/") return route.fulfill({ contentType: "text/html", body: "<title>Evidence reader</title>" });
    if (path === "/.well-known/id-run-keys.json") return route.fulfill({ json: registry });
    if (path === "/try/league/api" && url.searchParams.get("receipt") === receipt.resultId) {
      return route.fulfill({ json: { file: tamper ? { ...file, end: "changed" } : file, receipt } });
    }
    if (path.startsWith(validatorsPath)) {
      if (path === validatorsPath + "release/" + revision + "/reach/wake-worker.mjs") workers++;
      const result = await validatorResponse(new Request(req.url()), bucket);
      return route.fulfill({ status: result.status, body: Buffer.from(await result.arrayBuffer()),
        headers: Object.fromEntries(result.headers) });
    }
    const read = {
      "/try/reach/wake-proof.mjs": "reach/wake-proof.mjs",
      "/try/player/run-replay.mjs": "../id/examples/roc-web-wasm/web/run-replay.mjs",
      "/try/player/live-session.mjs": "../id/examples/roc-web-wasm/web/live-session.mjs",
      "/try/player/club/score-proof.mjs": "player/club/score-proof.mjs",
    }[path];
    if (read) return route.fulfill({ contentType: "text/javascript", body: readFileSync(read) });
    unexpected.push(path);
    return route.abort();
  });
  await page.goto(origin);
  const run = entry => page.evaluate(async ({entry, board}) => {
    const { fetchWakeProof } = await import("/try/reach/wake-proof.mjs");
    return (await fetchWakeProof(entry, {board})).receipt.score;
  }, {entry, board});
  assert.equal(await run(row), row.score);
  await assert.rejects(run({ ...row, score: row.score + 1 }), /does not match/);
  await assert.rejects(run({ ...row, posted: row.posted + 1 }), /does not match/);
  tamper = true;
  await assert.rejects(run(row), /does not match/);
  assert.equal(workers, 1);
  assert.deepEqual(unexpected, []);
  console.log("Wake Rush archived JS and Wasm verified", row.score, "points,", row.frames, "frames");
} finally { await browser.close(); }
