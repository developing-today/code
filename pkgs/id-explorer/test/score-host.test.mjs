import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import test from "node:test";
import { RunSession, sha256HexSync } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { collect } from "../archive-validators.mjs";
import { digest } from "../graph/pack.mjs";
import { leagueResponse } from "../src/league.mjs";
import { runServices } from "../src/run-evidence.mjs";
import { routeRuns, serveRuns } from "../src/runs.mjs";
import { scoreBoards } from "../src/score-boards.mjs";
import { privateScoreHost } from "../src/score-host.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

const issuer = "https://scores.invalid", appId = "trio-drop";
const alice = "u-" + "a".repeat(64), bob = "u-" + "b".repeat(64);
const name = alice + "/rules/level";
const encode = value => new TextEncoder().encode(value);
const protection = { designated: false, featured: false, publisherRequested: false, approved: false };

function game(appVersion, score) {
  const args = { name };
  const bytes = buildSyntheticRocWasmBytes({
    score, phase: "over", app_result: { app_id: appId, players: ["player"], outcome: "finished", result_kind: "score" },
  }, { wants: JSON.stringify({ requests: [{ id: "level", cap: "graph.get", args }] }), afterUpdateWants: "{}" });
  const buildSha256 = sha256HexSync(bytes);
  const release = { appId, appVersion, buildSha256, validatorSha256: buildSha256,
    revision: appVersion.repeat(40), abi: "id.roc-web-wasm/v1" };
  const profile = { release, rules: "rules/v1", input: "keyboard/v1", mode: "solo", defaults: { appVersion },
    protection, primary: appVersion === "2", publishedDefault: true,
    compatibility: { adapter: "equal-points/v1", id: "trio/v1" },
    graph: [{ role: "level", args, ref: digest(encode("standard")) }] };
  return { profile, bytes, module: new WebAssembly.Module(bytes) };
}

const current = game("2", 30), earlier = game("1", 20);

async function capture(game, runId, data, consent) {
  const { profile: { release, defaults }, module } = game;
  let now = 1000;
  const session = new RunSession({ ...release, runId, seed: 17n, clock: () => now, settings: defaults,
    guest: await WebWasmApp.fromModule(module, 17n, release), participants: [{ seat: 1, playerId: "local" }],
    consent: { privateArchive: true, publicGraph: true, ...consent } });
  session.start();
  session.issueEffects(() => true)[0].resolve({ ref: digest(encode(data)), encoding: "utf8", data,
    size: encode(data).length, name, version: "1", via: "newest" });
  now = 1800;
  session.input("a");
  now = 3100;
  session.end();
  const { header, frames } = session.exportBundle();
  delete frames.at(-1).payload.app_result;
  return { header, frames };
}

function harness(t, { featured = false, strengthen, inputSetup, onRead, installed = current, older = earlier } = {}) {
  const { appId } = installed.profile.release;
  const catalog = catalogDb(), states = new Map(), keys = new Map();
  const signer = { get: k => keys.get(k), put: (k, v) => keys.set(k, v), transaction: fn => fn(signer) };
  const sql = (query, ...args) => catalog.sql.exec(query, ...args).toArray();
  t.after(() => { catalog.close(); for (const row of states.values()) row.storage.close(); });
  const held = new Map(), withdrawn = new Set(), publications = [];
  const competition = scoreBoards({
    profiles: [{ ...installed.profile, protection: { ...protection, featured } }, older.profile], strengthen,
    current: ({ runId }) => !withdrawn.has(runId),
    read(query) {
      assert.deepEqual(query.args, { name });
      assert.equal("data" in query || "answer" in query, false);
      onRead?.(query);
      const data = held.get(query.owner + query.runId);
      if (data === undefined) return null;
      return { bytes: encode(data), binding: digest(encode("binding-" + data)), encoding: "utf8", version: "1", via: "newest" };
    },
  });
  const env = {
    ...runServices(signer, { put: () => publications.push("replication") }, issuer),
    RUN_VALIDATORS: { [appId]: { ...installed.profile.release, module: installed.module } },
    PRIVATE_SCORE_HOST: privateScoreHost({ storage: catalog, issuer, competition,
      inputSetup: inputSetup ?? (({ runId }) => runId.startsWith("touch") ? "touch/v1" : "keyboard/v1") }),
    STORE: {
      idFromName: name => name,
      get(id) {
        if (!states.has(id)) states.set(id, { id, storage: catalogDb() });
        return { fetch: (url, init) => serveRuns(states.get(id), env, new Request(url, init)) };
      },
    },
  };
  const post = async (viewer, path, payload, method = "POST") => {
    const res = await routeRuns(new Request(issuer + "/try/runs/" + path, {
      method, headers: { origin: issuer, "content-type": "application/json" }, body: JSON.stringify(payload),
    }), env, { id: viewer });
    const result = await res.json();
    assert.equal(res.status, 200, JSON.stringify(result));
    return result;
  };
  const submit = async (owner, id, { game = current, data = "standard", authority = "standard", consent } = {}) => {
    const { header, frames } = await capture(game, id, data, consent);
    if (authority) held.set(owner + id, authority);
    await post(owner, "start", { ...header, score: 900, inputSetup: "bogus/v1", board: "forged" });
    await post(owner, id + "/frames", { frames: frames.slice(0, 2) });
    return post(owner, id + "/frames", { frames: frames.slice(2), witnessToken: "untrusted" });
  };
  const league = async (params = "", viewer = null, expected = 200, message) => {
    const body = JSON.stringify(message);
    const init = message && { method: "POST", body, headers: {
      origin: issuer, "content-type": "application/json", "content-length": String(Buffer.byteLength(body)),
    } };
    const res = await leagueResponse(new Request(issuer + "/try/league/api?scope=" + appId + params, init),
      catalog, viewer && { id: viewer }, () => true, env);
    const reply = await res.json();
    assert.equal(res.status, expected, JSON.stringify(reply));
    assert.equal(res.headers.get("cache-control"), "private, no-store");
    return reply;
  };
  return { env, post, sql, submit, league, withdrawn, publications, held };
}

test("stored graph effects feed one signed public ranking without exposing the private run", async t => {
  const { env, submit, league, post, withdrawn, publications } = harness(t);
  env.GRAPH = { prepare() { publications.push("public D1"); throw Error("No publication"); } };
  env.GRAPH_BLOBS = { put: () => publications.push("public graph") };
  const one = await submit(alice, "first-run");
  assert.equal(one.verified, true, one.verificationStatus);
  assert.equal(one.receipt.format, "id.score.board/v1");
  assert.equal(one.rank, 1);
  assert.equal(one.receipt.board.input, "keyboard/v1");
  const two = await submit(bob, "second-run");
  assert.equal(two.totalPlayers, 2);
  assert.equal(two.rank, 1);
  const repeated = await post(alice, "first-run/verify", { score: 999, board: {} });
  assert.deepEqual(repeated.receipt, one.receipt);
  const board = await league("&cohort=all&limit=1&aroundViewer=1", alice);
  assert.equal(board.board, one.receipt.board.id);
  assert.deepEqual(board.viewerWindow.map(r => [r.score, r.rank]), [[30, 1], [30, 1]]);
  assert.equal(board.viewerRank.runId, "first-run");
  assert.equal(board.nextCursor, "1");
  assert.equal(board.rows.length, 1);
  assert.doesNotMatch(JSON.stringify(board), /"settings"|"effects"|"binding"|"receipt"|"seed"|rules\/level/);
  assert.notEqual((await league("&cursor=1")).rows[0].playerId, board.rows[0].playerId);
  assert.equal((await league("&filter=mine", alice)).rows.length, 1);
  assert.equal((await league("&filter=friends", alice)).rows.length, 1);
  assert.equal((await league("&since=" + (two.receipt.receivedAt + 1))).totalPlayers, 0);
  assert.equal((await league("&revision=" + "f".repeat(40))).totalPlayers, 0);
  assert.equal((await league("&trust=audited")).totalPlayers, 0);
  await league("&filter=mine", null, 401);
  for (const query of ["&trust=all", "&board=x", "&board=" + board.board + "&board=" + board.board, "&cohort=unknown"])
    await league(query, null, 400);
  await league("", alice, 400, { action: "score", score: 900 });
  assert.deepEqual(publications, []);
  delete env.GRAPH;
  assert.equal((await routeRuns(new Request(issuer + "/try/runs/first-run"), env)).status, 404);
  withdrawn.add("first-run");
  assert.deepEqual((await league()).rows.map(r => r.playerId), [bob]);
  assert.equal((await post(alice, "first-run/verify", {})).status, "ineligible_or_withdrawn");
  await post(bob, "second-run", undefined, "DELETE");
  assert.deepEqual((await league()).rows, []);
});

test("authority, setup and consent gate admission and altered boards require explicit selection", async t => {
  const { env, submit, league, publications } = harness(t);
  for (const [id, options] of [
    ["bad-bytes", { data: "client" }], ["not-held", { authority: null }],
    ["no-consent", { consent: { publicGraph: false } }], ["replicate", { consent: { replicate: true } }],
  ]) {
    const result = await submit(alice, id, options);
    assert.equal(result.verified, false, id);
    assert.equal(result.receipt, undefined);
  }
  const variant = await submit(alice, "new-binding", { data: "alternate", authority: "alternate" });
  const touch = await submit(alice, "touch-setup");
  assert.equal(variant.receipt.board.key.altered, true);
  assert.notEqual(variant.receipt.board.id, touch.receipt.board.id);
  assert.deepEqual((await league()).rows, []);
  for (const result of [touch, variant])
    assert.deepEqual((await league("&board=" + result.receipt.board.id)).rows.map(r => r.runId), [result.runId]);
  assert.deepEqual(publications, []);
  delete env.PRIVATE_SCORE_HOST;
  await league("&board=" + variant.receipt.board.id, null, 400);
  assert.equal((await submit(alice, "disabled-host")).verified, false);
});

test("moderation, permanent withdrawal and changed storage suppress previously accepted scores", async t => {
  const { submit, league, sql } = harness(t);
  await submit(alice, "public-score");
  assert.equal((await league()).totalPlayers, 1);
  sql("INSERT INTO league_moderation VALUES(?,?,?,?,?)", "public-score", "run", appId, "fixture", 10);
  assert.deepEqual((await league()).rows, []);
  sql("DELETE FROM league_moderation");
  assert.equal((await league()).totalPlayers, 1);
  await league("", alice, 200, { action: "withdraw" });
  sql("DELETE FROM league_optout");
  assert.equal((await league()).totalPlayers, 0);
  await submit(bob, "second-score");
  assert.equal((await league()).totalPlayers, 1);
  sql("UPDATE private_board_receipts SET proof=json_set(proof,'$.score',999) WHERE owner=?", bob);
  assert.deepEqual((await league()).rows, []);
});

test("a concurrent deletion wins over a cached verification and a stale rank read", async t => {
  const { env, submit, league, post, sql } = harness(t);
  await submit(alice, "racing-run");
  const verify = env.verifyRunReceipt;
  env.verifyRunReceipt = async (...args) => {
    env.verifyRunReceipt = verify;
    await post(alice, "racing-run", undefined, "DELETE");
    return verify(...args);
  };
  assert.equal((await post(alice, "racing-run/verify", {})).verified, false);
  assert.deepEqual(sql("SELECT run_id FROM private_board_receipts"), []);
  await submit(alice, "withdrawn");
  env.verifyRunReceipt = async (...args) => {
    env.verifyRunReceipt = verify;
    sql("INSERT INTO league_optout VALUES(?,?)", alice, Date.now());
    return verify(...args);
  };
  await league("", null, 503);
  assert.deepEqual((await league()).rows, []);
});

test("featured public ranks still require a live stored witness and server attestation", async t => {
  t.mock.timers.enable({ apis: ["Date"], now: 5000 });
  const { post, submit, league, held } = harness(t, { featured: true, strengthen: proof => {
    assert.equal(proof.mode, "live");
    return sha256HexSync(proof.evidenceSha256);
  } });
  const replay = await submit(alice, "protected");
  assert.equal(replay.verified, false);
  const { header, frames } = await capture(current, "protected-new", "standard");
  // Use the server-issued challenges on a fresh run, never a resubmission
  // of the first transcript with a client-asserted trust level.
  held.set(bob + header.runId, "standard");
  let { witnessToken } = await post(bob, "start", { ...header, liveWitness: true });
  let outcome;
  for (const frame of frames) {
    t.mock.timers.tick(frame.dtMs || 10);
    outcome = await post(bob, header.runId + "/frames", { frames: [frame], witnessToken });
    witnessToken = outcome.witnessToken;
  }
  assert.equal(outcome.verified, true, outcome.verificationStatus);
  assert.equal(outcome.receipt.mode, "live");
  assert.match(outcome.receipt.board.attestation, /^[a-f0-9]{64}$/);
  assert.deepEqual((await league("&trust=audited")).rows.map(r => r.playerId), [bob]);
  assert.deepEqual((await league("&trust=verified")).rows, []);
});

test("an enrolled scope requires explicit consent and never serves partial or stale results", async t => {
  let setup = "keyboard/v1";
  const { env, submit, league, sql } = harness(t, { inputSetup: () => setup });
  const { header } = await capture(current, "missing-consent", "standard");
  delete header.consent;
  const res = await routeRuns(new Request(issuer + "/try/runs/start", {
    method: "POST", headers: { origin: issuer, "content-type": "application/json" }, body: JSON.stringify(header),
  }), env, { id: alice });
  assert.equal(res.status, 400);
  assert.equal((await submit(alice, "valid-consent")).verified, true);
  setup = null;
  assert.deepEqual((await league()).rows, []);
  setup = "keyboard/v1";
  const validators = env.RUN_VALIDATORS;
  delete env.RUN_VALIDATORS;
  assert.deepEqual((await league()).rows, []);
  env.RUN_VALIDATORS = validators;
  assert.equal((await league()).totalPlayers, 1);
  sql(`WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<512)
    INSERT INTO private_board_receipts SELECT issuer,owner,run_id || n,app_id,board_id,result_id,proof,updated_at
    FROM private_board_receipts,seq`);
  await league("", null, 503);
  assert.equal((await league("", alice, 200, { action: "withdraw" })).totalPlayers, 0);
  assert.deepEqual(sql("SELECT owner FROM private_board_receipts"), []);
});

// Run automatically when the first-party archive helper is present. The
// explicit switch turns a missing prerequisite into a failure in stack CI.
if (process.env.ID_ARCHIVED_BOARD === "1" || existsSync(new URL("../score-validator-history.mjs", import.meta.url))) {
  async function registerArchive(env, earlier) {
    const { prepareScoreHistory } = await import("../score-validator-history.mjs");
    const { revision, appId, appVersion, buildSha256 } = earlier.profile.release;
    const { descriptor, objects } = collect(revision, path => {
      if (path === "player/catalog.json")
        return Buffer.from(JSON.stringify([{ id: appId, version: appVersion, wasmSha256: buildSha256 }]));
      if (path.endsWith(".wasm")) return earlier.bytes;
      if (["player/runtime.mjs", "player/live-session.mjs"].includes(path))
        return readFileSync(new URL("../../id/examples/roc-web-wasm/web/" + path.slice(7), import.meta.url));
      return readFileSync(new URL("../" + path, import.meta.url));
    });
    const doc = Buffer.from(JSON.stringify(descriptor));
    objects.set("release/" + revision + ".json", doc);
    const releaseSha256 = sha256HexSync(doc);
    const pin = { appId, revision, appVersion, buildSha256, releaseSha256 };
    env.RUN_VALIDATOR_HISTORY = prepareScoreHistory([pin], key => objects.get(key)).validators;
    const history = { allowed: true, bytes: doc, releaseSha256 };
    env.allowHistoricalScore = evidence => history.allowed && evidence.releaseSha256 === releaseSha256;
    env.PACKAGES = { get: key => key === "validators-v1-release-" + revision + ".json"
      ? { size: history.bytes.length, arrayBuffer: () => Uint8Array.from(history.bytes).buffer } : null };
    return history;
  }

  if (process.env.ID_EARLIER_BRICKS_WASM && process.env.ID_BRICKS_WASM)
    test("the two first-party Bricks releases keep distinct verified ranks through the run and league routes", async t => {
      const fixture = (path, revision, primary, scoringPolicy) => {
        const bytes = readFileSync(path), buildSha256 = sha256HexSync(bytes);
        const release = { appId: "bricks", appVersion: "0.1.0", abi: "id.roc-web-wasm/v1",
          revision, validatorSha256: buildSha256, buildSha256 };
        const profile = { ...current.profile, release, defaults: { appVersion: release.appVersion },
          primary, scoringPolicy, rules: "bricks/v1", graph: [],
          compatibility: { adapter: "equal-points/v1", id: "bricks/v1" } };
        return { bytes, module: new WebAssembly.Module(bytes), profile };
      };
      const old = fixture(process.env.ID_EARLIER_BRICKS_WASM,
        "7c22207c7d58d3f271e0ee066ec2f07dc65fd3fb", false, "bricks-classic-v1");
      const next = fixture(process.env.ID_BRICKS_WASM,
        "bc149e7c4a89af50c441caf82bf156006fedecb4", true, "bricks-combo-v2");
      const { env, post, league } = harness(t, { installed: next, older: old });
      const history = await registerArchive(env, old);
      const ids = [];
      for (const [entry, expected] of [[old, 50], [next, 65]]) {
        const { release, defaults } = entry.profile;
        const guest = await WebWasmApp.fromModule(entry.module, 1n, release);
        const run = new RunSession({ ...release, guest, runId: "bricks-" + expected, seed: 1n,
          settings: defaults, startedAt: 1000, offline: true, modeRoot: "player",
          participants: [{ seat: 1, playerId: "local" }], consent: { publicGraph: true, privateArchive: true } });
        run.start();
        for (let i = 1; i <= 89; i++) run.tick({ interval: 100, now: 1000 + 100 * i });
        run.end({ nowMs: 9900 });
        const { header, frames } = run.exportBundle();
        delete frames.at(-1).payload.app_result;
        await post(alice, "start", header);
        let result;
        for (let i = 0; i < frames.length; i += 5)
          result = await post(alice, header.runId + "/frames", { frames: frames.slice(i, i + 5) });
        assert.equal(result.rank, 1, result.verificationStatus);
        assert.equal(result.score, expected);
        assert.equal(result.receipt.scoringPolicy, entry.profile.scoringPolicy);
        assert.equal(Boolean(result.receipt.validatorRelease), entry === old);
        assert.deepEqual((await post(alice, header.runId + "/verify", {})).receipt, result.receipt);
        ids.push(result.receipt.board.id);
      }
      assert.notEqual(ids[0], ids[1]);
      assert.deepEqual((await league()).rows.map(r => r.score), [65]);
      assert.deepEqual((await league("&board=" + ids[0])).rows.map(r => r.score), [50]);
      history.allowed = false;
      assert.deepEqual((await league("&board=" + ids[0])).rows, []);
    });

  test("an approved earlier graph validator shares an explicit default and loses rank on evidence loss", async t => {
    const { env, submit, league, post, publications } = harness(t, {
      onRead: ({ runId }) => { if (runId === "midflight") history.allowed = false; },
    });
    const { buildSha256 } = earlier.profile.release;
    const history = await registerArchive(env, earlier);
    const { releaseSha256, bytes: doc } = history;
    const first = await submit(alice, "earlier-run", { game: earlier });
    assert.equal(first.verified, true, first.verificationStatus);
    assert.equal(first.receipt.validatorRelease.releaseSha256, releaseSha256);
    assert.equal(first.receipt.board.effects.length, 1);
    const next = await submit(bob, "current-run");
    assert.equal(next.receipt.board.id, first.receipt.board.id);
    assert.deepEqual((await league()).rows.map(r => [r.score, r.rank]), [[30, 1], [20, 2]]);
    assert.deepEqual((await league("&build=" + buildSha256)).rows.map(r => r.runId), ["earlier-run"]);
    const bad = await submit(bob, "altered-old", { game: earlier, data: "untrusted" });
    assert.equal(bad.verified, false);
    history.bytes = Buffer.from("{}");
    assert.deepEqual((await league()).rows.map(r => r.score), [30]);
    assert.equal((await post(alice, "earlier-run/verify", {})).verified, false);
    history.bytes = doc;
    assert.equal((await league()).totalPlayers, 2);
    const index = env.RUN_VALIDATOR_HISTORY;
    delete env.RUN_VALIDATOR_HISTORY;
    assert.deepEqual((await league()).rows.map(r => r.score), [30]);
    env.RUN_VALIDATOR_HISTORY = Object.freeze([index[0], index[0]]);
    assert.deepEqual((await league()).rows.map(r => r.score), [30]);
    env.RUN_VALIDATOR_HISTORY = index;
    const sign = t.mock.method(env, "signRunReceipt");
    assert.equal((await submit(bob, "midflight", { game: earlier })).verified, false);
    assert.equal(history.allowed, false);
    assert.equal(sign.mock.callCount(), 0);
    assert.deepEqual((await league()).rows.map(r => r.score), [30]);
    assert.equal((await post(alice, "earlier-run/verify", {})).verified, false);
    assert.equal((await submit(bob, "withdrawn-old", { game: earlier })).verified, false);
    assert.deepEqual(publications, []);
  });
}
