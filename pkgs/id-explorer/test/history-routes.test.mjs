import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import test from "node:test";
import { RunSession, reimportRunBundle, sha256HexSync, verifyRunTranscript } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { parseTickIntervals, WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { collect } from "../archive-validators.mjs";
import { digest } from "../graph/pack.mjs";
import { privateHistoryHost } from "../src/history-routes.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { routeRuns, serveRuns } from "../src/runs.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

const issuer = "https://history.invalid";
const encode = text => new TextEncoder().encode(text);
const sourceId = "recorded-run";
const name = "u-" + "b".repeat(64) + "/levels/three";
const request = { id: "layout", cap: "graph.get", args: { name } };
function answer(data) {
  return { ref: digest(encode(data)), size: encode(data).length, encoding: "utf8",
    name, version: "1", via: "newest", data };
}

// Exercise actual publisher challenge, account resolution and logout. No
// fixture token or pre-inserted database session can authorize a request.
async function signIn(accounts, keys) {
  keys ??= await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const id = Buffer.from(await crypto.subtle.exportKey("raw", keys.publicKey)).toString("hex");
  const auth = async (command, cookie = "") => {
    const body = JSON.stringify(command);
    return accounts.handle(new Request(issuer + "/try/store/auth", { method: "POST", body,
      headers: { origin: issuer, cookie, "content-type": "application/json", "content-length": String(body.length) } }));
  };
  const { ticket, options } = await (await auth({ op: "key" })).json();
  const signature = Buffer.from(await crypto.subtle.sign("Ed25519", keys.privateKey,
    encode(options.challenge))).toString("hex");
  const response = await auth({ op: "finish", ticket, response: { id, signature } });
  assert.equal(response.status, 200);
  const cookie = response.headers.get("set-cookie").split(";")[0];
  return { cookie, owner: "u-" + id, sameAccount: () => signIn(accounts, keys),
    logout: () => auth({ op: "logout" }, cookie) };
}

async function archive(bytes, appId = "wardrobe", appVersion = "1", revision = "a".repeat(40)) {
  const buildSha256 = sha256HexSync(bytes);
  const { objects, descriptor } = collect(revision, path => {
    if (path === "player/catalog.json")
      return Buffer.from(JSON.stringify([{ id: appId, version: appVersion, wasmSha256: buildSha256 }]));
    if (path.endsWith(".wasm")) return bytes;
    if (["player/runtime.mjs", "player/live-session.mjs"].includes(path))
      return readFileSync(new URL("../../id/examples/roc-web-wasm/web/" + path.slice(7), import.meta.url));
    return readFileSync(new URL("../" + path, import.meta.url));
  });
  const doc = Buffer.from(JSON.stringify(descriptor));
  objects.set("release/" + revision + ".json", doc);
  const pin = { appId, appVersion, revision, buildSha256, releaseSha256: sha256HexSync(doc) };
  if (process.env.ID_ARCHIVED_BOARD === "1" || existsSync(new URL("../score-validator-history.mjs", import.meta.url))) {
    const { prepareScoreHistory } = await import("../score-validator-history.mjs");
    return prepareScoreHistory([pin], key => objects.get(key)).validators;
  }
  const evidence = Object.freeze({ ...pin, schema: "id.score.history/v1", validatorSha256: buildSha256,
    abi: descriptor.abi });
  return Object.freeze([Object.freeze({ evidence, module: new WebAssembly.Module(bytes) })]);
}

async function harness(t, { missing = false, consent = true, classic = false } = {}) {
  const catalog = catalogDb(), accounts = new PublisherAccounts(catalog), states = new Map();
  t.after(() => { catalog.close(); for (const state of states.values()) state.storage.close(); });
  const user = await signIn(accounts);
  const validators = classic ? await archive(readFileSync(process.env.ID_EARLIER_BRICKS_WASM),
    "bricks", "0.1.0", "7c22207c7d58d3f271e0ee066ec2f07dc65fd3fb") :
    await archive(buildSyntheticRocWasmBytes({}, { wants: JSON.stringify({ requests: [request] }),
      afterUpdateWants: '{"subscribe":["time.tick:50"]}' }));
  const [entry] = validators;
  const held = missing ? { miss: "unavailable" } : {
    bytes: encode("retained"), binding: digest(encode("signed-binding")), version: "1", via: "newest", encoding: "utf8",
  };
  const state = { status: "active", held, reads: [], attempts: [], approved: true };
  const options = {
    issuer, accounts, authorize: context => context.owner === user.owner ? state.status : "withheld",
    allow: ({ owner }) => owner === user.owner && state.approved,
    recorded(query) {
      assert.deepEqual(query.request, request);
      assert.deepEqual([query.issue, query.completion], [2, 3]);
      assert.equal(query.source.runId, sourceId);
      assert.equal("answer" in query, false);
      assert.match(query.source.sha256, /^[a-f0-9]{64}$/);
      return state.held;
    },
    adapter: { id: "compat/v1", read: () => { state.attempts.push("compatible"); return null; } },
    current: { id: "now/v1", async read(query) {
      state.attempts.push("current");
      assert.equal(query.owner, user.owner);
      assert.deepEqual(query.args, request.args);
      await state.duringRead?.();
      return { answer: answer("replacement"), binding: digest(encode("new-binding")) };
    } },
  };
  const env = {
    RUN_ISSUER: issuer, PRIVATE_HISTORY: privateHistoryHost(options), RUN_VALIDATOR_HISTORY: validators,
    STORE: {
      idFromName: id => id,
      get(id) {
        if (!states.has(id)) states.set(id, { id, storage: catalogDb() });
        return { fetch(url, init) {
          state.reads.push(JSON.parse(init.body).op);
          return serveRuns(states.get(id), env, new Request(url, init));
        } };
      },
    },
  };
  async function post(path, body, { as = user, code = 200, viewer = as.owner, origin = issuer, method = "POST" } = {}) {
    const req = new Request(issuer + "/try/runs/" + path, { method, body: JSON.stringify(body),
      headers: { origin, cookie: as.cookie, "x-id-viewer": viewer, "content-type": "application/json" } });
    const response = await routeRuns(req, env, await accounts.actor(req), () => true);
    const result = await response.json();
    assert.equal(response.status, code, result.error ?? result.reason);
    assert.equal(response.headers.get("cache-control"), "private, no-store");
    return result;
  }
  const history = (body, opts) => post(sourceId + "/history", body, opts);
  const guest = await WebWasmApp.fromModule(entry.module, 1n, entry.evidence);
  const session = new RunSession({ ...entry.evidence, seed: 1n, runId: sourceId,
    settings: { appVersion: entry.evidence.appVersion }, guest, startedAt: 1000, clock: () => 1000,
    consent: { privateArchive: consent, publicGraph: false } });
  session.start();
  if (classic) {
    for (let i = 1; i <= 89; i++) session.tick({ interval: 100, now: 1000 + 100 * i });
    session.end({ nowMs: 9900 });
  } else {
    const [call] = session.issueEffects(() => true);
    if (missing) call.reject({ error: "unavailable" });
    else call.resolve(answer("retained"));
    session.input("old");
    session.end();
  }
  const { header, frames } = session.exportBundle();
  const upload = async () => {
    await post("start", header);
    for (let i = 0; i < frames.length; i += 5)
      await post(sourceId + "/frames", { frames: frames.slice(i, i + 5) });
  };
  await upload();
  state.reads = [];
  return { accounts, entry, env, user, history, upload, state, post, last: frames.at(-1).stateHash };
}

const step = ({ playId, next }, action, extra) => ({ playId, step: next, action, ...extra });

test("authenticated exact replay and new private playback use only the original graph observation offline", async t => {
  const { history, state, last, entry } = await harness(t);
  t.mock.method(globalThis, "fetch", () => { throw Error("network disabled"); });
  const check = await history({ action: "exact" });
  assert.equal(check.status, "exact", check.reason);
  assert.equal(check.finalStateHash, last);
  const open = await history({ action: "start" });
  assert.equal(open.publishable, false);
  assert.notEqual(open.playId, sourceId);
  assert.equal(open.decisions[0].source, "recorded");
  const changed = await history(step(open, "input", { text: "new" }));
  assert.notEqual(changed.viewText, open.viewText);
  await history(step(open, "input", { text: "duplicate" }), { code: 409 });
  const tick = await history(step(changed, "tick", { interval: 50 }));
  const closed = await history(step(tick, "end"));
  await history(step(tick, "end"), { code: 404 });
  const { bundle } = reimportRunBundle(closed.transcript);
  assert.equal(bundle.header.runId, open.playId);
  assert.equal(bundle.header.buildSha256, entry.evidence.buildSha256);
  assert.equal(bundle.frames[0].payload.historical.source.runId, sourceId);
  assert.deepEqual(bundle.header.consent, { privateArchive: false, publicGraph: false, replicate: false });
  assert.equal(bundle.frames[2].payload.event.value.data, "retained");
  assert.equal(closed.publishable, false);
  const proof = await verifyRunTranscript(bundle, { requireEffects: true, parseTickIntervals,
    createGuest: seed => WebWasmApp.fromModule(entry.module, seed, entry.evidence) });
  assert.equal(proof.verified, true);
  assert.notEqual(proof.finalStateHash, last);
  assert.deepEqual(await history({ action: "exact" }), check);
  assert.equal(state.reads.includes("mark_verified"), false);
  assert.deepEqual(state.attempts, []);
  assert.equal(fetch.mock.callCount(), 0);
});

test("missing recorded object cannot be replaced by submitted bytes or a fresh query", async t => {
  const { history, state } = await harness(t);
  state.held.bytes = encode("forged");
  const check = await history({ action: "exact" });
  assert.equal(check.status, "incomplete");
  assert.equal(check.reason, "withheld");
  await history({ action: "start" }, { code: 409 });
  assert.deepEqual(state.attempts, []);
});

test("only a recorded service miss permits a new run to use a labeled current answer", async t => {
  const { history, state } = await harness(t, { missing: true });
  assert.equal((await history({ action: "exact" })).status, "exact");
  assert.deepEqual(state.attempts, []);
  const open = await history({ action: "start" });
  assert.deepEqual(state.attempts, ["compatible", "current"]);
  const decision = open.decisions[0];
  assert.deepEqual([decision.source, decision.compatible, decision.reason, decision.reader],
    ["current", "unavailable", "unavailable", "now/v1"]);
  const end = await history(step(open, "end"));
  const { bundle } = reimportRunBundle(end.transcript);
  assert.deepEqual(bundle.frames[2].payload.provenance, decision);
  assert.deepEqual(bundle.frames[2].payload.event.value, answer("replacement"));
  assert.deepEqual(state.attempts, ["compatible", "current"]);
});

test("session, actor, issuer, and server-selected immutable release gate every request", async t => {
  const { accounts, user, history, env, entry, state } = await harness(t);
  const start = { action: "start" };
  await history(start, { origin: "https://other.invalid", code: 403 });
  await history(start, { viewer: "other", code: 409 });
  await history(start, { as: { cookie: "", owner: user.owner }, code: 401 });
  for (const key of ["seed", "release", "game", "owner", "transcript", "answer", "adapter"])
    await history({ ...start, [key]: "client" }, { code: 400 });
  assert.deepEqual(state.reads, []);
  await history(start, { as: await signIn(accounts), code: 404 });
  const bound = env.PRIVATE_HISTORY;
  delete env.PRIVATE_HISTORY;
  await history(start, { code: 404 });
  env.PRIVATE_HISTORY = bound;
  env.RUN_VALIDATOR_HISTORY = Object.freeze([entry, entry]);
  await history(start, { code: 409 });
  env.RUN_VALIDATOR_HISTORY = Object.freeze([entry]);
  const open = await history(start);
  const other = await user.sameAccount();
  await history(step(open, "end"), { as: other, code: 404 });
  assert.equal((await history(step(open, "cancel"))).status, "cancelled");
});

test("logout during the adapter await discards the pending view and its result", async t => {
  const { user, history, state } = await harness(t, { missing: true });
  state.duringRead = user.logout;
  const result = await history({ action: "start" }, { code: 409 });
  assert.equal(result.reason, "session-changed");
  assert.equal(result.viewText, undefined);
  assert.equal(result.transcript, undefined);
  await history({ action: "exact" }, { code: 401 });
});

test("withdrawal, local quarantine, generation replacement and private archive consent are enforced", async t => {
  const { history, state, post, upload } = await harness(t);
  for (const status of ["retracted", "quarantined"]) {
    state.status = status;
    const result = await history({ action: "start" });
    assert.equal(result.status, "inspection-only");
    assert.equal(result.retracted, status === "retracted");
  }
  assert.equal(state.reads.includes("read_bundle"), false);
  state.status = "active";
  const open = await history({ action: "start" });
  await post(sourceId, undefined, { method: "DELETE" });
  await upload();
  assert.equal((await history(step(open, "end"), { code: 409 })).reason, "source-changed");
  const declined = await harness(t, { consent: false });
  await declined.history({ action: "exact" }, { code: 404 });
  assert.deepEqual(state.attempts, []);
});

if (process.env.ID_EARLIER_BRICKS_WASM)
  test("the authenticated owner can open an earlier first-party guest without invoking a newer validator", async t => {
    const { history, last, entry } = await harness(t, { classic: true });
    const exact = await history({ action: "exact" });
    assert.equal(exact.finalStateHash, last, exact.reason);
    const open = await history({ action: "start" });
    const end = await history(step(open, "end"));
    const { bundle } = reimportRunBundle(end.transcript);
    assert.equal(bundle.header.buildSha256, entry.evidence.buildSha256);
    assert.notEqual(bundle.header.runId, sourceId);
    assert.equal(end.publishable, false);
  });
