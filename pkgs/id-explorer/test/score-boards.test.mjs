import assert from "node:assert/strict";
import { generateKeyPairSync, sign, verify } from "node:crypto";
import test from "node:test";
import { canonicalRunJson, RunSession, sha256HexSync } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { scoreBoards } from "../src/score-boards.mjs";
import { advanceWitness, beginWitness, verifyScore } from "../src/score-verifier.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

const appId = "trio-drop", keyboard = "keyboard/v1", touch = "touch/v1";
const alice = "u-" + "a".repeat(64), bob = "u-" + "b".repeat(64);
const encode = text => new TextEncoder().encode(text);
const name = "u-" + "c".repeat(64) + "/rules/block";
const protection = { designated: false, featured: false, publisherRequested: false, approved: false };
const adapter = { adapter: "equal-points/v1", id: "blocks/v1" };
const key = generateKeyPairSync("ed25519");
const bytes = text => Buffer.from("id.run.receipt/v1\n" + text);
const issuer = {
  RUN_ISSUER: "https://board.invalid",
  signRunReceipt(message) {
    return { algorithm: "Ed25519", keyId: "c".repeat(64), signature: sign(null, bytes(message), key.privateKey).toString("hex") };
  },
  verifyRunReceipt: (message, signature) =>
    verify(null, bytes(message), key.publicKey, Buffer.from(signature.signature, "hex")),
  publishRunEvidence: () => assert.fail("private proof must not replicate"),
};

function game(version, score, args) {
  const requests = args ? [{ id: "level", cap: "graph.get", args }] : [];
  const bytes = buildSyntheticRocWasmBytes({
    score, phase: "over", app_result: { app_id: appId, players: ["player"], outcome: "finished", result_kind: "score" },
  }, { wants: JSON.stringify({ requests }), afterUpdateWants: "{}" });
  const buildSha256 = sha256HexSync(bytes), appVersion = String(version);
  const release = { appId, appVersion, buildSha256, validatorSha256: buildSha256,
    revision: appVersion.repeat(40), abi: "id.roc-web-wasm/v1" };
  const module = new WebAssembly.Module(bytes);
  const profile = { release, input: keyboard, rules: "standard/v1", mode: "solo", protection,
    defaults: { appVersion }, primary: version === 2, publishedDefault: true, compatibility: adapter,
    graph: args ? [{ role: "level", args, ref: digest(encode("standard")) }] : [] };
  return { module, profile, env: { ...issuer, RUN_VALIDATORS: { [appId]: { ...release, module } } } };
}

function graph(data, binding = "first") {
  const bytes = encode(data);
  return { bytes, encoding: "utf8", binding: digest(encode(binding)), version: "1", via: "newest" };
}

async function attempt(game, board, options = {}) {
  const { module, profile: { release, defaults, graph: dependencies } } = game;
  let now = 1000;
  const run = new RunSession({ ...release, runId: options.id ?? "example", seed: 17n, clock: () => now,
    guest: await WebWasmApp.fromModule(module, 17n, release), settings: options.settings ?? defaults,
    consent: { privateArchive: true, publicGraph: true, ...options.consent } });
  run.start();
  if (dependencies.length) {
    const [{ args }] = dependencies;
    const [call] = run.issueEffects(() => true);
    const data = options.data ?? "standard", raw = encode(data);
    call.resolve({ ref: digest(raw), encoding: "utf8", data, size: raw.length,
      ...(args.name ? { name: args.name, version: "1", via: "newest" } : {}) });
  }
  now = 1800;
  run.input(options.input ?? "a");
  now = 2600;
  run.input("d");
  now = 3300;
  run.end();
  const { header, frames } = run.exportBundle();
  delete frames.at(-1).payload.app_result;
  const context = { owner: options.owner ?? alice, receivedAt: now, inputSetup: options.setup ?? keyboard };
  if (board) context.competition = board;
  if (options.live) {
    let w = beginWitness(1000);
    for (const frame of frames) {
      w = advanceWitness(w, w.token, [frame], Math.max(w.last + 1, frame.nowMs), header.startedAt);
    }
    context.witness = w;
  }
  const before = canonicalRunJson({ header, frames });
  const { result } = await verifyScore({ header, frames }, game.env, context);
  assert.equal(canonicalRunJson({ header, frames }), before);
  return result;
}

const allow = () => true;
const receipt = result => { assert.equal(result.status, "verified", result.reason ?? result.status); return result.receipt; };
const denied = result => { assert.equal(result.verified, false); assert.equal(result.receipt, undefined); };

test("operator adapter joins published defaults, never event sequences, rules or altered setups", async () => {
  const first = game(1, 20), next = game(2, 30);
  const profiles = [first.profile, next.profile];
  const board = scoreBoards({ profiles, current: allow });
  const a = receipt(await attempt(first, board));
  const b = receipt(await attempt(next, board, { owner: bob, id: "second" }));
  const c = receipt(await attempt(first, board, { id: "third", input: "x" }));
  assert.equal(a.board.id, b.board.id);
  assert.equal(c.board.id, a.board.id);
  assert.notEqual(c.evidenceSha256, a.evidenceSha256);
  assert.notEqual(b.buildSha256, a.buildSha256);
  const setup = receipt(await attempt(first, board, { setup: touch, id: "pad" }));
  const settings = receipt(await attempt(next, board, { settings: { appVersion: 2 }, id: "different" }));
  assert.equal(new Set([a.board.id, setup.board.id, settings.board.id]).size, 3);
  const rows = [settings, c, b, a, setup, { ...a, score: 999 }];
  const top = await board.standings(issuer, rows, appId);
  assert.deepEqual(top.rows.map(r => [r.playerId, r.rank, r.score]), [[bob, 1, 30], [alice, 2, 20]]);
  assert.deepEqual((await board.standings(issuer, rows.reverse(), appId)), top);
  const pad = await board.standings(issuer, rows, appId, setup.board.id);
  assert.deepEqual(pad.rows.map(r => r.resultId), [setup.resultId]);
  for (const change of [{ compatibility: null }, { compatibility: { ...adapter, id: "blocks/v2" } },
    { rules: "different/v1" }, { publishedDefault: false, compatibility: null }]) {
    const separate = scoreBoards({ profiles: [{ ...first.profile, ...change }, next.profile], current: allow });
    assert.notEqual(receipt(await attempt(first, separate)).board.id, b.board.id);
  }
});

test("the server checks named dependencies independently and re-bound content keeps its own rank", async () => {
  const current = game(2, 30, { name });
  let held = graph("standard"), reads = 0;
  const board = scoreBoards({ profiles: [current.profile], current: allow, read(query) {
    assert.deepEqual(query.args, { name });
    assert.equal(query.role, "level");
    assert.equal("answer" in query || "bytes" in query, false);
    reads++;
    return held;
  } });
  denied(await attempt(current));
  denied(await attempt(current, board, { data: "player-supplied" }));
  const original = receipt(await attempt(current, board));
  assert.deepEqual(original.board.key.dependencies, [{ role: "level", ref: digest(held.bytes) }]);
  assert.equal(original.board.effects[0].binding, held.binding);
  held = graph("standard", "moved");
  const alias = receipt(await attempt(current, board, { owner: bob }));
  assert.equal(alias.board.id, original.board.id);
  assert.notEqual(alias.board.effects[0].binding, original.board.effects[0].binding);
  held = graph("other", "variant");
  const alternate = receipt(await attempt(current, board, { data: "other" }));
  assert.equal(alternate.board.key.altered, true);
  assert.notEqual(alternate.board.id, original.board.id);
  const rows = [original, alias, alternate];
  assert.deepEqual((await board.standings(issuer, rows, appId)).rows.map(row => row.rank), [1, 1]);
  assert.deepEqual((await board.standings(issuer, rows, appId, alternate.board.id)).rows.map(r => r.resultId), [alternate.resultId]);
  held = null;
  denied(await attempt(current, board));
  assert.equal(reads, 5);
});

test("reference, file, release and eligibility must survive the fetch and signature boundaries", async () => {
  const bytes = encode("standard");
  const file = { kind: "file", format: "text", label: "level", size: bytes.length, hash: digest(bytes), sources: [] };
  const current = game(2, 30, { ref: descriptor(file) });
  let active = true;
  const setup = read => scoreBoards({ profiles: [current.profile], current: () => active, read });
  const valid = { bytes, file, encoding: "utf8" };
  const board = setup(() => valid);
  const accepted = receipt(await attempt(current, board));
  denied(await attempt(current, setup(() => ({ ...valid, file: { ...file, label: "altered" } }))));
  denied(await attempt(current, setup(() => ({ ...valid, bytes: encode("wrong") }))));
  denied(await attempt(current, setup(() => { active = false; return valid; })));
  assert.deepEqual((await board.standings(issuer, [accepted], appId)).rows, []);
  active = true;
  const changing = { ...current, env: { ...current.env, signRunReceipt(message) {
    active = false;
    return issuer.signRunReceipt(message);
  } } };
  denied(await attempt(changing, board));
  active = true;
  const withdrawn = await board.standings({ ...issuer, async verifyRunReceipt(...args) {
    active = false;
    return issuer.verifyRunReceipt(...args);
  } }, [accepted], appId);
  assert.deepEqual(withdrawn.rows, []);
  active = true;
  denied(await attempt(current, board, { consent: { publicGraph: false } }));
  denied(await attempt(current, board, { consent: { replicate: true } }));
  denied(await attempt(current, {}));
});

test("all 16 combinations of operator, feature and publisher gates require the expected witness and attestation", async () => {
  const current = game(2, 30);
  for (let mask = 0; mask < 16; mask++) {
    const [designated, featured, publisherRequested, approved] = [1, 2, 4, 8].map(bit => Boolean(mask & bit));
    const protection = { designated, featured, publisherRequested, approved };
    const strict = designated || featured || (mask & 12) === 12;
    const profiles = [{ ...current.profile, protection }];
    const board = scoreBoards({ profiles, current: allow, strengthen: signed => sha256HexSync(signed.evidenceSha256) });
    const plain = await attempt(current, board);
    assert.equal(plain.verified, !strict, "protection mask " + mask);
    const live = receipt(await attempt(current, board, { live: true }));
    assert.equal(live.mode, "live");
    assert.equal(Boolean(live.board.attestation), strict);
    if (strict) denied(await attempt(current, scoreBoards({ profiles, current: allow }), { live: true }));
  }
});

test("newly featured compatibility classes exclude earlier unwitnessed proofs across all versions", async () => {
  const old = game(1, 20), newer = game(2, 30);
  const signed = receipt(await attempt(old, scoreBoards({ profiles: [old.profile], current: allow })));
  const board = scoreBoards({ profiles: [old.profile, { ...newer.profile, protection: { ...protection, featured: true } }],
    current: allow, strengthen: () => "f".repeat(64) });
  denied(await attempt(old, board));
  const live = receipt(await attempt(old, board, { live: true }));
  assert.deepEqual((await board.standings(issuer, [live, signed], appId)).rows.map(row => row.resultId),
    [live.resultId]);
});

test("a changed role, unregistered release, incomplete dependency set or unsupported adapter cannot join the default", async () => {
  const current = game(2, 30, { name }), profile = current.profile;
  const options = { read: () => graph("standard"), current: allow };
  const board = scoreBoards({ ...options, profiles: [profile] });
  const original = receipt(await attempt(current, board));
  const changed = { ...profile, graph: [{ ...profile.graph[0], role: "texture" }] };
  const other = scoreBoards({ ...options, profiles: [changed] });
  assert.notEqual(receipt(await attempt(current, other)).board.id, original.board.id);
  assert.deepEqual((await other.standings(issuer, [original], appId)).rows, []);
  const extra = { ...profile, graph: [...profile.graph,
    { ...profile.graph[0], role: "variant", args: { name: name + "-variant" } }] };
  denied(await attempt(current, scoreBoards({ ...options, profiles: [extra] })));
  denied(await attempt(game(1, 20), board));
  assert.throws(() => scoreBoards({ ...options, profiles: [profile, profile] }));
  assert.throws(() => scoreBoards({ ...options, profiles: [{ ...profile, compatibility: { ...adapter, adapter: "unknown/v1" } }] }));
});

test("a withdrawn higher result no longer hides an owner's eligible lower score", async () => {
  const old = game(1, 20), next = game(2, 30);
  const profiles = [old.profile, next.profile];
  let withdrawn = false;
  const board = scoreBoards({ profiles, current: ({ release }) => !(withdrawn && release.appVersion === "2") });
  const receipts = [receipt(await attempt(old, board)), receipt(await attempt(next, board, { id: "high" }))];
  assert.deepEqual((await board.standings(issuer, receipts, appId)).rows.map(r => r.score), [30]);
  withdrawn = true;
  assert.deepEqual((await board.standings(issuer, receipts, appId)).rows.map(r => r.score), [20]);
  denied(await attempt(next, board));
  await assert.rejects(board.standings(issuer, Array(513).fill(receipts[0]), appId));
});
