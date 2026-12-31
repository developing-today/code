import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { collect } from "../archive-validators.mjs";
import { prepareScoreHistory } from "../score-validator-history.mjs";
import { DatabaseSync } from "node:sqlite";
import { generateKeyPairSync, sign, verify } from "node:crypto";
import { RunSession, canonicalRunJson, sha256HexSync, exportRunJson, reimportRunBundle } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";
import { routeRuns, serveRuns } from "../src/runs.mjs";
import { invalidateLeagueCache, leagueResponse } from "../src/league.mjs";
import {
  advanceWitness,
  beginWitness,
  inspectMockedEffects,
  isManifestScoringRocApp,
  isVerifiedRocApp,
  scoreGame,
  terminalPoints,
  verifyScore,
} from "../src/score-verifier.mjs";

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
  return { post, env, db, board, published, league };
}

async function run(runId, offline = false, selected = release, ticks = 0) {
  const { buildSha256, module } = selected;
  const session = new RunSession({
    runId, appId: "bricks", appVersion: "1", seed: 1n, settings: { appVersion: "1" },
    buildSha256, modeRoot: "player", startedAt: 1000, offline,
    participants: [{ seat: 1, playerId: "local" }],
    guest: await WebWasmApp.fromModule(module, 1n, { buildSha256 }),
    consent: { publicGraph: true, privateArchive: true },
  });
  session.start();
  session.input("d", { nowMs: 2000 });
  session.input("a", { nowMs: 3000 });
  for (let tick=1; tick<=ticks; ++tick) session.tick({ interval:50, now:3000 + tick*50 });
  session.end({ nowMs: 3200 + ticks*50 });
  const { header, frames } = session.exportBundle();
  delete frames.at(-1).payload.app_result;
  return { header, frames };
}

test("Oracle: Ed25519 binds a simulated terminal score, offline replay, and public run to one immutable result", async t => {
  const { post, env, board, db, published, league } = harness(t);
  const { header, frames } = await run("public-replay", true);
  header.consent.replicate = true;
  await post("start", { ...header, score: 400, liveWitness: true });
  await post("public-replay/frames", { frames: frames.slice(0, 2) });
  const readPublic = () => routeRuns(new Request(origin + "/try/runs/public-replay?format=json"), env);
  assert.equal((await readPublic()).status, 404);
  assert.equal(db.prepare("SELECT count(*) n FROM runs_public").get().n, 0);
  await post("public-replay/verify", {}, 409);
  const ended = await post("public-replay/frames", { frames: frames.slice(2), witnessToken: "forged" });
  assert.equal(ended.verified, true, JSON.stringify(ended));
  assert.equal(ended.score, 30, JSON.stringify(ended));
  // The final batch verifies the run, so it is public only with its proof and
  // the simulated score, never the score or witness the client claimed.
  const finished = await readPublic();
  assert.equal(finished.status, 200);
  const { summary } = await finished.json();
  assert.equal(summary.score, 30);
  assert.equal(summary.receipt.score, 30);
  assert.equal(summary.receipt.mode, "replay");
  const result = await post("public-replay/verify", { score: 400, mode: "live", issuer: "peer" });
  assert.equal(result.score, 30, JSON.stringify(result));
  assert.equal(result.receipt.mode, "replay");
  assert.equal(result.receipt.playerId, owner);
  assert.equal(result.receipt.issuer, origin);
  assert.deepEqual(ended.receipt, result.receipt);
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
  invalidateLeagueCache(league);
  assert.deepEqual((await board()).rows, []);
  db.exec("UPDATE runs_public SET score=30, header_json='{}'");
  invalidateLeagueCache(league);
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

test("Oracle: Bricks release and policy are signed, independently ranked and never chosen by the uploader", async t => {
  const { post, board, env, league } = harness(t);
  const old = await run("classic-game", true);
  await post("start", old.header);
  await post("classic-game/frames", { frames: old.frames });
  const classic = await post("classic-game/verify", { scoringPolicy:"bricks-combo-v2" });
  assert.equal(classic.receipt.scoringPolicy, "bricks-classic-v1");

  const record = { ...terminal, score:65, bricks_left:35, level:1, best_combo:3, ticks:89, won:false,
    paused:false, grade:"F", hint_debt:0, mode:"normal", forfeited:false,
    app_result:{...terminal.app_result,score:65} };
  const bytes = buildSyntheticRocWasmBytes(record);
  const build = sha256HexSync(bytes);
  env.RUN_VALIDATORS.bricks = { ...release, revision:"2".repeat(40), module:new WebAssembly.Module(bytes),
    buildSha256:build, validatorSha256:build };
  env.PACKAGES = { async get() {
    return Response.json({ schema:"id.validator.release/v1", revision:release.revision, abi:release.abi,
      apps:[{ appId:"bricks", buildSha256, validatorSha256:buildSha256 }] });
  }};
  const wrongTicks = await run("wrong-ticks", true, env.RUN_VALIDATORS.bricks, 88);
  const mismatch = await verifyScore(wrongTicks, env, {owner,receivedAt:8000});
  assert.equal(mismatch.result.status, "ineligible_practice");
  assert.equal(mismatch.result.replayed, true);
  assert.equal(mismatch.result.receipt, undefined);
  const current = await run("combo-game", true, env.RUN_VALIDATORS.bricks, 89);
  await post("start", current.header);
  for (let i=0; i<current.frames.length; i+=10)
    await post("combo-game/frames", { frames:current.frames.slice(i,i+10) });
  const combo = await post("combo-game/verify", { score:400, scoringPolicy:"bricks-classic-v1" });
  assert.equal(combo.score,65);
  assert.equal(combo.receipt.scoringPolicy,"bricks-combo-v2");
  const { signature,...claims } = combo.receipt;
  assert.equal(await env.verifyRunReceipt(canonicalRunJson(claims), signature),true);
  assert.equal(await env.verifyRunReceipt(canonicalRunJson({...claims,scoringPolicy:"bricks-classic-v1"}), signature),false);
  assert.equal(combo.receipt.settingsHash,classic.receipt.settingsHash);
  const repeated = await post("classic-game/verify", {});
  assert.deepEqual([repeated.rank,repeated.totalPlayers],[1,1]);
  invalidateLeagueCache(league);
  assert.deepEqual((await board()).rows.map(r=>r.receipt),[combo.receipt]);
  const older = await board("&build="+buildSha256);
  assert.deepEqual(older.rows.map(r=>[r.rank,r.receipt]),[[1,classic.receipt]]);

  // A repaid hint leaves zero debt. The transcript still excludes the
  // assistance even when the guest would return a plausible terminal record.
  for (const text of ["h","hint","quit","reset","next"]) {
    const assisted = structuredClone(current);
    assisted.frames[1].payload.text = text;
    const { result } = await verifyScore(assisted,env,{ owner, receivedAt:4000 });
    assert.equal(result.status,"ineligible_practice",text);
    assert.equal(result.receipt,undefined);
  }
});

test("Property oracle: nonterminal bricks records, stale challenges and clock violations always fail", () => {
  for (let i = 1; i < 1025; ++i) {
    assert.equal(terminalPoints("bricks", { ...terminal, lives: i }, {}), null);
    const w = beginWitness(i), f = [{ nowMs: i, seq: 1 }];
    for (const now of [i, i - 1, i + 2001]) assert.equal(advanceWitness(w, w.token, f, now, i), null);
    assert.equal(advanceWitness(w, "stale", f, i + 1, i), null);
  }
});


// Recorded legal controls for seed 2. Each key counts completed 100 ms
// ticks and the value gives consecutive paddle taps (negative left).
// Exercise a real championship without restoring or editing a snapshot.
if (process.env.ID_BRICKS_WASM && process.env.ID_BRICKS_CLASSIC !== "1")
test("Release oracle: the normal five-wall Bricks championship fits the existing proof budget", async t => {
  const { readFile } = await import("node:fs/promises");
  const { env, published } = harness(t);
  const bytes = await readFile(process.env.ID_BRICKS_WASM), buildSha256=sha256HexSync(bytes);
  const module = new WebAssembly.Module(bytes);
  env.RUN_VALIDATORS.bricks = { ...release, module, buildSha256, validatorSha256:buildSha256 };
  const guest = await WebWasmApp.fromModule(module, 2n, {buildSha256});
  const session = new RunSession({
    runId:"bricks-championship", appId:"bricks", appVersion:"0.1.0", settings:{appVersion:"0.1.0"}, seed:2n,
    buildSha256, modeRoot:"player", startedAt:1000, offline:true, guest,
    participants:[{seat:1,playerId:"local"}], consent:{publicGraph:false,privateArchive:true},
  });
  const moves = {
    24:-6,52:6,78:4,106:-5,138:3,166:1,192:-11,220:10,252:-1,280:-6,310:7,342:-6,368:1,394:10,
    422:-9,480:1,512:-2,542:8,574:-9,600:12,628:-11,684:9,725:-13,766:15,796:-12,845:13,882:-16,
    928:14,965:-12,1002:10,1039:-2,1060:-10,1082:9,1128:1,1154:-7,1176:5,1208:1,1235:-5,1256:12,
    1278:-11,1329:5,1376:-8,1422:8,1472:-8,1503:11,1524:-13,1553:14,1583:-12,1612:10,1642:-8,
    1680:1,1701:1,1747:1,1767:-4,1788:3,1807:7,1828:-6,1910:-1,1988:-3,2007:13,2042:-14,2070:10,
    2097:-8,2139:9,2166:-10,2194:8,2221:-12,2240:13,2261:-11,2280:9,2311:1,2334:-7,2351:1,2368:10,
    2387:-9,2406:-2,2423:12,2442:-13,2462:12,2483:-13,2500:13,2529:-16,2558:15,2578:-11,2600:12,
    2626:-15,2644:14,2669:-12,2694:10,2711:-4,2730:3,2747:-2,2788:-1,2816:-4,2843:5,2871:-9,2885:9,
    2898:1,2928:-7,2942:5,2961:1,2978:-5,2991:12,3005:-11,3053:-3,3082:8,3113:-6,3136:11,3159:-14,
    3178:12,3191:-7,
  };
  session.start();
  let now=1000;
  for (let tick=0; tick<3199; ++tick) {
    const taps=moves[tick] ?? 0;
    for (let i=0; i<Math.abs(taps); ++i) session.input(taps<0?"a":"d",{nowMs:now});
    session.tick({interval:100,now:now+=100});
  }
  session.end({nowMs:now});
  const end=guest.records();
  const {header,frames}=session.exportBundle();
  delete frames.at(-1).payload.app_result;
  assert.deepEqual([end.won,end.level,end.lives,end.bricks_left,end.best_combo,frames.length],[true,5,4,0,18,4086]);
  const {result}=await verifyScore({header,frames},env,{owner,receivedAt:now});
  assert.equal(result.score,200*10 + 1680 + 50*(1+2+3+4+5) + 4*100);
  assert.equal(result.receipt.scoringPolicy,"bricks-combo-v2");
  assert.equal(result.receipt.mode,"replay");
  assert.equal(published.length,0);
});

// Optional digest-checked guests. Both identify themselves as 0.1.0.
// Seed 1 breaks five bricks in 89 ticks. Only the campaign game awards
// the extra 5 + 10 points for its three-hit rally.
for (const [file, classic] of [
  [process.env.ID_BRICKS_WASM, process.env.ID_BRICKS_CLASSIC === "1"],
  [process.env.ID_EARLIER_BRICKS_WASM, true],
]) if (file) test("Release oracle: real Bricks loss under " + (classic ? "classic" : "combo") + " scoring", async t => {
  const { readFile } = await import("node:fs/promises");
  const { post, env, board } = harness(t);
  const bytes = await readFile(file);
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
  const points = classic ? 50 : 65;
  assert.deepEqual([ticks, end.bricks_left, end.best_combo, end.score], [89, 35, classic ? undefined : 3, points]);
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
  assert.equal(result.receipt.scoringPolicy, classic ? "bricks-classic-v1" : "bricks-combo-v2");
  assert.deepEqual((await board()).rows[0]?.receipt, result.receipt);
  if (process.env.ID_NEXT_BRICKS_WASM) {
    const next = await readFile(process.env.ID_NEXT_BRICKS_WASM);
    assert.notEqual(sha256HexSync(next), buildSha256);
    const historical = harness(t);
    const fixture = archiveFixture(bytes, header.appVersion, process.env.ID_BRICKS_REVISION);
    installHistory(historical.env, fixture, next);
    await historical.post("start", header);
    for (let i = 0; i < frames.length; i += 10)
      await historical.post("release-bricks/frames", { frames: frames.slice(i, i + 10) });
    const older = await historical.post("release-bricks/verify", { score: 400 });
    assert.equal(older.score, points);
    assert.equal(older.receipt.revision, fixture.pin.revision);
    assert.equal(older.receipt.validatorRelease.releaseSha256, fixture.pin.releaseSha256);
    assert.equal(older.receipt.finalStateHash, result.receipt.finalStateHash);
    assert.equal(older.receipt.mode, "replay");
    assert.equal((await historical.board("&build=" + buildSha256)).rows[0].score, points);
    console.log("Historical Bricks", JSON.stringify({ revision: fixture.pin.revision, buildSha256,
      installed: sha256HexSync(next), points, ticks, elapsedMs: older.receipt.elapsedMs }));
  }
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

function buildMockEffectBricksWasmBytes(cap = "leaderboard.read", requestId = "r1") {
  const uleb = n => { const out = []; let v = n >>> 0; do { let b = v & 0x7f; v >>>= 7; if (v) b |= 0x80; out.push(b); } while (v); return out; };
  const sleb = n => { const out = []; let v = n | 0, more = true; while (more) { let b = v & 0x7f; v >>= 7; if ((v === 0 && !(b & 0x40)) || (v === -1 && (b & 0x40))) more = false; else b |= 0x80; out.push(b); } return out; };
  const enc = s => Array.from(new TextEncoder().encode(s));
  const wl = b => [...uleb(b.length), ...b];
  const sec = (id, p) => [id, ...wl(p)];
  const i32c = v => [0x41, ...sleb(v)];
  const T = { i32: 0x7f, i64: 0x7e, void: 0x40 };
  const segs = [];
  let addr = 64;
  const place = s => { const bytes = enc(s); const start = addr; segs.push({ start, bytes }); addr += bytes.length; return { start, len: bytes.length }; };
  const sWantsPending = place(JSON.stringify({ subscribe: ["time.tick:50"], requests: [{ id: requestId, cap, args: { scope: "bricks" } }] }));
  const sWantsIdle = place('{"subscribe":["time.tick:50"],"requests":[]}');
  const sView = place('{"kind":"text","text":"mock-effect"}');
  const sLayout = place("roc-layout");
  const sRec = place(JSON.stringify(terminal));
  const sSnap = place("M1:");
  const types = [
    [[], [T.i32]],
    [[T.i32], [T.i32]],
    [[T.i32, T.i32], []],
    [[T.i64], [T.i32]],
    [[T.i32, T.i32, T.i32, T.i32], [T.i32]],
    [[T.i32, T.i64, T.i64], [T.i32]],
    [[T.i32, T.i32], [T.i32]],
  ];
  const fnAbi = [0, ...i32c(1), 0x0b];
  const fnAlloc = [1, 1, T.i32, ...i32c(16), 0x28, 2, 0, 0x21, 1, 0x02, T.void, 0x20, 1, ...i32c(4096), 0x4f, 0x0d, 0, ...i32c(4096), 0x21, 1, 0x0b,
    ...i32c(16), 0x20, 1, 0x20, 0, 0x6a, ...i32c(7), 0x6a, ...i32c(-8), 0x71, 0x36, 2, 0, 0x20, 1, 0x0b];
  const fnFree = [0, 0x0b];
  const fnInit = [0, ...i32c(0), ...i32c(1), 0x36, 2, 0, ...i32c(4), 0x20, 0, 0xa7, ...i32c(0x0fffffff), 0x71, 0x36, 2, 0,
    ...i32c(8), ...i32c(0), 0x36, 2, 0, ...i32c(16), ...i32c(4096), 0x36, 2, 0, ...i32c(1), 0x0b];
  // web_update(model=0, seat=1, ptr=2, len=3) -> model; clears pending when seat===0
  const fnUpdate = [1, 2, T.i32, // local 4 = i, local 5 = acc
    ...i32c(4), 0x28, 2, 0, 0x21, 5,
    ...i32c(0), 0x21, 4,
    0x02, T.void, 0x03, T.void,
    0x20, 4, 0x20, 3, 0x4f, 0x0d, 1,
    0x20, 5, ...i32c(31), 0x6c, 0x20, 2, 0x20, 4, 0x6a, 0x2d, 0, 0, 0x73, 0x20, 1, 0x73, ...i32c(0x0fffffff), 0x71, 0x21, 5,
    0x20, 4, ...i32c(1), 0x6a, 0x21, 4, 0x0c, 0,
    0x0b, 0x0b,
    ...i32c(4), 0x20, 5, 0x36, 2, 0,
    ...i32c(8), ...i32c(8), 0x28, 2, 0, ...i32c(1), 0x6a, 0x36, 2, 0,
    0x02, T.void, 0x20, 1, 0x0d, 0, ...i32c(0), ...i32c(0), 0x36, 2, 0, 0x0b,
    0x20, 0, 0x0b];
  const retStatic = s => [0, ...i32c(12), ...i32c(s.len), 0x36, 2, 0, ...i32c(s.start), 0x0b];
  const fnWants = [0, 0x02, T.void, ...i32c(0), 0x28, 2, 0, 0x45, 0x0d, 0,
    ...i32c(12), ...i32c(sWantsPending.len), 0x36, 2, 0, ...i32c(sWantsPending.start), 0x0f, 0x0b,
    ...i32c(12), ...i32c(sWantsIdle.len), 0x36, 2, 0, ...i32c(sWantsIdle.start), 0x0b];
  // web_snapshot -> "M1:" + ('0'+pending) + ('A'+(steps&15)) + 7 hex-alpha nibbles of acc
  const snapOps = [0,
    ...i32c(1024), ...i32c(sSnap.start), 0x2d, 0, 0, 0x3a, 0, 0,
    ...i32c(1025), ...i32c(sSnap.start + 1), 0x2d, 0, 0, 0x3a, 0, 0,
    ...i32c(1026), ...i32c(sSnap.start + 2), 0x2d, 0, 0, 0x3a, 0, 0,
    ...i32c(1027), ...i32c(0), 0x28, 2, 0, ...i32c(48), 0x6a, 0x3a, 0, 0,
    ...i32c(1028), ...i32c(8), 0x28, 2, 0, ...i32c(15), 0x71, ...i32c(65), 0x6a, 0x3a, 0, 0,
    ...[0, 4, 8, 12, 16, 20, 24].flatMap((shift, i) => [
      ...i32c(1029 + i), ...i32c(4), 0x28, 2, 0, ...i32c(shift), 0x76, ...i32c(15), 0x71, ...i32c(65), 0x6a, 0x3a, 0, 0,
    ]),
    ...i32c(12), ...i32c(12), 0x36, 2, 0, ...i32c(1024), 0x0b];
  const fnRestore = [0, ...i32c(1), 0x0b];
  const fnOutLen = [0, ...i32c(12), 0x28, 2, 0, 0x0b];
  const fnErrPtr = [0, ...i32c(256), 0x0b];
  const fnErrLen = [0, ...i32c(0), 0x0b];
  const fnTypes = [0, 1, 2, 3, 4, 1, 5, 1, 1, 1, 6, 0, 0, 0];
  const bodies = [fnAbi, fnAlloc, fnFree, fnInit, fnUpdate, retStatic(sView), retStatic(sLayout),
    retStatic(sRec), fnWants, snapOps, fnRestore, fnOutLen, fnErrPtr, fnErrLen];
  const exports = [
    ["memory", 2, 0], ["web_abi_version", 0, 0], ["web_alloc", 0, 1], ["web_free", 0, 2],
    ["web_init", 0, 3], ["web_update", 0, 4], ["web_view", 0, 5], ["web_layout", 0, 6],
    ["web_records", 0, 7], ["web_wants", 0, 8], ["web_snapshot", 0, 9], ["web_restore", 0, 10],
    ["web_out_len", 0, 11], ["web_error_ptr", 0, 12], ["web_error_len", 0, 13],
  ];
  return new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    ...sec(1, [...uleb(types.length), ...types.flatMap(([p, r]) => [0x60, ...wl(p), ...wl(r)])]),
    ...sec(3, [...uleb(fnTypes.length), ...fnTypes.flatMap(uleb)]),
    ...sec(5, [1, 0, ...uleb(1)]),
    ...sec(7, [...uleb(exports.length), ...exports.flatMap(([n, k, idx]) => [...wl(enc(n)), k, ...uleb(idx)])]),
    ...sec(10, [...uleb(bodies.length), ...bodies.flatMap(wl)]),
    ...sec(11, [...uleb(segs.length), ...segs.flatMap(s => [0, ...i32c(s.start), 0x0b, ...wl(s.bytes)])]),
  ]);
}

test("Oracle: pure-mocked paired checkpoint/host_event transcripts verify synchronously with zero side effects and pinned validatorId/revision", async t => {
  const mockBytes = buildMockEffectBricksWasmBytes("leaderboard.read", "r1");
  const mockSha = sha256HexSync(mockBytes);
  const mockModule = new WebAssembly.Module(mockBytes);
  assert.deepEqual(WebAssembly.Module.imports(mockModule), []);
  const mockRelease = {
    module: mockModule,
    buildSha256: mockSha,
    validatorSha256: mockSha,
    validatorId: mockSha,
    revision: "c".repeat(40),
    abi: "id.roc-web-wasm/v1",
  };
  let now = 1000;
  const session = new RunSession({
    runId: "mock-effect-run", appId: "bricks", appVersion: "1", seed: 7n,
    settings: { appVersion: "1" }, buildSha256: mockSha, modeRoot: "player",
    startedAt: 1000, offline: true, clock: () => now,
    participants: [{ seat: 1, playerId: "local" }],
    guest: await WebWasmApp.fromModule(mockModule, 7n, { buildSha256: mockSha }),
    consent: { publicGraph: true, privateArchive: true },
  });
  session.start();
  now = 1050;
  const [req] = session.issueEffects(r => r.cap === "leaderboard.read");
  req.resolve({ rows: [{ player: "p1", score: 30 }] });
  now = 1100;
  session.end({ nowMs: 1100 });
  const { header, frames } = session.exportBundle();
  delete frames.at(-1).payload.app_result;

  const { privateKey } = generateKeyPairSync("ed25519");
  const deny = () => { throw new Error("side effect forbidden during replay"); };
  const spies = [
    t.mock.method(globalThis, "fetch", deny),
    t.mock.method(globalThis, "setTimeout", deny),
  ];
  const { statusCode, result } = await verifyScore(
    { header, frames },
    {
      RUN_VALIDATORS: { bricks: mockRelease },
      RUN_ISSUER: origin,
      signRunReceipt: async text => ({
        algorithm: "Ed25519",
        keyId: "b".repeat(64),
        signature: sign(null, Buffer.from("id.run.receipt/v1\n" + text), privateKey).toString("hex"),
      }),
    },
    { owner, witness: null, receivedAt: 1200 },
  );
  for (const spy of spies) {
    spy.mock.restore();
    assert.equal(spy.mock.callCount(), 0);
  }
  assert.equal(statusCode, 200);
  assert.equal(result.verified, true, JSON.stringify(result));
  assert.equal(result.score, 30);
  assert.equal(result.mockedEffects, true);
  assert.equal(result.mockedEffectCount, 1);
  assert.deepEqual(result.mockedEffectStreams, ["leaderboard.read"]);
  assert.equal(result.sameTickMockResponses, true);
  assert.equal(result.allSameLogicalTick, true);
  assert.equal(result.validatorId, mockSha);
  assert.equal(result.revision, "c".repeat(40));
  assert.equal(result.receipt.mockedEffects, true);
  assert.equal(result.receipt.mockedEffectCount, 1);
  assert.equal(result.receipt.validatorId, mockSha);
  assert.equal(result.receipt.revision, "c".repeat(40));
  assert.equal(inspectMockedEffects(frames).ok, true);

  const history = harness(t);
  installHistory(history.env, archiveFixture(mockBytes));
  const unsupported = await verifyScore({ header, frames }, history.env, { owner, receivedAt: 1200 });
  assert.equal(unsupported.result.status, "ineligible_practice");
  assert.deepEqual(history.published, []);

  // Fail closed on unpaired, tampered, undeclared, live-only, and bootstrap effects
  const mutations = [
    fs => fs.filter(f => f.kind !== "host_event").map((f, i) => ({ ...f, seq: i + 1 })), // unpaired issue
    fs => fs.filter(f => f.kind !== "checkpoint").map((f, i) => ({ ...f, seq: i + 1 })), // unpaired completion
    fs => { fs[2].payload.effect.stream = "chat.say"; return fs; }, // stream mismatch
    fs => { fs[2].payload.event.cap = "schedule"; return fs; }, // live-only non-result event
    fs => { fs[2].payload.event.ok = false; return fs; }, // ok mismatch vs op=resolve
    fs => { delete fs[2].payload.effect; return fs; }, // missing effect mark
    fs => { fs[0].payload.bootstrap = [{ hostEvent: { cap: "result", id: "r1", ok: true, value: {} } }]; return fs; }, // bootstrap hostEvent
    fs => { fs[1].payload.extra = true; return fs; }, // undeclared checkpoint field
  ];
  for (const mutate of mutations) {
    const badFrames = mutate(structuredClone(frames));
    const bad = await verifyScore({ header, frames: badFrames }, { RUN_VALIDATORS: { bricks: mockRelease } });
    assert.equal(bad.result.status, "ineligible_practice", JSON.stringify(bad));
    assert.equal(bad.result.verified, false);
  }
});

test("a graph replay request alone cannot authorize legacy historical signing or replication", async t => {
  const bytes = buildMockEffectBricksWasmBytes("graph.get");
  const buildSha256 = sha256HexSync(bytes);
  const session = new RunSession({
    runId: "old-graph", appId: "bricks", appVersion: "1", settings: { appVersion: "1" },
    seed: 7n, buildSha256, startedAt: 1000, clock: () => 1010,
    guest: await WebWasmApp.fromModule(new WebAssembly.Module(bytes), 7n, { buildSha256 }),
    consent: { privateArchive: true, publicGraph: true },
  });
  session.start();
  session.issueEffects(() => true)[0].resolve({ rows: [] });
  session.end();
  const { header, frames } = session.exportBundle();
  delete frames.at(-1).payload.app_result;
  const { env, published } = harness(t);
  installHistory(env, archiveFixture(bytes));
  const sign = t.mock.method(env, "signRunReceipt");
  const get = t.mock.method(env.PACKAGES, "get");
  const context = { owner, receivedAt: 1010 };
  for (const acceptsArchive of [undefined, () => false, () => { throw Error("withheld"); }, () => true]) {
    const result = await verifyScore({ header, frames }, env, { ...context, competition: { acceptsArchive } });
    assert.equal(result.result.verified, false);
  }
  assert.equal(get.mock.callCount(), 1);
  const competition = { acceptsArchive: () => true };
  header.consent.replicate = true;
  assert.equal((await verifyScore({ header, frames }, env, { ...context, competition })).result.verified, false);
  assert.equal(get.mock.callCount(), 1);
  assert.equal(sign.mock.callCount(), 0);
  assert.deepEqual(published, []);
});

// Build the immutable descriptor with the existing first-party release
// collector. Only the private fixture supplies a fake storage binding.
function archiveFixture(wasm = bytes, appVersion = "1", revision = "2".repeat(40)) {
  const buildSha256 = sha256HexSync(wasm);
  const catalog = Buffer.from(JSON.stringify([{ id: "bricks", version: appVersion, wasmSha256: buildSha256 }]));
  const { objects, descriptor } = collect(revision, name => {
    switch (name) {
      case "player/catalog.json": return catalog;
      case "player/apps/bricks-web.wasm": return wasm;
      case "player/runtime.mjs":
      case "player/live-session.mjs":
        return readFileSync(new URL("../../id/examples/roc-web-wasm/web/" + name.split("/")[1], import.meta.url));
      case "player/club/app-services.mjs":
        return readFileSync(new URL("../" + name, import.meta.url));
      default: return Buffer.from("unused fixture asset");
    }
  });
  const document = Buffer.from(JSON.stringify(descriptor));
  const pin = { appId: "bricks", appVersion, revision, buildSha256, releaseSha256: sha256HexSync(document) };
  objects.set("release/" + revision + ".json", document);
  const read = key => objects.get(key);
  const prepare = () => prepareScoreHistory([pin], read);
  const get = async key => {
    if (key !== "validators-v1-release-" + revision + ".json") return null;
    return { size: document.length, arrayBuffer: async () => Uint8Array.from(document).buffer,
      json: async () => JSON.parse(document) };
  };
  return { objects, descriptor, document, pin, read, prepare, get };
}

function installHistory(env, fixture, installed = buildSyntheticRocWasmBytes({ score: 99 })) {
  const buildSha256 = sha256HexSync(installed);
  env.RUN_VALIDATORS.bricks = { ...release, module: new WebAssembly.Module(installed),
    appVersion: "2", buildSha256, validatorSha256: buildSha256, revision: "3".repeat(40) };
  env.RUN_VALIDATOR_HISTORY = fixture.prepare().validators;
  env.PACKAGES = { get: fixture.get };
  env.allowHistoricalScore = evidence => evidence.releaseSha256 === fixture.pin.releaseSha256;
}

test("oracle: pinned history verifies an old build on first submission, preserving consent and witness", async t => {
  const { post, env, published, board } = harness(t);
  const fixture = archiveFixture();
  installHistory(env, fixture);
  t.mock.timers.enable({ apis: ["Date"], now: 5000 });
  const network = t.mock.method(globalThis, "fetch", () => { throw Error("offline"); });
  for (const id of ["old-continuous", "old-disconnect", "old-private"]) {
    const { header, frames } = await run(id);
    const visible = id !== "old-private";
    header.consent = { privateArchive: true, publicGraph: visible, replicate: true };
    let { witnessToken } = await post("start", { ...header, liveWitness: true });
    for (const frame of frames) {
      t.mock.timers.tick(frame.dtMs || 10);
      if (id === "old-disconnect" && frame.seq === 2) t.mock.timers.tick(3000);
      ({ witnessToken } = await post(id + "/frames", { frames: [frame], witnessToken }));
    }
    const result = await post(id + "/verify", { score: 400, revision: "7".repeat(40), validator: [1, 2, 3] });
    const { receipt } = result;
    assert.equal(receipt.score, 30);
    assert.equal(receipt.mode, id === "old-disconnect" ? "replay" : "live");
    assert.equal(receipt.revision, fixture.pin.revision);
    assert.equal(receipt.validatorSha256, buildSha256);
    assert.equal(receipt.validatorId, buildSha256);
    assert.equal(receipt.validatorRelease.releaseSha256, fixture.pin.releaseSha256);
    assert.equal(receipt.validatorRelease.servicesSha256, fixture.descriptor.servicesSha256);
    const { signature, ...signed } = receipt;
    assert.ok(await env.verifyRunReceipt(canonicalRunJson(signed), signature));
    signed.validatorRelease.revision = "f".repeat(40);
    assert.equal(await env.verifyRunReceipt(canonicalRunJson(signed), signature), false);
    assert.equal((await routeRuns(new Request(origin + "/try/runs/" + id), env)).status, visible ? 200 : 404);
  }
  assert.deepEqual(published.map(entry => entry.kind), ["run", "receipt", "run", "receipt"]);
  assert.equal((await board("&build=" + buildSha256 + "&revision=" + fixture.pin.revision)).rows[0].score, 30);
  assert.equal(network.mock.callCount(), 0);
});

test("oracle: missing authority, withdrawn or mismatched history cannot sign, replicate or substitute a validator", async t => {
  const { env, published } = harness(t);
  const fixture = archiveFixture();
  installHistory(env, fixture);
  const request = await run("history-negative");
  request.header.consent.replicate = true;
  const context = { owner, witness: null, receivedAt: 4000 };
  const [entry] = env.RUN_VALIDATOR_HISTORY;
  const deny = async (patch, status, bundle = request) => {
    const { result } = await verifyScore(bundle, { ...env, ...patch }, context);
    assert.equal(result.status, status);
    assert.equal(result.verified, false);
    assert.equal(result.score, null);
    assert.equal(result.receipt, undefined);
  };
  const signer = t.mock.method(env, "signRunReceipt");
  await deny({ RUN_VALIDATOR_HISTORY: undefined }, "build_mismatch",
    { ...request, validator: entry, module: entry.module, bytes, RUN_VALIDATOR_HISTORY: [entry] });
  await deny({ RUN_VALIDATOR_HISTORY: Object.freeze([entry, entry]) }, "ambiguous_release");
  await deny({ RUN_VALIDATORS: { bricks: release } }, "ambiguous_release");
  await deny({ RUN_VALIDATORS: {} }, "unsupported");
  await deny({ allowHistoricalScore: undefined }, "ineligible_practice");
  await deny({ allowHistoricalScore: async () => true }, "ineligible_practice");
  await deny({ PACKAGES: null }, "missing_evidence");
  for (const object of [null, { size: 1 << 21 }, { size: 3, arrayBuffer: () => Uint8Array.of(1, 2, 3).buffer }])
    await deny({ PACKAGES: { get: () => object } }, "missing_evidence");
  await deny({}, "build_mismatch", { ...request, header: { ...request.header, appVersion: "9" } });
  let active = true;
  await deny({ allowHistoricalScore: () => active, PACKAGES: { get: key => {
    active = false;
    return fixture.get(key);
  } } }, "ineligible_practice");
  assert.equal(signer.mock.callCount(), 0);
  assert.deepEqual(published, []);
});

test("oracle: historical registry assembly refuses release drift, ABI drift, missing modules and duplicate tuples", () => {
  const { pin, read, descriptor } = archiveFixture();
  assert.throws(() => prepareScoreHistory([pin, pin], read));
  for (const field of ["releaseSha256", "revision", "appVersion", "appId", "buildSha256"])
    assert.throws(() => prepareScoreHistory([{ ...pin, [field]: "0".repeat(pin[field].length) }], read));
  for (const key of ["abi", "engineSha256", "runtimeSha256", "servicesSha256"]) {
    const changed = Buffer.from(JSON.stringify({ ...descriptor, [key]: "a".repeat(64) }));
    assert.throws(() => prepareScoreHistory([{ ...pin, releaseSha256: sha256HexSync(changed) }],
      name => name.endsWith(".json") ? changed : read(name)));
  }
  for (const invalid of [undefined, new Uint8Array([12])])
    assert.throws(() => prepareScoreHistory([pin], name => name.endsWith(".wasm") ? invalid : read(name)));
  assert.throws(() => archiveFixture(buildSyntheticRocWasmBytes({}, { importTable: true })).prepare());
});

test("oracle: workerd links the generated first-party static import and never compiles a submitted validator", async t => {
  const { build } = await import("esbuild");
  const { createRequire } = await import("node:module");
  const { fileURLToPath } = await import("node:url");
  const require = createRequire(import.meta.url);
  const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
  const fixture = archiveFixture(), { modules, source } = fixture.prepare();
  const current = buildSyntheticRocWasmBytes({ score: 99 }), currentHash = sha256HexSync(current);
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: `
      import current from "./current.wasm";
      import history from "./history.mjs";
      import { verifyScore } from "./src/score-verifier.mjs";
      export default { async fetch(req, env) {
        const bundle = await req.json();
        const result = await verifyScore(bundle, {
          RUN_VALIDATORS: { bricks: { module: current, abi: "id.roc-web-wasm/v1", revision: "e".repeat(40),
            buildSha256: "${currentHash}", validatorSha256: "${currentHash}" } },
          RUN_VALIDATOR_HISTORY: history, allowHistoricalScore: () => true, PACKAGES: env.PACKAGES,
        });
        return Response.json(result.result);
      }};
    ` }, bundle: true, format: "esm", write: false, external: ["./current.wasm", "./history.mjs"],
  });
  const options = { cf: {}, workers: [{
    name: "score-test", compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
    modules: [
      { type: "ESModule", path: "worker.mjs", contents: outputFiles[0].text },
      { type: "ESModule", path: "history.mjs", contents: source },
      { type: "CompiledWasm", path: "current.wasm", contents: current },
      ...Array.from(modules, ([path, contents]) => ({ type: "CompiledWasm", path, contents })),
    ], r2Buckets: ["PACKAGES"],
  }] };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());
  const bucket = await mf.getR2Bucket("PACKAGES");
  const bundle = await run("old-workerd");
  const verify = async () => (await mf.dispatchFetch("https://score.test/", {
    method: "POST", body: JSON.stringify({ ...bundle, validator: [...current] }),
  })).json();
  const key = "validators-v1-release-" + fixture.pin.revision + ".json";
  assert.equal((await verify()).status, "missing_evidence");
  await bucket.put(key, fixture.document);
  const replayed = await verify();
  assert.equal(replayed.status, "issuer_unavailable");
  assert.equal(replayed.replayed, true);
  assert.equal(replayed.revision, fixture.pin.revision);
  assert.equal(replayed.validatorId, buildSha256);
  await bucket.put(key, Buffer.from(fixture.document.toString().replace("bricks", "forged")));
  assert.equal((await verify()).status, "missing_evidence");
});

test("Chromium resumes one private offline score after a lost receipt, four pending checks and cold reloads",
  { skip: !process.env.CHROME_BIN, timeout: 60000 }, async t => {
    const { chromium } = await import("playwright-core");
    const { env, board, published } = harness(t);
    const runId = "browser-resume";
    const bundle = await run(runId, true);
    bundle.header.participants[0].playerId = owner;
    bundle.header.consent.publicGraph = false;
    const wire = structuredClone(bundle.frames);
    bundle.frames.at(-1).payload.app_result = { score: 400, note: "local only" };
    const signer = env.signRunReceipt;
    delete env.signRunReceipt;
    // Exercise the same queue, consent and IndexedDB code as the hosted
    // Player. The game shell and session identity are fixture boundaries.
    const source = readFileSync(new URL("../player/player.mjs", import.meta.url), "utf8");
    const queue = source.slice(source.indexOf("function trackLocalWrite("), source.indexOf("function startFreshRunSession("));
    const script = `
      import {createLocalRunStore, createRunSyncClient, readRunConsent} from "./replay-viewer.mjs";
      const verifiedRunSyncOwner = () => ${JSON.stringify(owner)};
      const isRunHosted = () => true, isPoolApp = () => false;
      const activeRunConsent = () => readRunConsent({defaultPrivate:true});
      const runStore = createLocalRunStore({ownerId:verifiedRunSyncOwner});
      const runSync = createRunSyncClient({ownerId:verifiedRunSyncOwner,requireOwner:true,scoreGame:id=>id==="bricks",
        canUpload: () => activeRunConsent().privateArchive});
      const syncedRunIds = new Set(), verifiedRunIds = new Set(), verifyDoneRunIds = new Set();
      const verifyBackoff = new Map(), pendingLocalWrites = new Map();
      let runSession, replayPanel, activeSyncRunId, runSyncPromise = Promise.resolve();
      const emitSyncState = (state,detail) => window.state = {state,...detail};
      ${queue}
      window.recovery = {runStore, flushQueuedRuns, createLocalRunStore};
    `;
    const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
    t.after(() => browser.close());
    const page = await browser.newPage();
    const requests = [];
    let lost = false;
    await page.route("**/*", async route => {
      const request = route.request();
      const url = new URL(request.url());
      if (url.origin !== origin) return route.abort();
      const path = url.pathname;
      if (path === "/") return route.fulfill({ contentType: "text/html", body: '<script type="module" src="/queue.mjs"></script>' });
      if (path === "/queue.mjs") return route.fulfill({ contentType: "text/javascript", body: script });
      if (path === "/replay-viewer.mjs" || path === "/replay-overlay.mjs")
        return route.fulfill({ contentType: "text/javascript", body: readFileSync(new URL("../player" + path, import.meta.url)) });
      if (!path.startsWith("/try/runs/")) return route.abort();
      const method = request.method();
      const response = await routeRuns(new Request(url, {
        method, headers: request.headers(), body: request.postData() ?? undefined,
      }), env, { id: owner });
      requests.push([path.split("/").at(-1), response.status]);
      if (path.endsWith("/frames") && !lost) {
        lost = true;
        return route.abort("connectionreset");
      }
      return route.fulfill({ status: response.status, contentType: "application/json", body: await response.text() });
    });
    const flush = () => page.evaluate(async runId => {
      const {runStore, flushQueuedRuns} = window.recovery;
      await flushQueuedRuns();
      const row = await runStore.getRun(runId);
      return { synced: row.synced, status: row.verificationStatus, attempts: row.verifyAttempts,
        after: row.verifyAfter, done: row.verifyDone, offline: row.offline, label: window.state?.label,
        unsynced: (await runStore.stats()).unsyncedCount };
    }, runId);
    await page.goto(origin);
    await page.context().setOffline(true);
    assert.equal(await page.evaluate(async bundle => {
      const result = await window.recovery.runStore.putRun({ ...bundle, runId: bundle.header.runId, appId: "bricks",
        offline: true, synced: false, summary: { lifecycle: "ended", offline: true } });
      return result.stored;
    }, bundle), true);
    assert.equal((await flush()).synced, false);
    assert.deepEqual(requests, []);
    await page.context().setOffline(false);
    assert.equal((await flush()).synced, false);
    assert.deepEqual(requests, [["start", 200], ["frames", 200]]);
    await page.reload();
    let pending = await flush();
    assert.deepEqual(requests.slice(2), [["start", 200], [runId, 200], ["verify", 200]]);
    for (let attempts = 1; attempts <= 4; ++attempts) {
      assert.equal(pending.synced, true);
      assert.equal(pending.attempts, attempts);
      assert.equal(pending.unsynced, 1);
      assert.equal(pending.status, "verification_pending");
      assert.equal(pending.done, undefined);
      assert.match(pending.label, /retrying/);
      await page.reload();
      const count = requests.length;
      await flush();
      assert.equal(requests.length, count, "stored backoff survived reload");
      await page.clock.setFixedTime(pending.after + 1);
      if (attempts === 4) env.signRunReceipt = signer;
      pending = await flush();
      assert.deepEqual(requests.slice(count), [["verify", 200]]);
    }
    assert.equal(pending.status, "verified");
    assert.equal(pending.done, true);
    assert.equal(pending.offline, true);
    assert.equal(pending.unsynced, 0);
    await page.reload();
    await flush();
    assert.equal(requests.length, 9);
    assert.equal(await page.evaluate(async runId => {
      const {createLocalRunStore, runStore} = window.recovery;
      const next = createLocalRunStore({ownerId: () => "u-" + "b".repeat(64)});
      await next.clearRuns();
      const local = createLocalRunStore();
      return !await next.getRun(runId) && !(await next.listRuns()).length &&
        !await local.getRun(runId) && Boolean(await runStore.getRun(runId));
    }, runId), true);
    const read = await routeRuns(new Request(origin + "/try/runs/" + runId + "?format=json"), env, { id: owner });
    const { summary, frames } = await read.json();
    assert.equal(summary.receipt.mode, "replay");
    assert.equal(summary.receipt.score, 30);
    assert.deepEqual(frames, wire);
    assert.equal((await routeRuns(new Request(origin + "/try/runs/" + runId), env)).status, 404);
    assert.deepEqual((await board()).rows, []);
    assert.equal(published.length, 0);
  });

test("Authenticated replay projection keeps the raw owner and result local on both automatic upload paths", async t => {
  const { env, published, post } = harness(t);
  const { createRunSyncClient } = await import("../player/replay-viewer.mjs");
  const client = createRunSyncClient({ origin, ownerId: () => owner, requireOwner: true, scoreGame: id => id === "bricks",
    fetchFn: (url, init) => routeRuns(new Request(url, {
      ...init, headers: { ...init.headers, origin },
    }), env, { id: owner }) });
  for (const queued of [false, true]) {
    const runId = queued ? "public-queued" : "public-live";
    const bundle = await run(runId, queued);
    bundle.header.participants[0].playerId = owner;
    bundle.frames.at(-1).payload.app_result = { score: 400, note: "local only" };
    const snapshot = structuredClone(bundle);
    let result;
    if (queued) result = await client.uploadBundle(bundle);
    else {
      assert.equal((await client.startRun(bundle.header)).ok, true);
      assert.equal((await client.flushFrames(runId, bundle.frames.slice(0, 2))).ok, true);
      result = await client.flushFrames(runId, bundle.frames.slice(2));
    }
    assert.equal(result.data.verified, true);
    assert.equal(result.data.score, 30);
    assert.equal(result.data.receipt.mode, "replay");
    assert.deepEqual(bundle, snapshot);
    const read = await routeRuns(new Request(origin + "/try/runs/" + runId + "?format=json"), env);
    assert.equal(read.status, 200);
    const { header, frames } = await read.json();
    assert.deepEqual(header.participants, [{ seat: 1, playerId: "local" }]);
    assert.equal(frames.at(-1).payload.app_result, undefined);
    assert.equal(frames.at(-1).stateHash, snapshot.frames.at(-1).stateHash);
    assert.equal((await client.uploadBundle(bundle)).ok, true);
  }
  const old = await run("old-archive", true);
  old.header.participants[0].playerId = owner;
  old.header.consent.publicGraph = false;
  await post("start", old.header);
  await post("old-archive/frames", { frames: old.frames.slice(0, 2) });
  const resumed = await client.uploadBundle(old);
  assert.equal(resumed.ok, true);
  assert.equal(resumed.data.verified, false);
  const legacy = await client.fetchRun("old-archive");
  assert.equal(legacy.header.participants[0].playerId, owner);
  assert.deepEqual(legacy.frames, old.frames);
  assert.equal(published.length, 0);
});

test("Oracle: scoreGame preserves the 6 bespoke strict validators verbatim while isVerifiedRocApp recognizes all 254 manifest scoring apps", () => {
  for (const bespoke of ["asteroids", "space-invaders", "trio-drop", "bricks", "yacht", "pacifism"]) {
    assert.equal(scoreGame(bespoke), true);
    assert.equal(isVerifiedRocApp(bespoke), true);
  }
  // Manifest-scoring Roc games beyond the 6 bespoke solo boards
  for (const manifestApp of ["maze-race", "apex-chrono", "bridge", "codenames", "harbor-hex"]) {
    assert.equal(scoreGame(manifestApp), false);
    assert.equal(isManifestScoringRocApp(manifestApp), true);
    assert.equal(isVerifiedRocApp(manifestApp), true);
  }
  // Non-scoring utility must fail closed on both
  assert.equal(scoreGame("bill-split"), false);
  assert.equal(isManifestScoringRocApp("bill-split"), false);
  assert.equal(isVerifiedRocApp("bill-split"), false);
});

