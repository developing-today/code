import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import test from "node:test";
import { RunSession, exportRunJson, reimportRunBundle, sha256HexSync, verifyRunTranscript } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { parseTickIntervals, WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { collect } from "../archive-validators.mjs";
import { digest } from "../graph/pack.mjs";
import { createPageSession } from "../player/graph-page-session.mjs";
import { graphPageSnapshot } from "../player/graph-pages.mjs";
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

function pageFixture() {
  const ids = Array.from({ length: 5 }, (_, i) => digest(Uint8Array.of(i)));
  const query = "search:café", snapshot = graphPageSnapshot(query, ids, ids.length);
  const args = { query, ref: snapshot.ref, limit: 2, cursor: null };
  return {
    request: { id: "p0", cap: "graph.get", args },
    async record(session, { appId, buildSha256 }, viewer, state) {
      const options = {
        admission: { publisher: "host", app: appId, buildSha256, allowed: [snapshot.ref], expires: Date.now() + 60_000 },
        policy: "viewer-policy", active: id => id === snapshot.ref, maxPageSize: 2,
        visible: (_, id) => id === snapshot.ref || ids.includes(id), resolve: () => snapshot,
        budget: { source: "viewer", maxOpen: 1, maxObjectBytes: 1 << 20, inFlightBytes: 1 << 20,
          bandwidthBytes: 1 << 20, outputBytes: 1 << 20, effects: 8 },
      };
      if (viewer) session.input(JSON.stringify({ query, ref: snapshot.ref }));
      const pages = createPageSession(options);
      for (let i = 0; i < (viewer ? 3 : 1); ++i) assert.equal(await pages.issue(session), 1);
      assert.equal(await pages.issue(session), 0);
      session.end();
      const { events, journalRef } = pages.finish();
      return { ...options, replay: events, replayRef: journalRef, stillAuthorized: () => state.approved };
    },
  };
}

async function harness(t, { missing = false, consent = true, classic = false, pages, viewer } = {}) {
  const catalog = catalogDb(), accounts = new PublisherAccounts(catalog), states = new Map();
  t.after(() => { catalog.close(); for (const state of states.values()) state.storage.close(); });
  const user = await signIn(accounts);
  const fixture = pages && pageFixture();
  const validators = classic ? await archive(readFileSync(process.env.ID_EARLIER_BRICKS_WASM),
    "bricks", "0.1.0", "7c22207c7d58d3f271e0ee066ec2f07dc65fd3fb") :
    await archive(viewer ?? buildSyntheticRocWasmBytes({}, { wants: JSON.stringify({ requests: [fixture?.request ?? request] }),
      afterUpdateWants: pages ? '{"requests":[]}' : '{"subscribe":["time.tick:50"]}' }));
  const [entry] = validators;
  const held = missing ? { miss: "unavailable" } : {
    bytes: encode("retained"), binding: digest(encode("signed-binding")), version: "1", via: "newest", encoding: "utf8",
  };
  const state = { status: "active", held, reads: [], attempts: [], lookups: [], approved: true };
  const options = {
    issuer, accounts, authorize: context => context.owner === user.owner ? state.status : "withheld",
    allow: ({ owner }) => owner === user.owner && state.approved,
    retainedPages: pages ? context => {
      state.lookups.push(context);
      return state.pages;
    } : undefined,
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
  } else if (pages) {
    state.pages = await fixture.record(session, entry.evidence, viewer, state);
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
  if (pages) {
    const { historyGeneration: generation } = await mine({ accounts, env, user });
    state.pages.pin = { owner: user.owner, generation, runId: sourceId,
      sha256: JSON.parse(exportRunJson({ header, frames })).sha256, releaseSha256: entry.evidence.releaseSha256 };
  }
  state.reads = [];
  return { accounts, entry, env, user, history, upload, state, post, last: frames.at(-1).stateHash };
}

const step = ({ playId, next }, action, extra) => ({ playId, step: next, action, ...extra });

test("only owner exact replay accepts an independently pinned page journal offline", async t => {
  const { history, state, last, entry } = await harness(t, { pages: true });
  t.mock.method(globalThis, "fetch", assert.fail);
  const { pin, replayRef } = state.pages;
  await history({ action: "exact", replayRef }, { code: 400 });
  state.status = "quarantined";
  assert.equal((await history({ action: "exact" })).status, "inspection-only");
  state.status = "active";
  await history({ action: "start" }, { code: 409 });
  assert.deepEqual(state.lookups, []);
  const result = await history({ action: "exact", generation: pin.generation });
  assert.deepEqual(result, { status: "exact", publishable: false, retracted: false, finalStateHash: last });
  assert.deepEqual(state.lookups, [{ pin, release: entry.evidence }]);
  assert.deepEqual(state.attempts, []);
  assert.equal(fetch.mock.callCount(), 0);
});

test("an owner cannot reuse a missing, changed, revoked or older generation page grant", async t => {
  const { history, state, post, upload } = await harness(t, { pages: true });
  const held = state.pages;
  const damaged = structuredClone(held.replay);
  damaged[0].bytes[0] ^= 1;
  const denied = async () => {
    const result = await history({ action: "exact" });
    assert.equal(result.status, "incomplete", result.reason);
    assert.equal(result.publishable, false);
    assert.equal(result.finalStateHash, undefined);
  };
  state.pages = null;
  await denied();
  for (const change of [
    ...Object.keys(held.pin).map(key => ({ pin: { ...held.pin, [key]: "other" } })),
    { replay: undefined }, { replayRef: undefined }, { replay: damaged }, { policy: "changed" },
    { active: () => false }, { visible: () => false }, { resolve: () => null },
    { admission: { ...held.admission, expires: 1 } }, { budget: { ...held.budget, effects: 0 } },
    { stillAuthorized: undefined }, { stillAuthorized: async () => true },
    { resolve() { state.approved = false; return held.resolve(); } },
  ]) {
    state.pages = { ...held, ...change };
    await denied();
  }
  state.approved = true;
  state.pages = held;
  await post(sourceId, undefined, { method: "DELETE" });
  await upload();
  await denied();
  assert.notEqual(state.lookups.at(-1).pin.generation, held.pin.generation);
  assert.deepEqual(state.attempts, []);
});

test("logout during retained page lookup withholds the result", async t => {
  const { history, state, user } = await harness(t, { pages: true });
  const { resolve } = state.pages;
  state.pages.resolve = async () => { await user.logout(); return resolve(); };
  const result = await history({ action: "exact" }, { code: 409 });
  assert.equal(result.reason, "session-changed");
  assert.equal(result.finalStateHash, undefined);
});

if (process.env.ID_GRAPH_PAGES_WEB) test("the owner verifies all three Roc viewer pages in order", async t => {
  const { history, state, last } = await harness(t, { pages: true, viewer: readFileSync(process.env.ID_GRAPH_PAGES_WEB) });
  assert.equal(state.pages.replay.length, 3);
  const result = await history({ action: "exact" });
  assert.equal(result.finalStateHash, last, result.reason);
  state.pages.replay.reverse();
  assert.equal((await history({ action: "exact" })).reason, "invalid-page-journal");
});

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

async function mine(h) {
  const request = new Request(issuer + "/try/runs?mine=1", { headers: { cookie: h.user.cookie } });
  const response = await routeRuns(request, h.env, await h.accounts.actor(request), () => true);
  assert.equal(response.status, 200);
  assert.equal(response.headers.get("cache-control"), "private, no-store");
  return (await response.json()).items.find(row => row.runId === sourceId);
}

test("owner listing offers only registered history and detects a stale selection before playback", async t => {
  const h = await harness(t);
  const { historyGeneration: generation } = await mine(h);
  assert.ok(generation);
  assert.equal((await h.history({ action: "exact", generation })).status, "exact");
  await h.post(sourceId, undefined, { method: "DELETE" });
  await h.upload();
  assert.notEqual((await mine(h)).historyGeneration, generation);
  for (const action of ["start", "exact"])
    assert.equal((await h.history({ action, generation }, { code: 409 })).reason, "source-changed");
  h.state.status = "withheld";
  assert.equal((await mine(h)).historyGeneration, undefined);
  h.state.status = "active";
  delete h.env.PRIVATE_HISTORY;
  assert.equal((await mine(h)).historyGeneration, undefined);
});

if (process.env.ID_HISTORY_BROWSER === "1") {
  for (const classic of [false, true]) test("mobile owner history through the player and private run store · " +
    (classic ? "archived Bricks" : "missing graph answer"), async t => {
    const { chromium } = await import("playwright-core");
    const h = await harness(t, { classic, missing: !classic });
    const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
    t.after(() => browser.close());
    const page = await browser.newPage({ viewport: { width: 390, height: 844 }, hasTouch: true });
    page.setDefaultTimeout(6500);
    const [name, value] = h.user.cookie.split("=");
    await page.context().addCookies([{ name, value, url: issuer + "/", secure: true, httpOnly: true }]);
    const sent = [], errors = [];
    page.on("pageerror", e => errors.push(e.message));
    const files = new Map(["replay-viewer.mjs", "replay-overlay.mjs", "private-history.mjs", "replay.css"]
      .map(path => ["/try/player/" + path, new URL("../player/" + path, import.meta.url)]));
    for (const path of ["renderer.mjs", "runtime.mjs", "live-session.mjs", "run-replay.mjs"])
      files.set("/try/player/" + path, new URL("../../id/examples/roc-web-wasm/web/" + path, import.meta.url));
    await page.route("**/*", async route => {
      const req = route.request(), url = new URL(req.url());
      if (url.origin !== issuer) { errors.push("unexpected origin"); return route.abort(); }
      if (url.pathname === "/") return route.fulfill({ contentType: "text/html",
        body: '<meta name="viewport" content="width=device-width,initial-scale=1">' +
          '<link rel="stylesheet" href="/try/player/replay.css"><main></main>' });
      if (files.has(url.pathname)) return route.fulfill({ body: readFileSync(files.get(url.pathname)),
        contentType: url.pathname.endsWith(".css") ? "text/css" : "text/javascript" });
      if (!url.pathname.startsWith("/try/runs")) { errors.push(url.pathname); return route.abort(); }
      const request = new Request(req.url(), { headers: await req.allHeaders(), method: req.method(),
        ...(req.postDataBuffer() ? { body: req.postDataBuffer() } : {}) });
      if (request.method === "POST") {
        assert.equal(url.pathname, "/try/runs/" + sourceId + "/history");
        assert.equal(request.headers.get("x-id-viewer"), h.user.owner);
        sent.push(req.postDataJSON().action);
      }
      const response = await routeRuns(request, h.env, await h.accounts.actor(request), () => true);
      return route.fulfill({ status: response.status, body: await response.text(),
        headers: Object.fromEntries(response.headers) });
    });
    await page.goto(issuer);
    await page.evaluate(async ({ owner, appId }) => {
      const { createRunSyncClient, mountReplayPanel } = await import("/try/player/replay-viewer.mjs");
      window.viewer = owner;
      const historyOwner = () => window.viewer;
      window.panel = mountReplayPanel({ standaloneRoot: document.querySelector("main"),
        appId, hosted: true, historyOwner, canSync: () => Boolean(window.viewer),
        syncClient: createRunSyncClient({ ownerId: historyOwner, requireOwner: true, canUpload: () => false }) });
    }, { owner: h.user.owner, appId: h.entry.evidence.appId });
    const panel = page.locator(".replay-history");
    const tap = name => panel.getByRole("button", { name, exact: true }).tap();
    await tap("Verify archived run");
    await panel.getByText(/Exact replay verified/).waitFor();
    assert.deepEqual(h.state.attempts, []);
    await tap("Play this version");
    await panel.getByText(/New private run/).waitFor();
    if (classic) {
      await tap("Step 100 ms");
    } else {
      await panel.getByText(/Current answer.*now\/v1.*original unavailable/).waitFor();
      await panel.getByLabel("Private run input").fill("new");
      await tap("Send input");
      await tap("Step 50 ms");
    }
    await tap("Finish private run");
    await panel.getByText(/Private run finished/).waitFor();
    const [file] = await Promise.all([page.waitForEvent("download"), tap("Save private replay")]);
    const text = readFileSync(await file.path(), "utf8");
    const { bundle } = reimportRunBundle(text);
    assert.notEqual(bundle.header.runId, sourceId);
    assert.equal(bundle.header.modeRoot, "historical");
    assert.equal(bundle.header.consent.publicGraph, false);
    assert.equal(bundle.header.consent.privateArchive, false);
    assert.ok(bundle.frames.some(f => f.kind === "tick"));
    if (!classic) assert.equal(bundle.frames[2].payload.provenance.source, "current");
    assert.deepEqual(sent, ["exact", "start", ...(classic ? [] : ["input"]), "tick", "end"]);
    h.state.status = "retracted";
    await tap("Play this version");
    await panel.getByText("Retracted · inspection only").waitFor();
    assert.equal(await panel.getByRole("button", { name: "Save private replay" }).count(), 0);
    h.state.status = "quarantined";
    await tap("Verify archived run");
    await panel.getByText("Quarantined · inspection only").waitFor();
    assert.equal(await panel.locator(".history-surface").textContent(), "");
    await page.evaluate(() => { window.viewer = null; window.panel.clearHistory(); });
    assert.equal(await panel.count(), 0);
    assert.deepEqual(errors, []);
  });
}
