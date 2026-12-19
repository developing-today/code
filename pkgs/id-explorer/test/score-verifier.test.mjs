import test from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { generateKeyPairSync, sign, verify } from "node:crypto";
import { RunSession, canonicalRunJson, sha256HexSync, exportRunJson, reimportRunBundle } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";
import { routeRuns, serveRuns } from "../src/runs.mjs";
import { leagueResponse } from "../src/league.mjs";
import { advanceWitness, beginWitness, terminalPoints } from "../src/score-verifier.mjs";

const owner = "u-" + "a".repeat(64);
const origin = "https://id.test";
const terminal = {
  score: 30, lives: 0, bricks_left: 37,
  app_result: { app_id: "bricks", outcome: "finished", players: ["player"], result_kind: "score", score: 30 },
};
const bytes = buildSyntheticRocWasmBytes(terminal);
const buildSha256 = sha256HexSync(bytes);
const release = { module: new WebAssembly.Module(bytes), buildSha256, validatorSha256: buildSha256,
  revision: "1".repeat(40), abi: "id.roc-web-wasm/v1" };

function harness(t) {
  const storage = catalogDb(), league = catalogDb(), db = new DatabaseSync(":memory:");
  t.after(() => { storage.close(); league.close(); db.close(); });
  const state = { id: "test-owner", storage };
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const message = s => Buffer.from("id.run.receipt/v1\n" + s);
  const published = [];
  const env = {
    RUN_VALIDATORS: { bricks: release },
    RUN_ISSUER: origin,
    async signRunReceipt(text) {
      return { algorithm: "Ed25519", keyId: "b".repeat(64), signature: sign(null, message(text), privateKey).toString("hex") };
    },
    async verifyRunReceipt(text, signature) {
      return verify(null, message(text), publicKey, Buffer.from(signature.signature, "hex"));
    },
    async publishRunEvidence(object) {
      published.push(object);
      return { id: sha256HexSync(canonicalRunJson(object)) };
    },
    GRAPH: {
      async batch(stmts) { for (const stmt of stmts) await stmt.run(); },
      prepare(query) {
        const make = args => ({
          async run() { return db.prepare(query).run(...args); },
          async all() { return { results: db.prepare(query).all(...args) }; },
          async first() { return db.prepare(query).get(...args); },
        });
        return { ...make([]), bind: (...args) => make(args) };
      },
    },
    STORE: {
      idFromName: s => s.endsWith(owner) ? state.id : "other",
      get: () => ({ fetch: (url, init) => serveRuns(state, env, new Request(url, init)) }),
    },
  };
  const post = async (path, body, expected = 200) => {
    const res = await routeRuns(new Request(origin + "/try/runs/" + path, {
      method: "POST", headers: { origin, "content-type": "application/json" }, body: JSON.stringify(body),
    }), env, { id: owner });
    const result = await res.json();
    assert.equal(res.status, expected, JSON.stringify(result));
    return result;
  };
  const board = async (extra = "") => (await leagueResponse(new Request(origin + "/try/league/api?scope=bricks&cohort=all" + extra),
    league, null, () => true, env)).json();
  return { post, env, db, board, published };
}

async function run(runId, offline = false) {
  const session = new RunSession({
    runId, appId: "bricks", appVersion: "1", seed: 1n, settings: { appVersion: "1" },
    buildSha256, modeRoot: "player", startedAt: 1000, offline,
    participants: [{ seat: 1, playerId: "local" }],
    guest: await WebWasmApp.fromModule(release.module, 1n, { buildSha256 }),
    consent: { publicGraph: true, privateArchive: true },
  });
  session.start();
  session.input("d", { nowMs: 2000 });
  session.input("a", { nowMs: 3000 });
  session.end({ nowMs: 3200 });
  const { header, frames } = session.exportBundle();
  delete frames.at(-1).payload.app_result;
  return { header, frames };
}

test("Oracle: Ed25519 binds a simulated terminal score, offline replay, and public run to one immutable result", async t => {
  const { post, env, board, db, published } = harness(t);
  const { header, frames } = await run("public-replay", true);
  header.consent.replicate = true;
  await post("start", { ...header, score: 400, liveWitness: true });
  await post("public-replay/frames", { frames: frames.slice(0, 2) });
  const readPublic = () => routeRuns(new Request(origin + "/try/runs/public-replay?format=json"), env);
  assert.equal((await readPublic()).status, 404);
  assert.equal(db.prepare("SELECT count(*) n FROM runs_public").get().n, 0);
  await post("public-replay/verify", {}, 409);
  await post("public-replay/frames", { frames: frames.slice(2), witnessToken: "forged" });
  assert.equal((await readPublic()).status, 404);
  const result = await post("public-replay/verify", { score: 400, mode: "live", issuer: "peer" });
  assert.equal(result.score, 30, JSON.stringify(result));
  assert.equal(result.receipt.mode, "replay");
  assert.equal(result.receipt.playerId, owner);
  assert.equal(result.receipt.issuer, origin);
  assert.deepEqual((await post("public-replay/verify", {})).receipt, result.receipt);
  assert.deepEqual(published.map(x => x.kind), ["run", "receipt"]);
  const { signature, ...signed } = result.receipt;
  assert.ok(await env.verifyRunReceipt(canonicalRunJson(signed), signature));
  const publicRun = await (await routeRuns(new Request(origin + "/try/runs/public-replay?format=json"), env)).json();
  assert.deepEqual(publicRun.summary.receipt, result.receipt);
  assert.equal(published[1].previous, result.receipt.objectId);
  const portable = reimportRunBundle(exportRunJson(publicRun)).bundle;
  assert.equal(portable.summary.receiptObjectId, result.receiptObjectId);
  assert.deepEqual(portable.summary.receipt, result.receipt);
  assert.equal(portable.summary.trust, "offline");
  const invalid = structuredClone(publicRun);
  invalid.summary.receiptObjectId = "malformed";
  assert.throws(() => exportRunJson(invalid), /receiptObjectId/);
  assert.equal(sha256HexSync(canonicalRunJson({ header: publicRun.header, frames: publicRun.frames })), signed.evidenceSha256);
  assert.deepEqual((await board()).rows[0]?.receipt, result.receipt);
  db.exec("UPDATE runs_public SET score=400");
  assert.deepEqual((await board()).rows, []);
  db.exec("UPDATE runs_public SET score=30, header_json='{}'");
  assert.deepEqual((await board()).rows, []);
});

test("Oracle: challenge continuity, monotonic arrival time and complete replay are necessary for live trust", async t => {
  const { post, board, env } = harness(t);
  t.mock.timers.enable({ apis: ["Date"], now: 5000 });
  for (const id of ["continuous", "disconnect"]) {
    const { header, frames } = await run(id);
    let { witnessToken } = await post("start", { ...header, liveWitness: true });
    for (const frame of frames) {
      t.mock.timers.tick(frame.dtMs || 10);
      if (id === "disconnect" && frame.seq === 2) t.mock.timers.tick(3000);
      ({ witnessToken } = await post(id + "/frames", { frames: [frame], witnessToken }));
    }
    const result = await post(id + "/verify", {});
    assert.equal(result.receipt?.mode, id === "continuous" ? "live" : "replay", JSON.stringify(result));
  }
  assert.equal((await board()).rows[0].trust, "audited");
  const live = await (await routeRuns(new Request(origin + "/try/runs/continuous?format=json"), env)).json();
  const portable = reimportRunBundle(exportRunJson(live)).bundle;
  assert.equal(portable.summary.trust, "self_reported");
  assert.equal(portable.summary.receipt.mode, "live");
});

test("Oracle: wrong digest, forged result, divergent state and missing consent never award a public score", async t => {
  const { post, env, board, published } = harness(t);
  for (const id of ["wrongversion", "forgedscore", "divergent", "privaterun"]) {
    const { header, frames } = await run(id);
    if (id === "wrongversion") header.buildSha256 = "0".repeat(64);
    if (id === "forgedscore") frames.at(-1).payload.app_result = { score: 400 };
    if (id === "divergent") frames.at(-1).stateHash = "0".repeat(64);
    if (id === "privaterun") header.consent = { privateArchive: true, publicGraph: false, replicate: true };
    await post("start", header);
    await post(id + "/frames", { frames });
    const result = await post(id + "/verify", {}, ["divergent", "wrongversion"].includes(id) ? 422 : 200);
    if (id !== "privaterun") assert.equal(result.verified, false);
    assert.equal((await routeRuns(new Request(origin + "/try/runs/" + id), env)).status, 404);
  }
  assert.deepEqual((await board()).rows, []);
  assert.equal(published.length, 0);
});

test("Property oracle: nonterminal bricks records, stale challenges and clock violations always fail", () => {
  for (let i = 1; i < 1025; ++i) {
    assert.equal(terminalPoints("bricks", { ...terminal, lives: i }, {}), null);
    const w = beginWitness(i), f = [{ nowMs: i, seq: 1 }];
    for (const now of [i, i - 1, i + 2001]) assert.equal(advanceWitness(w, w.token, f, now, i), null);
    assert.equal(advanceWitness(w, "stale", f, i + 1, i), null);
  }
});


// The artifact is optional for ordinary unit jobs. Release verification sets
// ID_BRICKS_WASM to the digest-checked, deployed bricks-web.wasm from #28052.
if (process.env.ID_BRICKS_WASM) test("Release oracle: real Bricks loss yields ten points per destroyed brick", async t => {
  const { readFile } = await import("node:fs/promises");
  const { post, env, board } = harness(t);
  const bytes = await readFile(process.env.ID_BRICKS_WASM);
  const buildSha256 = sha256HexSync(bytes);
  const module = new WebAssembly.Module(bytes);
  env.RUN_VALIDATORS.bricks = { ...release, module, buildSha256, validatorSha256: buildSha256 };
  const guest = await WebWasmApp.fromModule(module, 1n, { buildSha256 });
  const session = new RunSession({
    runId: "release-bricks", appId: "bricks", appVersion: "0.1.0", seed: 1n, settings: { appVersion: "0.1.0" },
    buildSha256, modeRoot: "player", startedAt: 1000, offline: true, guest,
    participants: [{ seat: 1, playerId: "local" }],
    consent: { publicGraph: true, privateArchive: true },
  });
  session.start();
  let ticks = 0;
  while (ticks < 1000 && guest.records().lives && guest.records().bricks_left) {
    session.tick({ interval: 100, now: 1000 + 100 * ++ticks });
  }
  const end = guest.records();
  assert.equal(end.lives, 0, JSON.stringify(end));
  const points = (40 - end.bricks_left) * 10;
  assert.ok(points > 0);
  session.end({ nowMs: 1000 + 100 * ticks });
  const { header, frames } = session.exportBundle();
  delete frames.at(-1).payload.app_result;
  await post("start", header);
  for (let i = 0; i < frames.length; i += 10)
    await post("release-bricks/frames", { frames: frames.slice(i, i + 10) });
  const result = await post("release-bricks/verify", { score: 400 });
  assert.equal(result.score, points, JSON.stringify(result));
  assert.equal(result.receipt.mode, "replay");
  assert.equal(result.receipt.buildSha256, buildSha256);
  assert.deepEqual((await board()).rows[0]?.receipt, result.receipt);
  console.log("Release Bricks", JSON.stringify({ buildSha256, points, ticks, elapsedMs: result.receipt.elapsedMs,
    resultId: result.receipt.resultId, evidenceSha256: result.receipt.evidenceSha256 }));
});


test("Historical scores require a matching release and filter on signed server time before ranking", async t => {
  const { post, env, board } = harness(t);
  const { header, frames } = await run("historical-score", true);
  await post("start", header);
  await post("historical-score/frames", { frames });
  const { receipt } = await post("historical-score/verify", {});
  assert.equal(receipt.score, 30);
  env.RUN_VALIDATORS.bricks = { ...release, buildSha256: "d".repeat(64), validatorSha256: "d".repeat(64) };
  let reads = 0;
  env.PACKAGES = { async get(path) {
    assert.equal(path, "validators-v1-release-" + receipt.revision + ".json");
    reads++;
    return Response.json({ schema: "id.validator.release/v1", revision: receipt.revision, abi: release.abi,
      apps: [{ appId: "bricks", buildSha256, validatorSha256: buildSha256 }] });
  }};
  const exact = "&revision=" + receipt.revision + "&build=" + buildSha256 +
    "&since=" + receipt.receivedAt + "&until=" + receipt.receivedAt;
  assert.deepEqual((await board(exact)).rows[0]?.receipt, receipt);
  for (const query of ["&since=" + (receipt.receivedAt + 1), "&until=" + (receipt.receivedAt - 1),
      "&revision=" + "a".repeat(40), "&build=" + "f".repeat(64), "&trust=audited"])
    assert.deepEqual((await board(query)).rows, []);
  assert.equal(reads, 1);
  for (const query of ["&since=1&until=0", "&revision=bad", "&build=bad", "&until=0.1", "&since=0&trust=all"])
    assert.ok(!(await board(query)).rows);
});
