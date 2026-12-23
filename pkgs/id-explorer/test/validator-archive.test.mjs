import test from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { archive, collect, cloudflare } from "../archive-validators.mjs";
import { validatorsPath, validatorResponse } from "../src/validator-archive.mjs";

const revision = "b".repeat(40);
const build = Buffer.from([0,97,115,109,1,0,0,0]);
const wasmSha256 = createHash("sha256").update(build).digest("hex");
const catalog = Buffer.from(JSON.stringify([{ id: "sample", wasmSha256 }]));
const read = path => path.endsWith(".json") ? catalog : path.endsWith(".wasm") ? build : Buffer.from(path);
const request = path => new Request("https://test.invalid" + validatorsPath + path);

test("archive immutable releases, deduplicate, reject catalog drift and serve only intact bytes", async () => {
  const memory = new Map();
  let writes = 0;
  const store = { get: key => memory.get(key), put: (key, data) => { writes++; memory.set(key, data); } };
  const { objects, descriptor } = collect(revision, read);
  assert.equal(objects.size, 7);
  assert.equal(descriptor.apps[0].validatorSha256, wasmSha256);
  assert.throws(() => collect(revision, path => path.endsWith(".wasm") ? Buffer.from("wrong") : read(path)));
  await assert.rejects(archive({ objects, descriptor }, { ...store, put() { throw Error("outage"); } }));
  assert.equal(memory.size, 0);
  await archive({ objects, descriptor }, store);
  assert.equal(writes, 9);
  await archive({ objects, descriptor }, store);
  assert.equal(writes, 10);
  await assert.rejects(archive({ objects, descriptor: { ...descriptor, apps: [] } }, store));
  const bucket = { get(key) {
    const data = memory.get(key.slice("validators-v1-".length).replace("-", "/"));
    return data && new Response(data);
  }};
  const path = "sha256/" + wasmSha256 + ".wasm";
  const served = await validatorResponse(request(path), bucket);
  assert.deepEqual(Buffer.from(await served.arrayBuffer()), build);
  const doc = await validatorResponse(request("release/" + revision + ".json"), bucket);
  assert.deepEqual(await doc.json(), descriptor);
  assert.equal((await validatorResponse(request("last-complete.json"), bucket)).status, 404);
  const workerPath = "release/" + revision + "/player/replay-worker.mjs";
  const worker = await validatorResponse(request(workerPath), bucket);
  assert.equal(worker.headers.get("content-type"), "text/javascript");
  assert.match(worker.headers.get("content-security-policy"), /connect-src 'none'/);
  assert.equal(worker.headers.get("x-id-object-sha256"), descriptor.workerSha256);
  const wakePath = "release/" + revision + "/reach/wake-worker.mjs";
  const wake = await validatorResponse(request(wakePath), bucket);
  assert.equal(wake.headers.get("content-type"), "text/javascript");
  assert.match(wake.headers.get("content-security-policy"), /connect-src 'none'/);
  assert.equal(wake.headers.get("x-id-object-sha256"), descriptor.wakeWorkerSha256);
  assert.notEqual(descriptor.workerSha256, descriptor.wakeWorkerSha256);
  assert.equal((await validatorResponse(request(wakePath.replace("reach", "player")), bucket)).status, 404);
  memory.set("sha256/" + descriptor.wakeWorkerSha256 + ".mjs", Buffer.from("incorrect"));
  assert.equal((await validatorResponse(request(wakePath), bucket)).status, 502);
  const direct = await validatorResponse(request("sha256/" + descriptor.workerSha256 + ".mjs"), bucket);
  assert.equal(direct.headers.get("content-type"), "text/plain");
  memory.set("sha256/" + descriptor.workerSha256 + ".mjs", Buffer.from("wrong code"));
  assert.equal((await validatorResponse(request(workerPath), bucket)).status, 502);
  memory.set(path, Buffer.from("tampered"));
  assert.equal((await validatorResponse(request(path), bucket)).status, 502);
});

test("publisher limits credentials to fixed origins and fails closed", async () => {
  const env = { CLOUDFLARE_ACCOUNT_ID: "0".repeat(32), CLOUDFLARE_API_TOKEN: "fixture" };
  const api = cloudflare(env, (url, opts) => {
    assert.equal(new URL(url).host, "api.cloudflare.com");
    assert.equal(opts.redirect, "error");
    return new Response(null, { status: opts.method === "GET" ? 404 : 403 });
  });
  assert.equal(await api.get("last-complete.json"), null);
  await assert.rejects(api.put("last-complete.json", Buffer.from("[]")), /403/);
});

test("Oracle: replay-worker enforces zero imports, replays mocked effects synchronously with pinned revision/objectId, and surfaces alternate validator divergence", async (t) => {
  const { cpSync, mkdirSync, mkdtempSync, rmSync } = await import("node:fs");
  const { tmpdir } = await import("node:os");
  const { join } = await import("node:path");
  const { pathToFileURL } = await import("node:url");
  const { RunSession, sha256HexSync } = await import("../../id/examples/roc-web-wasm/web/live-session.mjs");
  const { WebWasmApp } = await import("../../id/examples/roc-web-wasm/web/runtime.mjs");
  const { buildSyntheticRocWasmBytes } = await import("./roc-wasm-fixture.mjs");
  const { buildValidatorVersionOptions, classifyRunTrust, createLocalRunStore, mountReplayPanel } = await import("../player/replay-viewer.mjs");

  const stage = mkdtempSync(join(tmpdir(), "val-arch-mock-"));
  t.after(() => rmSync(stage, { recursive: true, force: true }));
  mkdirSync(join(stage, "player/club"), { recursive: true });
  mkdirSync(join(stage, "community"));
  for (const file of ["runtime.mjs", "live-session.mjs", "run-replay.mjs"]) {
    cpSync(new URL("../../id/examples/roc-web-wasm/web/" + file, import.meta.url), join(stage, "player", file));
  }
  for (const file of ["player/replay-worker.mjs", "player/club/app-services.mjs", "player/club/score-proof.mjs", "community/target.mjs"]) {
    cpSync(new URL("../" + file, import.meta.url), join(stage, file));
  }
  const { checkArchivedRun, summarizeMockedEffects } = await import(pathToFileURL(join(stage, "player/replay-worker.mjs")));

  // Build an import-free Wasm guest that emits a single leaderboard.read effect and clears it on seat 0.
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
  const sWantsPending = place('{"subscribe":["time.tick:50"],"requests":[{"id":"r1","cap":"leaderboard.read","args":{"scope":"bricks"}}]}');
  const sWantsIdle = place('{"subscribe":["time.tick:50"],"requests":[]}');
  const sView = place('{"kind":"text","text":"mock-view"}');
  const sLayout = place("roc-layout");
  const sRec = place('{"score":30,"lives":0,"bricks_left":37,"app_result":{"app_id":"bricks","outcome":"finished","players":["player"],"result_kind":"score","score":30}}');
  const types = [[[], [T.i32]], [[T.i32], [T.i32]], [[T.i32, T.i32], []], [[T.i64], [T.i32]], [[T.i32, T.i32, T.i32, T.i32], [T.i32]], [[T.i32, T.i64, T.i64], [T.i32]], [[T.i32, T.i32], [T.i32]]];
  const fnInit = [0, ...i32c(0), ...i32c(1), 0x36, 2, 0, ...i32c(4), ...i32c(0), 0x36, 2, 0, ...i32c(16), ...i32c(4096), 0x36, 2, 0, ...i32c(1), 0x0b];
  const fnUpdate = [0, ...i32c(4), ...i32c(4), 0x28, 2, 0, ...i32c(1), 0x6a, 0x36, 2, 0,
    0x02, T.void, 0x20, 1, 0x0d, 0, ...i32c(0), ...i32c(0), 0x36, 2, 0, 0x0b, 0x20, 0, 0x0b];
  const retStatic = s => [0, ...i32c(12), ...i32c(s.len), 0x36, 2, 0, ...i32c(s.start), 0x0b];
  const fnWants = [0, 0x02, T.void, ...i32c(0), 0x28, 2, 0, 0x45, 0x0d, 0,
    ...i32c(12), ...i32c(sWantsPending.len), 0x36, 2, 0, ...i32c(sWantsPending.start), 0x0f, 0x0b,
    ...i32c(12), ...i32c(sWantsIdle.len), 0x36, 2, 0, ...i32c(sWantsIdle.start), 0x0b];
  const fnSnap = [0, ...i32c(1024), ...i32c(0), 0x28, 2, 0, ...i32c(48), 0x6a, 0x3a, 0, 0,
    ...i32c(1025), ...i32c(4), 0x28, 2, 0, ...i32c(65), 0x6a, 0x3a, 0, 0, ...i32c(12), ...i32c(2), 0x36, 2, 0, ...i32c(1024), 0x0b];
  const fnAlloc = [0, ...i32c(4096), 0x0b];
  const bodies = [[0, ...i32c(1), 0x0b], fnAlloc, [0, 0x0b], fnInit, fnUpdate, retStatic(sView), retStatic(sLayout),
    retStatic(sRec), fnWants, fnSnap, [0, ...i32c(1), 0x0b], [0, ...i32c(12), 0x28, 2, 0, 0x0b], [0, ...i32c(256), 0x0b], [0, ...i32c(0), 0x0b]];
  const fnTypes = [0, 1, 2, 3, 4, 1, 5, 1, 1, 1, 6, 0, 0, 0];
  const exports = [
    ["memory", 2, 0], ["web_abi_version", 0, 0], ["web_alloc", 0, 1], ["web_free", 0, 2],
    ["web_init", 0, 3], ["web_update", 0, 4], ["web_view", 0, 5], ["web_layout", 0, 6],
    ["web_records", 0, 7], ["web_wants", 0, 8], ["web_snapshot", 0, 9], ["web_restore", 0, 10],
    ["web_out_len", 0, 11], ["web_error_ptr", 0, 12], ["web_error_len", 0, 13],
  ];
  const mockBytes = new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    ...sec(1, [...uleb(types.length), ...types.flatMap(([p, r]) => [0x60, ...wl(p), ...wl(r)])]),
    ...sec(3, [...uleb(fnTypes.length), ...fnTypes.flatMap(uleb)]),
    ...sec(5, [1, 0, ...uleb(1)]),
    ...sec(7, [...uleb(exports.length), ...exports.flatMap(([n, k, idx]) => [...wl(enc(n)), k, ...uleb(idx)])]),
    ...sec(10, [...uleb(bodies.length), ...bodies.flatMap(wl)]),
    ...sec(11, [...uleb(segs.length), ...segs.flatMap(s => [0, ...i32c(s.start), 0x0b, ...wl(s.bytes)])]),
  ]);
  const mockDigest = sha256HexSync(mockBytes);
  const mockRev = "d".repeat(40);
  const altBytes = buildSyntheticRocWasmBytes({ score: 99, lives: 0, bricks_left: 30 });
  const altDigest = sha256HexSync(altBytes);
  const altRev = "e".repeat(40);

  let now = 1000;
  const session = new RunSession({
    runId: "worker-mock", appId: "bricks", appVersion: "1", seed: 1n,
    settings: { appVersion: "1" }, buildSha256: mockDigest, startedAt: 1000,
    clock: () => now, guest: await WebWasmApp.instantiate(mockBytes, 1n, { buildSha256: mockDigest }),
  });
  session.start();
  now = 1016;
  const [req] = session.issueEffects(r => r.cap === "leaderboard.read");
  req.resolve({ rows: [] });
  now = 1032;
  session.end({ nowMs: 1032 });
  const bundle = session.exportBundle();
  bundle.summary.receipt = {
    mode: "live",
    revision: mockRev,
    validatorSha256: mockDigest,
    validatorId: mockDigest,
    score: 30,
  };

  const out = await checkArchivedRun({ bundle, bytes: mockBytes, digest: mockDigest });
  assert.equal(out.verification.verified, true, out.verification.error);
  assert.equal(out.verification.validatorRevision, mockRev);
  assert.equal(out.verification.validatorObjectId, mockDigest);
  assert.deepEqual(out.verification.mockedEffects, {
    present: true, issues: 1, completions: 1, paired: 1, unpaired: 0,
    streams: ["leaderboard.read"], sameTick: true, syncDelivery: true, liveOnly: 0,
  });
  assert.equal(summarizeMockedEffects(bundle.frames.slice(0, 2)).unpaired, 1);

  // Alternate validator version re-verification surfaces divergence and pins alternate objectId/revision
  const altOut = await checkArchivedRun({
    bundle, bytes: altBytes, digest: altDigest,
    validatorRevision: altRev, validatorObjectId: altDigest,
  });
  assert.equal(altOut.verification.verified, false);
  assert.equal(altOut.verification.original, false);
  assert.equal(altOut.verification.validatorRevision, altRev);
  assert.equal(altOut.verification.validatorObjectId, altDigest);
  assert.equal(bundle.summary.receipt.validatorId, mockDigest);

  // Version selector options default to the exact recorded validatorId/revision
  const opts = buildValidatorVersionOptions(bundle, [
    { source: "archive", validatorId: altDigest, revision: altRev, label: "Archived v2" },
    { source: "graph", validatorId: altDigest, revision: altRev, packId: "content/raw-blake3-256.abc" },
  ]);
  assert.equal(opts[0].isDefault, true);
  assert.equal(opts[0].validatorId, mockDigest);
  assert.equal(opts[0].revision, mockRev);
  assert.equal(opts.length, 3);

  // Trust tier classification matches all four UI states
  assert.equal(classifyRunTrust(bundle, { verified: true, receiptChecked: true, receiptTrust: "audited" }).key, "audited");
  assert.equal(classifyRunTrust(bundle, { verified: true, receiptChecked: true, receiptTrust: "verified" }).key, "verified");
  assert.equal(classifyRunTrust(bundle, { verified: true }).key, "client_simulated");
  assert.equal(classifyRunTrust({ header: { offline: true }, frames: [] }, null).key, "offline");
  assert.equal(classifyRunTrust({ header: { offline: false }, frames: [] }, null).key, "self_reported");

  // refreshCacheMeter clears stuck "Checking local storage…" text once counts resolve
  const byId = new Map();
  const makeNode = tag => {
    const node = {
      tagName: tag.toUpperCase(), _id: "", className: "", textContent: "", hidden: false, disabled: false,
      value: "", children: [], dataset: {}, attributes: new Map(),
      get id() { return this._id; },
      set id(v) { this._id = v; if (v) byId.set(v, this); },
      append(...kids) { this.children.push(...kids); },
      replaceChildren(...kids) { this.children = [...kids]; },
      setAttribute(k, v) { this.attributes.set(k, String(v)); },
      removeAttribute(k) { this.attributes.delete(k); },
      querySelector() { return null; },
      insertBefore(n) { this.children.push(n); },
    };
    return node;
  };
  const doc = { createElement: makeNode, getElementById: id => byId.get(id) ?? null };
  const panel = mountReplayPanel({ doc, controlsRoot: makeNode("div"), runStore: createLocalRunStore({ idb: null }), storage: null });
  assert.equal(doc.getElementById("cache-status").textContent, "Checking local storage…");
  await panel.refreshCacheMeter();
  assert.doesNotMatch(doc.getElementById("cache-status").textContent, /Checking local storage/);
  assert.match(doc.getElementById("cache-status").textContent, /^Measured /);
});

test("only matching local issuer, guest and runtime can carry a server badge", async () => {
  const { classifyRunTrust, replayVerificationPlan } = await import("../player/replay-viewer.mjs");
  for (const mode of ["live", "replay"]) for (const peer of [true,false])
    for (const original of [true,false]) for (const archived of [true,false]) {
      const digest = original ? "a" : "b";
      const proof = { mode, receiptChecked: true, revision: "r1" };
      const entry = { validatorId: digest, revision: archived ? "r1" : "r2" };
      const plan = replayVerificationPlan(proof, digest, "a", entry, peer, false);
      const expected = !peer && original && archived ? (mode === "live" ? "audited" : "verified") : null;
      assert.equal(plan.receiptTrust, expected);
      assert.equal(plan.revision, entry.revision);
      assert.equal(plan.comparison, !original || !archived);
      const imported = { summary: { trust: "audited" } };
      assert.equal(classifyRunTrust(imported).key, "self_reported");
      assert.equal(classifyRunTrust(imported, { ...plan, verified: false, receiptChecked: true }).key, "self_reported");
      assert.equal(classifyRunTrust(imported, { ...plan, verified: true,
        receiptChecked: true, peerSigned: peer }).key, expected ?? "client_simulated");
    }
  assert.deepEqual(replayVerificationPlan({ receiptChecked:true, mode:"live", revision:"r1" },
    "a", "a", null, true, true), { revision:null, comparison:true, receiptTrust:null });
});
