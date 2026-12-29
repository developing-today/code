// Real Miniflare (workerd) end-to-end tests for /try/runs/*, DO SQLite + R2 offload,
// D1 runs_public + app.run.v1 graph actions, HTML/JSON negotiation, fail-closed
// verification (workerd CompileError + precompiled WebAssembly.Module + rallyGame),
// tamper divergence detection, and hard super-backroom-pool leaderboard exclusion.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import test from "node:test";
import { build } from "esbuild";
import {
  RunSession,
  exportRunJson,
  exportRunPack,
  exportStandaloneReplayHtml,
  hashSettingsSync,
  reimportRunBundle,
  sha256HexSync,
} from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { WebWasmApp, computeWasmSha256 } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { DatabaseSync } from "node:sqlite";
import { subjectOf } from "../community/action-record.mjs";
import { queryRunsPublicRank, routeRuns, runsPublicSchemaSql, serveRuns, sweepRuns, verifyServerRun } from "../src/runs.mjs";
import { createRunSyncClient } from "../player/replay-viewer.mjs";
import { rallyGame } from "../super/rally.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";
import { origin, signIn, ok } from "./launchpad-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");

async function launchWorker(t, syntheticWasmBytes) {
  const { outputFiles } = await build({
    entryPoints: ["src/public.ts"],
    format: "esm",
    bundle: true,
    write: false,
    external: ["cloudflare:*", "node:*"],
  });
  const sha = await computeWasmSha256(syntheticWasmBytes);
  const catalog = JSON.stringify([{ id: "synth-wasm", version: "0.1.0", wasmSha256: sha }]);
  const options = {
    cf: {},
    workers: [{
      name: "launchpad",
      modules: [{ type: "ESModule", path: "public.mjs", contents: outputFiles[0].text }],
      compatibilityDate: "2026-10-01",
      compatibilityFlags: ["nodejs_compat"],
      durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
      serviceBindings: {
        STARTER: (req) => {
          const path = new URL(req.url).pathname;
          if (path === "/try/player/catalog.json") {
            return new Response(catalog, { headers: { "content-type": "application/json" } });
          }
          if (path === "/try/player/apps/synth-wasm-web.wasm") {
            return new Response(syntheticWasmBytes, { headers: { "content-type": "application/wasm" } });
          }
          return new Response("Not found", { status: 404 });
        },
      },
      d1Databases: { GRAPH: "graph-test" },
      r2Buckets: ["PACKAGES", "GRAPH_BLOBS"],
    }],
  };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());
  return mf;
}

const api = (mf, path, init = {}) => mf.dispatchFetch(origin + path, init);

test("Oracle: an online run resumed from an offline export retains its exact prefix, consent and offline tier", async (t) => {
  const mf = await launchWorker(t, buildSyntheticRocWasmBytes());
  const alice = await signIn(mf);
  let offline = false;
  const run = new RunSession({
    runId: "reconnect-archive-001", appId: "rally", guest: rallyGame,
    buildSha256: "rally-1", seed: 7n, settings: { hz: 60, mode: "practice" },
    startedAt: 1_700_000_000_000, isOffline: () => offline,
    participants: [{ seat: 1, playerId: alice.actor }],
    consent: { privateArchive: true, publicGraph: false },
  });
  const batches = [];
  const client = createRunSyncClient({
    origin, ownerId: () => alice.actor, requireOwner: true,
    fetchFn: (url, init) => {
      const path = new URL(url);
      if (path.pathname.endsWith("/frames")) batches.push(JSON.parse(init.body).frames.map(f => f.seq));
      return api(mf, path.pathname + path.search, {
        method: init.method || "GET", headers: { origin, cookie: alice.cookie, ...init.headers },
        ...(init.body ? { body: init.body } : {}),
      });
    },
  });
  run.start();
  run.input({ direction: 1 }, { nowMs: 1_700_000_000_010 });
  assert.equal((await client.uploadBundle(run.exportBundle())).ok, true);
  offline = true;
  run.tick({ interval: 16, mode: "play", now: 1_700_000_000_020 });
  run.end({ nowMs: 1_700_000_000_021 });
  const saved = run.exportBundle();
  assert.equal(saved.header.offline, true);
  // Plain starts remain strict. An explicit resume must still match all
  // other fields, and cannot silently add public disclosure.
  assert.equal((await client.startRun(saved.header)).status, 409);
  const changedConsent = structuredClone(saved);
  changedConsent.header.consent.publicGraph = true;
  assert.equal((await client.uploadBundle(changedConsent)).status, 409);
  const changedInput = structuredClone(saved);
  changedInput.frames[1].payload.direction = -1;
  assert.equal((await client.uploadBundle(changedInput)).status, 409);
  assert.deepEqual(batches, [[1, 2]]);
  assert.equal((await client.uploadBundle(saved)).ok, true);
  assert.equal((await client.uploadBundle(saved)).ok, true);
  assert.deepEqual(batches, [[1, 2], [3, 4]]);
  const result = await client.fetchRun(saved.header.runId);
  assert.deepEqual(result.frames, saved.frames);
  assert.equal(result.summary.status, "ended");
  assert.equal(result.summary.offline, true);
  assert.equal(result.summary.trust, "offline");
  assert.equal((await api(mf, "/try/runs/" + saved.header.runId)).status, 404);
});

test("Oracle: /try/runs/* enforces auth, origin, viewer, sequence, caps, private isolation, and HTML/JSON negotiation", async (t) => {
  const wasmBytes = buildSyntheticRocWasmBytes();
  const mf = await launchWorker(t, wasmBytes);
  const alice = await signIn(mf);
  const bob = await signIn(mf);

  const runId = "run-worker-test-001";
  const settings = { hz: 60, mode: "practice" };
  const header = {
    format: "id.run/v1",
    runId,
    appId: "rally",
    appVersion: "1",
    buildSha256: "rally-1",
    modeRoot: "player",
    seed: "7",
    settings,
    settingsHash: hashSettingsSync(settings),
    startedAt: 1_700_000_000_000,
    participants: [{ seat: 1, playerId: alice.actor }],
    offline: false,
    consent: { privateArchive: true, publicGraph: false },
  };

  // Auth, origin, viewer preconditions
  assert.equal((await api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, "content-type": "application/json" },
    body: JSON.stringify(header),
  })).status, 401);

  assert.equal((await api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin: "https://evil.test", cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(header),
  })).status, 403);

  assert.equal((await api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json", "x-id-viewer": bob.actor },
    body: JSON.stringify(header),
  })).status, 409);

  // Start succeeds and is idempotent for identical header, 409 for conflicting header
  const s1 = await (await ok(api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json", "x-id-viewer": alice.actor },
    body: JSON.stringify(header),
  }))).json();
  assert.equal(s1.ok, true);
  assert.equal(s1.run.runId, runId);

  const sDup = await (await ok(api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(header),
  }))).json();
  assert.equal(sDup.duplicate, true);

  assert.equal((await api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ ...header, seed: "99" }),
  })).status, 409);

  // Record a genuine rallyGame run
  const session = new RunSession({ ...header, guest: rallyGame });
  session.start();
  session.input({ direction: 1 });
  session.tick({ interval: 16, mode: "play", now: 1_700_000_000_020 });
  session.pause();
  session.nextTick({ interval: 16, now: 1_700_000_000_040 });
  session.resume();
  session.tick({ interval: 16, mode: "play", now: 1_700_000_000_060 });
  session.end();
  const frames = session.frames;

  // Reject sequence gap (seq 2 before seq 1)
  assert.equal((await api(mf, `/try/runs/${runId}/frames`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: [frames[1]] }),
  })).status, 409);

  // Upload batch 1 (frames 0..3)
  const f1 = await (await ok(api(mf, `/try/runs/${runId}/frames`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: frames.slice(0, 4) }),
  }))).json();
  assert.equal(f1.nextSeq, 5);

  // Reject play tick while paused (seq 5 is currently paused in frames[3]!)
  assert.equal((await api(mf, `/try/runs/${runId}/frames`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: [{ seq: 5, kind: "tick", mode: "play", dtMs: 16, seat: 0, offline: false, payload: { interval: 16, now: 1 } }] }),
  })).status, 409);

  // Idempotent retry of batch 1 succeeds; conflicting retry returns 409
  const f1Dup = await (await ok(api(mf, `/try/runs/${runId}/frames`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: frames.slice(0, 4) }),
  }))).json();
  assert.equal(f1Dup.duplicate, true);

  const alteredBatch1 = structuredClone(frames.slice(0, 4));
  alteredBatch1[1].payload.direction = -1;
  assert.equal((await api(mf, `/try/runs/${runId}/frames`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: alteredBatch1 }),
  })).status, 409);

  // Upload remaining frames through end
  await ok(api(mf, `/try/runs/${runId}/frames`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: frames.slice(4) }),
  }));

  // Appending after end is rejected
  assert.equal((await api(mf, `/try/runs/${runId}/frames`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: [{ seq: frames.length + 1, kind: "input", dtMs: 10, seat: 1, offline: false, payload: {} }] }),
  })).status, 409);

  // Privacy isolation: bob and anon get 404; private run absent from public listing
  assert.equal((await api(mf, `/try/runs/${runId}`)).status, 404);
  assert.equal((await api(mf, `/try/runs/${runId}`, { headers: { cookie: bob.cookie } })).status, 404);
  assert.deepEqual((await (await ok(api(mf, "/try/runs"))).json()).items, []);
  assert.equal((await (await ok(api(mf, "/try/runs?mine=1", { headers: { cookie: alice.cookie } }))).json()).items.length, 1);

  // Owner GET JSON and HTML content negotiation
  const ownerJson = await (await ok(api(mf, `/try/runs/${runId}`, { headers: { cookie: alice.cookie } }))).json();
  assert.equal(ownerJson.frames.length, frames.length);
  const ownerHtmlRes = await ok(api(mf, `/try/runs/${runId}?format=html`, { headers: { cookie: alice.cookie } }));
  assert.match(ownerHtmlRes.headers.get("content-type"), /text\/html/);
  assert.match(ownerHtmlRes.headers.get("content-security-policy"), /default-src 'none'/);
  const ownerHtml = await ownerHtmlRes.text();
  assert.match(ownerHtml, /data-run-viewer/);
  assert.match(ownerHtml, /\/try\/player\/replay-viewer\.mjs/);
  const acceptHtmlRes = await ok(api(mf, `/try/runs/${runId}`, {
    headers: { cookie: alice.cookie, accept: "text/html,application/json" },
  }));
  assert.match(acceptHtmlRes.headers.get("content-type"), /text\/html/);

  // Verify rally run with next_tick -> replayed=true, trust="self_reported" (because next_tick assisted!)
  const vRes = await (await ok(api(mf, `/try/runs/${runId}/verify`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: "{}",
  }))).json();
  assert.equal(vRes.ok, true);
  assert.equal(vRes.replayed, true);
  assert.equal(vRes.nextTickAssisted, true);
  assert.equal(vRes.trust, "self_reported");
});

test("Oracle: R2 > 4 KiB offload, public consent D1 + app.run.v1 graph action, pool exclusion, tamper 422, and delete sweeps R2", async (t) => {
  const wasmBytes = buildSyntheticRocWasmBytes();
  const mf = await launchWorker(t, wasmBytes);
  const alice = await signIn(mf);
  const r2 = await mf.getR2Bucket("GRAPH_BLOBS");

  // 1. Clean public rally run -> trust = "verified" + D1 + app.run.v1 in GRAPH
  const pubRunId = "run-public-rally-001";
  const settings = { hz: 60, mode: "practice" };
  const s = new RunSession({
    runId: pubRunId,
    appId: "rally",
    buildSha256: "rally-1",
    modeRoot: "super",
    seed: 12n,
    settings,
    consent: { privateArchive: true, publicGraph: true },
    guest: rallyGame,
  });
  s.start();
  for (let k = 0; k < 45; k++) {
    s.input({ direction: k % 3 - 1 });
    s.tick({ interval: 16, mode: "play", now: s.header.startedAt + (k + 1) * 16 });
  }
  s.end();

  await ok(api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(s.header),
  }));
  await ok(api(mf, `/try/runs/${pubRunId}/frames`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: s.frames }),
  }));

  const listedBefore = await r2.list({ prefix: "runs/v1/" });
  assert.ok(listedBefore.objects.length >= 1, "Batch > 4096 B must offload to R2 GRAPH_BLOBS");

  const verified = await (await ok(api(mf, `/try/runs/${pubRunId}/verify`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: "{}",
  }))).json();
  assert.equal(verified.ok, true);
  assert.equal(verified.verified, true);
  assert.equal(verified.replayed, true);
  assert.equal(verified.trust, "verified");

  // Anonymous read allowed with CORS header, and app.run.v1 is indexed in /try/graph/api
  const anonGet = await ok(api(mf, `/try/runs/${pubRunId}`));
  assert.equal(anonGet.headers.get("access-control-allow-origin"), "*");
  const anonBundle = await anonGet.json();
  assert.equal(anonBundle.frames.length, s.frames.length);

  const pubList = await (await ok(api(mf, "/try/runs?appId=rally"))).json();
  assert.equal(pubList.items.length, 1);
  assert.equal(pubList.items[0].trust, "verified");

  const actions = await (await ok(api(mf, `/try/graph/api?actionsFor=${encodeURIComponent(subjectOf("id:app/rally"))}&verb=app.run.v1`))).json();
  assert.ok(actions.items.length >= 1, "app.run.v1 action must exist in public graph");
  assert.equal(actions.items[0].value.verb, "app.run.v1");

  // 2. Corrupting the R2 object fails closed with 503
  const r2Key = listedBefore.objects[0].key;
  const origR2Bytes = new Uint8Array(await (await r2.get(r2Key)).arrayBuffer());
  const badBytes = origR2Bytes.slice();
  badBytes[0] ^= 1;
  await r2.put(r2Key, badBytes, { sha256: sha256HexSync(badBytes) });
  assert.equal((await api(mf, `/try/runs/${pubRunId}`)).status, 503);

  // Restore valid R2 object then DELETE run -> sweeps R2 & deletes from runs_public
  await r2.put(r2Key, origR2Bytes, { sha256: sha256HexSync(origR2Bytes) });
  await ok(api(mf, `/try/runs/${pubRunId}`, {
    method: "DELETE",
    headers: { origin, cookie: alice.cookie },
  }));
  assert.equal((await api(mf, `/try/runs/${pubRunId}`)).status, 404);
  assert.equal((await r2.list({ prefix: "runs/v1/" })).objects.length, 0, "DELETE must sweep R2 objects");

  // 3. Tampered rally stateHash fails verification with 422 "State diverged at update N"
  const badId = "run-bad-rally-002";
  const sBad = new RunSession({
    runId: badId,
    appId: "rally",
    buildSha256: "rally-1",
    seed: 12n,
    settings,
    guest: rallyGame,
  });
  sBad.start();
  sBad.input({ direction: 1 });
  sBad.tick({ interval: 16, mode: "play", now: sBad.header.startedAt + 20 });
  sBad.end();
  const badFrames = sBad.frames;
  badFrames[badFrames.length - 1].stateHash = "f".repeat(64);

  await ok(api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(sBad.header),
  }));
  await ok(api(mf, `/try/runs/${badId}/frames`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: badFrames }),
  }));
  const tamperRes = await api(mf, `/try/runs/${badId}/verify`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: "{}",
  });
  assert.equal(tamperRes.status, 422);
  const tamperBody = await tamperRes.json();
  assert.match(tamperBody.error, /^State diverged at update \d+/);

  // 4. Hard super-backroom-pool exclusion
  const poolId = "run-pool-excl-003";
  const poolRun = new RunSession({
    runId: poolId,
    appId: "super-backroom-pool",
    buildSha256: "pool-1",
    seed: 1n,
    getSnapshot: () => "pool-pos",
    getRecords: () => ({ app_result: { outcome: "rack_done", score: 9999, metric: "points" } }),
  });
  poolRun.start();
  poolRun.input({ shot: 1 });
  poolRun.end();
  const pStart = await (await ok(api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(poolRun.header),
  }))).json();
  assert.deepEqual(pStart.leaderboard, { disabled: true, reason: "pool_has_no_score" });
  await ok(api(mf, `/try/runs/${poolId}/frames`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: poolRun.frames }),
  }));
  const pGet = await (await ok(api(mf, `/try/runs/${poolId}`, { headers: { cookie: alice.cookie } }))).json();
  assert.deepEqual(pGet.leaderboard, { disabled: true, reason: "pool_has_no_score" });
  assert.equal(pGet.summary.score, null);
  const pVerify = await (await ok(api(mf, `/try/runs/${poolId}/verify`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: "{}",
  }))).json();
  assert.deepEqual(pVerify.leaderboard, { disabled: true, reason: "pool_has_no_score" });
  assert.equal(pVerify.score ?? null, null);
});

test("Oracle: workerd dynamic WASM compile throws CompileError and fails closed; precompiled WebAssembly.Module verifies deterministically", async (t) => {
  const wasmBytes = buildSyntheticRocWasmBytes();
  const sha = await computeWasmSha256(wasmBytes);
  const mf = await launchWorker(t, wasmBytes);
  const alice = await signIn(mf);

  const guest = await WebWasmApp.instantiate(wasmBytes, 777n);
  const session = new RunSession({
    runId: "run-wasm-worker-001",
    appId: "synth-wasm",
    buildSha256: sha,
    seed: 777n,
    checkpointStride: 1,
    guest,
  });
  session.start();
  session.input("move-a", { seat: 1 });
  session.tick({ interval: 50, mode: "play", now: session.header.startedAt + 50 });
  session.end();

  await ok(api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(session.header),
  }));
  await ok(api(mf, `/try/runs/${session.runId}/frames`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: session.frames }),
  }));

  // Inside workerd without precompiled module: dynamic WebAssembly.compile fails closed!
  const workerVerify = await (await ok(api(mf, `/try/runs/${session.runId}/verify`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: "{}",
  }))).json();
  assert.equal(workerVerify.verified, false);
  assert.equal(workerVerify.replayed, false);
  assert.equal(workerVerify.status, "unverified_wasm_worker_limit");
  assert.equal(workerVerify.trust, "self_reported");

  // With precompiled WebAssembly.Module (matching liveModule / realmModule / container verifier):
  const compiled = await WebAssembly.compile(wasmBytes);
  const precompiledRes = await verifyServerRun(
    session.exportBundle(),
    {},
    { verifyEngine: () => ({ createGuest: (seed) => WebWasmApp.fromModule(compiled, seed, { buildSha256: sha }) }) },
  );
  assert.equal(precompiledRes.statusCode, 200);
  assert.equal(precompiledRes.result.verified, true);
  assert.equal(precompiledRes.result.replayed, true);
  assert.equal(precompiledRes.result.trust, "verified");
});

test("Oracle: VETO-1 forged score on scoreless precompiled gardenModule stays null across /verify, listing, and app.run.v1; Sec #2/BUG-4 checks buildSha256", async (t) => {
  const gardenBytes = buildSyntheticRocWasmBytes();
  const gardenSha = await computeWasmSha256(gardenBytes);
  const { outputFiles } = await build({
    entryPoints: ["src/public.ts"],
    format: "esm",
    bundle: true,
    write: false,
    external: ["cloudflare:*", "node:*"],
  });
  const wrapper = `
    import worker, { PublicLaunchpad as BaseLaunchpad } from "./public.mjs";
    import gardenWasm from "./garden.wasm";
    export * from "./public.mjs";
    export class PublicLaunchpad extends BaseLaunchpad {
      constructor(state, env) {
        super(state, env);
        this.gardenModule = gardenWasm;
      }
    }
    export default worker;
  `;
  const options = {
    cf: {},
    workers: [{
      name: "launchpad",
      modules: [
        { type: "ESModule", path: "entry.mjs", contents: wrapper },
        { type: "ESModule", path: "public.mjs", contents: outputFiles[0].text },
        { type: "CompiledWasm", path: "garden.wasm", contents: gardenBytes },
      ],
      compatibilityDate: "2026-10-01",
      compatibilityFlags: ["nodejs_compat"],
      durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
      serviceBindings: {
        STARTER: (req) => {
          const path = new URL(req.url).pathname;
          if (path === "/try/garden/rules.wasm") {
            return new Response(gardenBytes, { headers: { "content-type": "application/wasm" } });
          }
          if (path === "/try/player/catalog.json") {
            return new Response("[]", { headers: { "content-type": "application/json" } });
          }
          return new Response("Not found", { status: 404 });
        },
      },
      d1Databases: { GRAPH: "graph-test" },
      r2Buckets: ["PACKAGES", "GRAPH_BLOBS"],
    }],
  };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());
  const alice = await signIn(mf);

  const guest = await WebWasmApp.instantiate(gardenBytes, 321n);
  const s = new RunSession({
    runId: "garden-veto-001",
    appId: "garden",
    buildSha256: gardenSha,
    seed: 321n,
    checkpointStride: 1,
    consent: { privateArchive: true, publicGraph: true },
    guest,
  });
  s.start();
  s.input("plant", { seat: 1 });
  s.end();
  const forgedFrames = structuredClone(s.frames);
  forgedFrames.at(-1).payload.app_result = { outcome: "won", score: 999999, metric: "pts" };

  await ok(api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(s.header),
  }));
  await ok(api(mf, `/try/runs/${s.runId}/frames`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: forgedFrames }),
  }));
  const verifyData = await (await ok(api(mf, `/try/runs/${s.runId}/verify`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: "{}",
  }))).json();
  assert.equal(verifyData.verified, true);
  assert.equal(verifyData.replayed, true);
  assert.equal(verifyData.trust, "verified");
  assert.equal(verifyData.score, null);
  assert.equal(verifyData.metric, null);
  assert.equal(verifyData.run.score, null);
  assert.equal(verifyData.run.metric, null);

  const list = await (await ok(api(mf, "/try/runs?appId=garden"))).json();
  const pubRow = list.items.find((r) => r.runId === s.runId);
  assert.ok(pubRow);
  assert.equal(pubRow.trust, "verified");
  assert.equal(pubRow.score, null);
  assert.equal(pubRow.metric, null);

  const graphFeed = await (await ok(api(mf, `/try/graph/api?actionsFor=${encodeURIComponent(subjectOf("id:app/garden"))}&verb=app.run.v1`))).json();
  const decodedActions = [];
  for (const a of graphFeed.items) {
    const objId = a.value?.object;
    assert.ok(objId, "expected object ref on app.run.v1 action");
    const blobRes = await ok(api(mf, `/try/graph/api?blob=${encodeURIComponent(objId)}`));
    const body = await blobRes.json();
    decodedActions.push({ seq: a.seq, body });
  }
  const verifiedAction = decodedActions.find((a) => a.body?.runId === s.runId && a.body?.trust === "verified");
  assert.ok(verifiedAction, `expected verified app.run.v1 graph action; got: ${JSON.stringify(decodedActions)}`);
  assert.equal(verifiedAction.body.score, null);
  assert.equal(verifiedAction.body.metric, null);

  // Sec #2 / BUG-4: forged 64-hex buildSha256 and "unpinned" MUST fail 422 build_mismatch even with precompiled gardenModule
  for (const badSha of ["f".repeat(64), "unpinned"]) {
    const badId = `garden-badsha-${badSha === "unpinned" ? "unp" : "hex"}`;
    const gBad = await WebWasmApp.instantiate(gardenBytes, 1n);
    const sBad = new RunSession({ runId: badId, appId: "garden", buildSha256: badSha, seed: 1n, checkpointStride: 1, guest: gBad });
    sBad.start();
    sBad.end();
    await ok(api(mf, "/try/runs/start", {
      method: "POST",
      headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
      body: JSON.stringify(sBad.header),
    }));
    await ok(api(mf, `/try/runs/${badId}/frames`, {
      method: "POST",
      headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
      body: JSON.stringify({ frames: sBad.frames }),
    }));
    const vBad = await api(mf, `/try/runs/${badId}/verify`, {
      method: "POST",
      headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
      body: "{}",
    });
    assert.equal(vBad.status, 422);
    assert.equal((await vBad.json()).status, "build_mismatch");
  }
});

test("Oracle: F-01 start header conflict 409, F-02 rally guest_error 422, F8 canonical expansion 413, and N6 Accept q-weight", async (t) => {
  const wasmBytes = buildSyntheticRocWasmBytes();
  const mf = await launchWorker(t, wasmBytes);
  const alice = await signIn(mf);

  // F-01: conflicting consent, offline, modeRoot, participants, and pinned -> 409
  const baseHeader = {
    format: "id.run/v1",
    runId: "f01-conflict-001",
    appId: "rally",
    appVersion: "1",
    buildSha256: "rally-1",
    modeRoot: "player",
    seed: "7",
    settings: {},
    settingsHash: hashSettingsSync({}),
    startedAt: 1700000000000,
    participants: [{ seat: 1, playerId: alice.id }],
    offline: false,
    consent: { privateArchive: true, publicGraph: false },
  };
  await ok(api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(baseHeader),
  }));
  // Identical retry -> 200 duplicate
  const dup = await api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(baseHeader),
  });
  assert.equal(dup.status, 200);
  assert.equal((await dup.json()).duplicate, true);
  // Altered fields -> 409
  const conflicts = [
    { ...baseHeader, consent: { privateArchive: true, publicGraph: true } },
    { ...baseHeader, offline: true },
    { ...baseHeader, modeRoot: "super" },
    { ...baseHeader, participants: [{ seat: 2, playerId: "hijack" }] },
    { ...baseHeader, pinned: true },
  ];
  for (const c of conflicts) {
    const res = await api(mf, "/try/runs/start", {
      method: "POST",
      headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
      body: JSON.stringify(c),
    });
    assert.equal(res.status, 409);
  }

  // F-02: invalid rallyGame control -> HTTP 422 guest_error (NOT 500!)
  const rallyS = new RunSession({
    runId: "f02-rally-badctrl",
    appId: "rally",
    appVersion: "1",
    buildSha256: "rally-1",
    seed: 7n,
    settings: {},
    guest: rallyGame,
  });
  rallyS.start({ paused: false });
  rallyS.tick({ interval: 16, mode: "play", now: rallyS.header.startedAt + 16 });
  rallyS.end({ nowMs: rallyS.header.startedAt + 32 });
  const badRallyFrames = structuredClone(rallyS.frames);
  badRallyFrames.splice(1, 0, {
    seq: 2,
    kind: "input",
    dtMs: 0,
    nowMs: rallyS.header.startedAt,
    seat: 1,
    offline: false,
    payload: { invalidField: 999 },
  });
  for (let i = 0; i < badRallyFrames.length; i++) badRallyFrames[i].seq = i + 1;
  await ok(api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(rallyS.header),
  }));
  await ok(api(mf, `/try/runs/${rallyS.runId}/frames`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: badRallyFrames }),
  }));
  const badVerify = await api(mf, `/try/runs/${rallyS.runId}/verify`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: "{}",
  });
  assert.equal(badVerify.status, 422);
  assert.equal((await badVerify.json()).status, "guest_error");

  // N6: Accept quality weight negotiation prefers application/json when q is higher
  const pubRally = { ...rallyS.header, runId: "n6-accept-public", consent: { privateArchive: true, publicGraph: true } };
  await ok(api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(pubRally),
  }));
  const n6 = await api(mf, `/try/runs/${pubRally.runId}`, {
    headers: { accept: "text/html;q=0.1, application/json;q=0.9" },
  });
  assert.equal(n6.status, 200);
  assert.match(n6.headers.get("content-type") || "", /application\/json/);

  // F8: raw < 1 MiB using "kind":"nextTick" expanding canonically > 1 MiB -> 413
  const f8Frames = [];
  let padSize = 1075;
  for (let i = 0; i < 900; i++) {
    f8Frames.push({
      seq: i + 1,
      kind: i === 0 ? "start" : "nextTick",
      dtMs: 0,
      seat: 0,
      offline: false,
      payload: i === 0 ? { paused: true } : { p: "x".repeat(padSize) },
    });
  }
  const f8Body = JSON.stringify({ frames: f8Frames });
  const rawBytes = new TextEncoder().encode(f8Body).length;
  assert.ok(rawBytes < 1024 * 1024, `expected raw < 1 MiB, got ${rawBytes}`);
  await ok(api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ ...baseHeader, runId: "f8-expand-413-run" }),
  }));
  const f8Res = await api(mf, "/try/runs/f8-expand-413-run/frames", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: f8Body,
  });
  assert.equal(f8Res.status, 413);
});

test("Oracle: Sec #4 / F-03 FIFO eviction at 200 runs removes evicted row from D1 runs_public and schedules R2 alarm", async () => {
  const db = new DatabaseSync(":memory:");
  const kv = new Map();
  let alarmAt = null;
  const sql = {
    exec(query, ...params) {
      const stmt = db.prepare(query);
      const bound = params.map((p) => (p instanceof ArrayBuffer ? new Uint8Array(p) : p));
      if (/^\s*(SELECT|PRAGMA)/i.test(query) || /\bRETURNING\b/i.test(query)) {
        const rows = stmt.all(...bound);
        return { toArray: () => rows };
      }
      stmt.run(...bound);
      return { toArray: () => [] };
    },
  };
  const state = {
    id: { toString: () => "do-fifo-test" },
    storage: {
      sql,
      async get(k) { return kv.get(k); },
      async put(k, v) { kv.set(k, v); },
      async getAlarm() { return alarmAt; },
      async setAlarm(t) { alarmAt = t; },
      async deleteAlarm() { alarmAt = null; },
      transactionSync(fn) {
        db.exec("BEGIN");
        try { const out = fn(); db.exec("COMMIT"); return out; }
        catch (err) { db.exec("ROLLBACK"); throw err; }
      },
    },
  };
  const r2 = new Map();
  const bucket = {
    async put(key, bytes) {
      const buf = new Uint8Array(bytes);
      r2.set(key, buf);
      const digest = sha256HexSync(buf);
      return { size: buf.byteLength, checksums: { sha256: Uint8Array.from(digest.match(/../g), (h) => parseInt(h, 16)).buffer } };
    },
    async get(key) {
      const buf = r2.get(key);
      if (!buf) return null;
      const digest = sha256HexSync(buf);
      return { body: buf, size: buf.byteLength, checksums: { sha256: Uint8Array.from(digest.match(/../g), (h) => parseInt(h, 16)).buffer }, async arrayBuffer() { return buf.slice().buffer; } };
    },
    async delete(key) { r2.delete(key); },
  };
  const d1 = new DatabaseSync(":memory:");
  const d1Wrap = {
    async batch(stmts) { for (const s of stmts) await s.run(); return []; },
    prepare(query) {
      return {
        bind(...args) {
          return {
            async run() { d1.prepare(query).run(...args); return { success: true }; },
            async all() { return { results: d1.prepare(query).all(...args) }; },
          };
        },
        async run() { d1.prepare(query).run(); return { success: true }; },
      };
    },
  };
  const owner = "u-" + "a".repeat(64);
  const env = {
    GRAPH: d1Wrap,
    GRAPH_BLOBS: bucket,
    STORE: {
      idFromName: () => state.id,
      get: () => ({
        fetch: (url, init) => serveRuns(state, env, new Request(url, init)),
      }),
    },
  };
  const actor = { id: owner, guest: false };
  const postRun = (path, body) =>
    routeRuns(
      new Request(origin + path, {
        method: "POST",
        headers: { origin, "content-type": "application/json", "x-id-viewer": owner },
        body: JSON.stringify(body),
      }),
      env,
      actor,
      () => true,
    );

  // Run 0: publicGraph + >4 KiB R2 batch
  const run0Id = "fifo-run-000";
  assert.equal((await postRun("/try/runs/start", {
    format: "id.run/v1", runId: run0Id, appId: "rally", appVersion: "1", buildSha256: "rally-1",
    modeRoot: "player", seed: "1", settings: {}, settingsHash: hashSettingsSync({}),
    startedAt: 1700000000000, participants: [{ seat: 1, playerId: owner }],
    offline: false, consent: { privateArchive: true, publicGraph: true },
  })).status, 200);
  assert.equal((await postRun(`/try/runs/${run0Id}/frames`, {
    frames: [
      { seq: 1, kind: "start", dtMs: 0, seat: 0, offline: false, payload: { paused: false, pad: "z".repeat(4500) } },
      { seq: 2, kind: "end", dtMs: 0, seat: 1, offline: false, payload: {} },
    ],
  })).status, 200);
  assert.equal(r2.size, 1);

  // Sweep clears the alarm while run0 is still live
  await sweepRuns(state, bucket, Date.now() + 120000);
  assert.equal(alarmAt, null);
  assert.equal(d1.prepare("SELECT count(*) n FROM runs_public WHERE run_id = ?").get(run0Id).n, 1);

  // Insert runs 1..199 (fills quota to 200 ended runs); simulate next rate-limit minute window every 100 runs
  for (let i = 1; i < 200; i++) {
    if (i % 100 === 0) db.prepare("DELETE FROM run_rates").run();
    const rid = `fifo-run-${String(i).padStart(3, "0")}`;
    assert.equal((await postRun("/try/runs/start", {
      format: "id.run/v1", runId: rid, appId: "rally", appVersion: "1", buildSha256: "rally-1",
      modeRoot: "player", seed: "1", settings: {}, settingsHash: hashSettingsSync({}),
      startedAt: 1700000000000 + i, participants: [{ seat: 1, playerId: owner }],
      offline: false, consent: { privateArchive: true, publicGraph: false },
    })).status, 200);
    assert.equal((await postRun(`/try/runs/${rid}/frames`, {
      frames: [
        { seq: 1, kind: "start", dtMs: 0, seat: 0, offline: false, payload: { paused: false } },
        { seq: 2, kind: "end", dtMs: 0, seat: 1, offline: false, payload: {} },
      ],
    })).status, 200);
  }

  // Run 200 triggers FIFO eviction of run 0 on op === "start"
  const evictStart = await postRun("/try/runs/start", {
    format: "id.run/v1", runId: "fifo-run-200", appId: "rally", appVersion: "1", buildSha256: "rally-1",
    modeRoot: "player", seed: "1", settings: {}, settingsHash: hashSettingsSync({}),
    startedAt: 1700000000200, participants: [{ seat: 1, playerId: owner }],
    offline: false, consent: { privateArchive: true, publicGraph: false },
  });
  assert.equal(evictStart.status, 200);
  assert.equal(d1.prepare("SELECT count(*) n FROM runs_public WHERE run_id = ?").get(run0Id).n, 0, "evicted run must be removed from D1 runs_public");
  assert.notEqual(alarmAt, null, "DO alarm must be scheduled when eviction retires R2 keys");
  await sweepRuns(state, bucket, Date.now() + 120000);
  assert.equal(r2.size, 0, "retired R2 object must be deleted on alarm sweep");
  assert.equal(alarmAt, null);
});

test("Oracle: Iteration 3 server hardening (R2-HIGH-1 STARTER 404/500 & rally buildSha256, R2-HIGH-2 clocks, R2-LOW-1 seats/consent, non-plain payload, qvalue, status)", async (t) => {
  const wasmBytes = buildSyntheticRocWasmBytes();
  const sha = await computeWasmSha256(wasmBytes);
  const mf = await launchWorker(t, wasmBytes);
  const alice = await signIn(mf);

  // R2-HIGH-1 (rally): forged 64-hex and "unpinned" MUST fail 422 build_mismatch
  for (const badSha of ["f".repeat(64), "unpinned"]) {
    const rid = `rally-badsha-${badSha === "unpinned" ? "unp" : "hex"}`;
    const sr = new RunSession({ runId: rid, appId: "rally", buildSha256: badSha, seed: 3n, guest: rallyGame });
    sr.start();
    sr.input({ direction: 1 });
    sr.tick({ interval: 16, mode: "play", now: sr.header.startedAt + 16 });
    sr.end();
    await ok(api(mf, "/try/runs/start", {
      method: "POST", headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
      body: JSON.stringify(sr.header),
    }));
    await ok(api(mf, `/try/runs/${rid}/frames`, {
      method: "POST", headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
      body: JSON.stringify({ frames: sr.frames }),
    }));
    const vRes = await api(mf, `/try/runs/${rid}/verify`, {
      method: "POST", headers: { origin, cookie: alice.cookie, "content-type": "application/json" }, body: "{}",
    });
    assert.equal(vRes.status, 422);
    assert.equal((await vRes.json()).status, "build_mismatch");
  }

  // R2-HIGH-1 (gardenModule when STARTER returns 404/500): NEVER return verified:true / trust:"verified"
  const compiledGarden = await WebAssembly.compile(wasmBytes);
  for (const errCode of [404, 500]) {
    const gBad = await WebWasmApp.instantiate(wasmBytes, 11n);
    const sg = new RunSession({ runId: `garden-unconf-${errCode}`, appId: "garden", buildSha256: "a".repeat(64), seed: 11n, checkpointStride: 1, guest: gBad });
    sg.start();
    sg.input("plant");
    sg.end();
    const forgedEnd = sg.exportBundle();
    forgedEnd.frames.at(-1).payload.app_result = { outcome: "won", score: 999999, metric: "pts" };
    const out = await verifyServerRun(
      forgedEnd,
      { STARTER: { fetch: async () => new Response("nope", { status: errCode }) } },
      { gardenModule: compiledGarden },
    );
    assert.equal(out.statusCode, 200);
    assert.equal(out.result.verified, false, `STARTER=${errCode} must fail closed`);
    assert.equal(out.result.trust, "self_reported");
    assert.equal(out.result.status, "unverified_build_hash");
    assert.equal(out.result.buildMatched, false);
    assert.equal(out.result.score, null);
    assert.equal(out.result.metric, null);

    const sgUnp = new RunSession({ runId: `garden-unp-${errCode}`, appId: "garden", buildSha256: "unpinned", seed: 11n, checkpointStride: 1, guest: await WebWasmApp.instantiate(wasmBytes, 11n) });
    sgUnp.start();
    sgUnp.end();
    const outUnp = await verifyServerRun(
      sgUnp.exportBundle(),
      { STARTER: { fetch: async () => new Response("nope", { status: errCode }) } },
      { gardenModule: compiledGarden },
    );
    assert.equal(outUnp.statusCode, 422);
    assert.equal(outUnp.result.status, "build_mismatch");
  }

  // R2-LOW-1 & consent.__proto__: duplicate seat, non-plain consent, consent.__proto__ -> 400
  const baseHdr = {
    format: "id.run/v1", runId: "r2-low-header-001", appId: "rally", appVersion: "1", buildSha256: "rally-1",
    modeRoot: "player", seed: "1", settings: {}, settingsHash: hashSettingsSync({}),
    startedAt: 1700000000000, participants: [{ seat: 1, playerId: alice.actor }], offline: false,
    consent: { privateArchive: true, publicGraph: false },
  };
  for (const badBody of [
    JSON.stringify({ ...baseHdr, runId: "dup-seat-001", participants: [{ seat: 1, playerId: "a" }, { seat: 1, playerId: "b" }] }),
    JSON.stringify({ ...baseHdr, runId: "bad-consent-001", consent: "yes" }),
    JSON.stringify(baseHdr).replace('"consent":{', '"consent":{"__proto__":{"polluted":true},').replace("r2-low-header-001", "proto-consent-001"),
  ]) {
    const r = await api(mf, "/try/runs/start", {
      method: "POST", headers: { origin, cookie: alice.cookie, "content-type": "application/json" }, body: badBody,
    });
    assert.equal(r.status, 400, `Expected 400 for ${badBody.slice(0, 120)}`);
  }

  // Non-plain payload rejected 400; R2-HIGH-2 mixed/omitted nowMs, string payload.now, startedAt mismatch rejected 400/409
  await ok(api(mf, "/try/runs/start", {
    method: "POST", headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(baseHdr),
  }));
  for (const badPayload of ["NOT_AN_OBJECT", [1, 2, 3], null]) {
    const r = await api(mf, `/try/runs/${baseHdr.runId}/frames`, {
      method: "POST", headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
      body: JSON.stringify({ frames: [{ seq: 1, kind: "start", dtMs: 0, nowMs: 1700000000000, seat: 0, offline: false, payload: badPayload }] }),
    });
    assert.equal(r.status, 400);
  }
  const badStartNow = await api(mf, `/try/runs/${baseHdr.runId}/frames`, {
    method: "POST", headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: [{ seq: 1, kind: "start", dtMs: 0, nowMs: 1700000000001, seat: 0, offline: false, payload: { paused: false } }] }),
  });
  assert.equal(badStartNow.status, 409);

  const mixedNow = await api(mf, `/try/runs/${baseHdr.runId}/frames`, {
    method: "POST", headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({
      frames: [
        { seq: 1, kind: "start", dtMs: 0, nowMs: 1700000000000, seat: 0, offline: false, payload: { paused: false } },
        { seq: 2, kind: "tick", mode: "play", dtMs: 99999, seat: 0, offline: false, payload: { interval: 16, now: 1700000099999 } },
      ],
    }),
  });
  assert.equal(mixedNow.status, 409);

  const strTickNow = await api(mf, `/try/runs/${baseHdr.runId}/frames`, {
    method: "POST", headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({
      frames: [
        { seq: 1, kind: "start", dtMs: 0, nowMs: 1700000000000, seat: 0, offline: false, payload: { paused: false } },
        { seq: 2, kind: "tick", mode: "play", dtMs: 16, nowMs: 1700000000016, seat: 0, offline: false, payload: { interval: 16, now: "1700000000016" } },
      ],
    }),
  });
  assert.equal(strTickNow.status, 400);

  // status consistency: next_tick-assisted rally run returns verified:false, status:"self_reported" (NOT "verified"!)
  const ntRun = new RunSession({ runId: "rally-status-nt", appId: "rally", buildSha256: "rally-1", seed: 5n, guest: rallyGame });
  ntRun.start({ paused: true });
  ntRun.nextTick({ interval: 16, now: ntRun.header.startedAt + 16 });
  ntRun.end({ nowMs: ntRun.header.startedAt + 32 });
  await ok(api(mf, "/try/runs/start", {
    method: "POST", headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(ntRun.header),
  }));
  await ok(api(mf, `/try/runs/${ntRun.runId}/frames`, {
    method: "POST", headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: ntRun.frames }),
  }));
  const ntVer = await (await ok(api(mf, `/try/runs/${ntRun.runId}/verify`, {
    method: "POST", headers: { origin, cookie: alice.cookie, "content-type": "application/json" }, body: "{}",
  }))).json();
  assert.equal(ntVer.verified, false);
  assert.equal(ntVer.trust, "self_reported");
  assert.equal(ntVer.status, "self_reported");
  assert.notEqual(ntVer.status, "verified");

  // RFC 9110 Accept q-weight: invalid 4-decimal q=0.1234 MUST NOT default to q=1
  const pubRun = { ...baseHdr, runId: "n6-qvalue-4dec", consent: { privateArchive: true, publicGraph: true } };
  await ok(api(mf, "/try/runs/start", {
    method: "POST", headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(pubRun),
  }));
  const qRes = await api(mf, `/try/runs/${pubRun.runId}`, {
    headers: { accept: "text/html;q=0.1234, application/json;q=0.5" },
  });
  assert.equal(qRes.status, 200);
  assert.match(qRes.headers.get("content-type") || "", /application\/json/);
});

test("Oracle: Iteration 4 server regressions (R3-HIGH-1/R3-BUG-2 direct verifyServerRun incomplete guard, verified rally export->reimport round-trip)", async (t) => {
  const wasmBytes = buildSyntheticRocWasmBytes();
  const mf = await launchWorker(t, wasmBytes);
  const alice = await signIn(mf);

  // R3-HIGH-1 / R3-BUG-2: direct verifyServerRun() MUST NOT promote unended fully-checkpointed runs to verified:true
  for (const isOffline of [false, true]) {
    const sUn = new RunSession({
      runId: isOffline ? "unended-off-direct" : "unended-on-direct",
      appId: "rally",
      buildSha256: "rally-1",
      seed: 13n,
      checkpointStride: 1,
      offline: isOffline,
      guest: rallyGame,
    });
    sUn.start();
    sUn.input({ direction: 1 });
    const out = await verifyServerRun(sUn.exportBundle(), {});
    assert.equal(out.statusCode, 200);
    assert.equal(out.result.ok, true);
    assert.equal(out.result.verified, false, "unended run must never verify:true");
    assert.equal(out.result.replayed, false);
    assert.equal(out.result.status, "incomplete");
    assert.equal(out.result.trust, isOffline ? "offline" : "self_reported");
    assert.notEqual(out.result.trust, "verified");
    assert.notEqual(out.result.status, "verified");
  }

  // Legitimate server-verified rally GET /try/runs/:id round-trips through exportRunJson/Pack/Html -> reimportRunBundle
  const sRally = new RunSession({
    runId: "rally-iter4-rt-001",
    appId: "rally",
    buildSha256: "rally-1",
    seed: 19n,
    settings: { hz: 60, mode: "practice" },
    consent: { privateArchive: true, publicGraph: true },
    guest: rallyGame,
  });
  sRally.start();
  sRally.input({ direction: 1 });
  sRally.tick({ interval: 16, mode: "play", now: sRally.header.startedAt + 16 });
  sRally.end({ nowMs: sRally.header.startedAt + 32 });
  await ok(api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(sRally.header),
  }));
  await ok(api(mf, `/try/runs/${sRally.runId}/frames`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: sRally.frames }),
  }));
  const vRally = await (await ok(api(mf, `/try/runs/${sRally.runId}/verify`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: "{}",
  }))).json();
  assert.equal(vRally.verified, true);
  assert.equal(vRally.trust, "verified");

  const fetched = await (await ok(api(mf, `/try/runs/${sRally.runId}`))).json();
  const reJson = reimportRunBundle(exportRunJson(fetched));
  assert.equal(reJson.bundle.summary.trust, "self_reported");
  assert.equal(reJson.bundle.summary.replayed, false);
  const rePack = reimportRunBundle(exportRunPack(fetched));
  assert.equal(rePack.bundle.summary.trust, "self_reported");
  const reHtml = reimportRunBundle(exportStandaloneReplayHtml(fetched));
  assert.equal(reHtml.bundle.summary.trust, "self_reported");
});

test("Oracle: Iteration 6 R5-CHAL2-VERIFY-RAW worker /try/runs/:id/frames rejects malformed __idRunRaw wrappers with 400", async (t) => {
  const wasmBytes = buildSyntheticRocWasmBytes();
  const mf = await launchWorker(t, wasmBytes);
  const alice = await signIn(mf);
  const s = new RunSession({
    runId: "raw-wrapper-400-001",
    appId: "rally",
    buildSha256: "rally-1",
    seed: 11n,
    startedAt: 1_700_000_000_000,
  });
  s.start({ nowMs: 1_700_000_000_000 });
  await ok(api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(s.header),
  }));
  await ok(api(mf, `/try/runs/${s.runId}/frames`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: s.frames }),
  }));
  for (const badPayload of [
    { __idRunRaw: "bogus", extra: 1 },
    { __idRunRaw: "value", value: 1, extra: 2 },
    { __idRunRaw: "string", text: 99 },
    { __idRunRaw: "object", value: [] },
    { __idRunRaw: "value", value: 1, actorType: null },
    { __idRunRaw: "string", text: "ok", aiMode: 7 },
  ]) {
    const res = await api(mf, `/try/runs/${s.runId}/frames`, {
      method: "POST",
      headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
      body: JSON.stringify({
        frames: [{
          seq: 2,
          kind: "input",
          dtMs: 10,
          nowMs: 1_700_000_000_010,
          seat: 1,
          offline: false,
          payload: badPayload,
        }],
      }),
    });
    assert.equal(res.status, 400, `Expected 400 for ${JSON.stringify(badPayload)}, got ${res.status}`);
    const body = await res.json();
    assert.match(body.error || "", /__idRunRaw/i);
  }
});

test("Oracle: omitted consent uses default sync and /frames auto-publishes eligible runs", async (t) => {
  const wasmBytes = buildSyntheticRocWasmBytes();
  const mf = await launchWorker(t, wasmBytes);
  const alice = await signIn(mf);
  const bob = await signIn(mf);

  // 1. Omitted consent on an eligible non-Pool app uses the default sync-on setting.
  const rallyId = "r5m1-auto-rally-001";
  const settings = { hz: 60, mode: "practice" };
  const s = new RunSession({
    runId: rallyId,
    appId: "rally",
    buildSha256: "rally-1",
    modeRoot: "super",
    seed: 21n,
    settings,
    guest: rallyGame,
  });
  s.start();
  s.input({ direction: 1 });
  s.tick({ interval: 16, mode: "play", now: s.header.startedAt + 16 });
  s.end({ nowMs: s.header.startedAt + 32 });
  const headerNoConsent = { ...s.header };
  delete headerNoConsent.consent;

  const startRes = await (await ok(api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(headerNoConsent),
  }))).json();
  assert.equal(startRes.ok, true);

  const endRes = await (await ok(api(mf, `/try/runs/${rallyId}/frames`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: s.frames }),
  }))).json();
  assert.equal(endRes.ok, true);
  assert.equal(endRes.runId, rallyId);
  assert.equal(endRes.ended, true);
  assert.equal(endRes.verified, true);
  assert.equal(endRes.syncState, "synced");
  assert.equal(endRes.run.trust, "verified");
  assert.equal(endRes.run.replayed, true);
  assert.ok(endRes.graphActionId, "default sync should publish an app.run.v1 graph action");

  const anonGet = await ok(api(mf, `/try/runs/${rallyId}`));
  const anonBundle = await anonGet.json();
  assert.equal(anonBundle.header.consent.publicGraph, true);
  assert.equal(anonBundle.summary.trust, "verified");

  const syncOffId = "r5m1-sync-off-001";
  await ok(api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ ...headerNoConsent, runId: syncOffId, consent: { privateArchive: false } }),
  }));
  const syncOff = await (await ok(api(mf, `/try/runs/${syncOffId}`, { headers: { cookie: alice.cookie } }))).json();
  assert.equal(syncOff.header.consent.privateArchive, false);
  assert.equal(syncOff.header.consent.publicGraph, false, "disabling sync must also disable publication");

  const pubList = await (await ok(api(mf, "/try/runs?appId=rally"))).json();
  assert.ok(pubList.items.some((r) => r.runId === rallyId && r.trust === "verified"));

  const actions = await (await ok(api(mf, `/try/graph/api?actionsFor=${encodeURIComponent(subjectOf("id:app/rally"))}&verb=app.run.v1`))).json();
  assert.ok(actions.items.some((r) => r.id === endRes.graphActionId), "default sync should publish app.run.v1");

  // Calling /verify afterwards is idempotent
  const vAgain = await (await ok(api(mf, `/try/runs/${rallyId}/verify`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: "{}",
  }))).json();
  assert.equal(vAgain.ok, true);
  assert.equal(vAgain.verified, true);
  assert.equal(vAgain.trust, "verified");
  assert.equal(vAgain.syncState, "synced");
  assert.equal(vAgain.runId, rallyId);

  // 2. Omitted consent on Pool aliases still forces publicGraph=false (hard exclusion)
  for (const poolApp of ["pool", "super-backroom-pool", "backroom-pool"]) {
    const pid = `r5m1-pool-${poolApp.replace(/[^a-z0-9]/g, "")}-01`;
    const pStart = await (await ok(api(mf, "/try/runs/start", {
      method: "POST",
      headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
      body: JSON.stringify({
        format: "id.run/v1",
        runId: pid,
        appId: poolApp,
        appVersion: "1",
        buildSha256: "pool-1",
        modeRoot: "super",
        seed: "1",
        settings: {},
        settingsHash: hashSettingsSync({}),
        startedAt: 1_700_000_000_000,
        participants: [{ seat: 1, playerId: alice.actor }],
        offline: false,
      }),
    }))).json();
    assert.deepEqual(pStart.leaderboard, { disabled: true, reason: "pool_has_no_score" });
    const pEnd = await (await ok(api(mf, `/try/runs/${pid}/frames`, {
      method: "POST",
      headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
      body: JSON.stringify({
        frames: [
          { seq: 1, kind: "start", dtMs: 0, seat: 0, offline: false, payload: { paused: false } },
          { seq: 2, kind: "end", dtMs: 0, seat: 1, offline: false, payload: { app_result: { score: 999 } } },
        ],
      }),
    }))).json();
    assert.equal(pEnd.syncState, "synced");
    assert.deepEqual(pEnd.leaderboard, { disabled: true, reason: "pool_has_no_score" });
    const pOwner = await (await ok(api(mf, `/try/runs/${pid}`, { headers: { cookie: alice.cookie } }))).json();
    assert.equal(pOwner.header.consent.publicGraph, false);
    assert.equal((await api(mf, `/try/runs/${pid}`)).status, 404);
  }

  // 3. Explicit consent.publicGraph=false still keeps runs private (404 to anon/other)
  const privId = "r5m1-explicit-priv-001";
  const sPriv = new RunSession({
    runId: privId,
    appId: "rally",
    buildSha256: "rally-1",
    seed: 22n,
    settings,
    consent: { privateArchive: true, publicGraph: false },
    guest: rallyGame,
  });
  sPriv.start();
  sPriv.input({ direction: -1 });
  sPriv.tick({ interval: 16, mode: "play", now: sPriv.header.startedAt + 16 });
  sPriv.end({ nowMs: sPriv.header.startedAt + 32 });
  await ok(api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(sPriv.header),
  }));
  const privEnd = await (await ok(api(mf, `/try/runs/${privId}/frames`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: sPriv.frames }),
  }))).json();
  assert.equal(privEnd.ok, true);
  assert.equal(privEnd.verified, true);
  assert.equal(privEnd.syncState, "synced");
  assert.equal((await api(mf, `/try/runs/${privId}`)).status, 404);
  assert.equal((await api(mf, `/try/runs/${privId}`, { headers: { cookie: bob.cookie } })).status, 404);

  // 4. Tampered stateHash still gets HTTP 200 on /frames (replay retained), while /verify still returns 422
  const tamperId = "r5m1-tamper-rally-001";
  const sTamper = new RunSession({
    runId: tamperId,
    appId: "rally",
    buildSha256: "rally-1",
    seed: 23n,
    settings,
    guest: rallyGame,
  });
  sTamper.start();
  sTamper.input({ direction: 1 });
  sTamper.tick({ interval: 16, mode: "play", now: sTamper.header.startedAt + 16 });
  sTamper.end({ nowMs: sTamper.header.startedAt + 32 });
  const badFrames = structuredClone(sTamper.frames);
  badFrames.at(-1).stateHash = "a".repeat(64);
  const tamperHeader = { ...sTamper.header };
  delete tamperHeader.consent;
  await ok(api(mf, "/try/runs/start", {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify(tamperHeader),
  }));
  const tamperEnd = await (await ok(api(mf, `/try/runs/${tamperId}/frames`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: JSON.stringify({ frames: badFrames }),
  }))).json();
  assert.equal(tamperEnd.ok, true);
  assert.equal(tamperEnd.verified, false);
  assert.equal(tamperEnd.verificationStatus, "diverged");
  assert.equal(tamperEnd.syncState, "synced");
  assert.equal(tamperEnd.ended, true);
  // Owner replay frames are retained
  const retained = await (await ok(api(mf, `/try/runs/${tamperId}`, { headers: { cookie: alice.cookie } }))).json();
  assert.equal(retained.frames.length, badFrames.length);
  // Non-scoreGame public tampered run is synced to D1 as status='ended' (not stuck at 'active') with replayed=false
  const pubAfterTamper = await (await ok(api(mf, "/try/runs?appId=rally"))).json();
  const tamperRow = pubAfterTamper.items.find((r) => r.runId === tamperId);
  assert.ok(tamperRow, "tampered rally public run should be synced in runs_public");
  assert.equal(tamperRow.status, "ended");
  assert.equal(tamperRow.replayed, false);
  assert.equal(tamperRow.frameCount, badFrames.length);
  // Manual /verify still rejects 422 with exact divergence message
  const vTamper = await api(mf, `/try/runs/${tamperId}/verify`, {
    method: "POST",
    headers: { origin, cookie: alice.cookie, "content-type": "application/json" },
    body: "{}",
  });
  assert.equal(vTamper.status, 422);
  assert.match((await vTamper.json()).error, /^State diverged at update \d+/);
});

test("Oracle: R5-M1 queryRunsPublicRank uses covering indexes with no TEMP B-TREE and computes exact rank/totalPlayers", async (t) => {
  const db = new DatabaseSync(":memory:");
  t.after(() => db.close());
  for (const stmt of runsPublicSchemaSql) db.exec(stmt);

  const insert = db.prepare(`
    INSERT INTO runs_public(
      run_id, owner, app_id, app_version, build_sha256, mode_root, world_id, cabinet_id, instance_id,
      seed, settings_hash, started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
      offline, next_tick_assisted, settings_changed, restarted, trust, replayed, score, metric,
      final_state_hash, graph_action_id, header_json, updated_at
    ) VALUES(?,?,?,?,?,?,NULL,NULL,NULL,'0',?,1000,2000,'ended',2,100,1,1,0,0,0,0,'verified',1,?,'points',NULL,NULL,'{}',?)
  `);
  const cohortA = "a".repeat(64);
  const cohortB = "b".repeat(64);
  db.exec("BEGIN");
  for (let i = 1; i <= 150; i++) {
    // Score 1000..1500 (step 10) for i=1..150, with a deliberate tie at i=149 & i=150
    const score = i === 149 ? 1500 : i === 150 ? 1500 : i * 10;
    insert.run(`r-a-${i}`, `u-${String(i).padStart(64, "0")}`, "bricks", "1", "c".repeat(64), "player", cohortA, score, 2000 + i);
  }
  for (let i = 1; i <= 10; i++) {
    insert.run(`r-b-${i}`, `u-${String(i).padStart(64, "0")}`, "bricks", "1", "c".repeat(64), "player", cohortB, 5000 + i, 3000 + i);
  }
  db.exec("COMMIT");

  const plans = [];
  const d1 = {
    prepare(sql) {
      const make = (args) => ({
        async first() {
          plans.push(...db.prepare("EXPLAIN QUERY PLAN " + sql).all(...args).map((r) => r.detail));
          return db.prepare(sql).get(...args);
        },
        async all() {
          plans.push(...db.prepare("EXPLAIN QUERY PLAN " + sql).all(...args).map((r) => r.detail));
          return { results: db.prepare(sql).all(...args) };
        },
      });
      return { ...make([]), bind: (...args) => make(args) };
    },
  };

  // Specific cohort rank (150 rows in cohortA, lowest score 10 -> #150, tie at 1500 -> #1)
  const bottomA = await queryRunsPublicRank(d1, { appId: "bricks", settingsHash: cohortA, score: 10 });
  assert.deepEqual(bottomA, { rank: 150, totalPlayers: 150 });
  const topTieA = await queryRunsPublicRank(d1, { appId: "bricks", settingsHash: cohortA, score: 1500 });
  assert.deepEqual(topTieA, { rank: 1, totalPlayers: 150 });

  // All cohorts (150 + 10 = 160 rows; cohortB has 10 rows > 1500 so cohortA top score 1500 is #11)
  const allRank = await queryRunsPublicRank(d1, { appId: "bricks", settingsHash: "all", score: 1500 });
  assert.deepEqual(allRank, { rank: 11, totalPlayers: 160 });

  // Empty board / unknown cohort / invalid scores / default & null settingsHash
  assert.deepEqual(await queryRunsPublicRank(d1, { appId: "nonexistent-app", score: 100 }), { rank: null, totalPlayers: 0 });
  assert.deepEqual(await queryRunsPublicRank(d1, { appId: "bricks", settingsHash: "f".repeat(64), score: 100 }), { rank: null, totalPlayers: 0 });
  assert.deepEqual(await queryRunsPublicRank(d1, { appId: "bricks", settingsHash: null, score: 0 }), { rank: 161, totalPlayers: 160 });
  assert.deepEqual(await queryRunsPublicRank(d1, { appId: "bricks", settingsHash: "default", score: 1500 }), { rank: 11, totalPlayers: 160 });
  assert.deepEqual(await queryRunsPublicRank(d1, { appId: "bricks", settingsHash: cohortA, score: Number.NaN }), { rank: null, totalPlayers: 150 });
  assert.deepEqual(await queryRunsPublicRank(d1, { appId: "bricks", settingsHash: cohortA, score: Number.POSITIVE_INFINITY }), { rank: null, totalPlayers: 150 });
  assert.deepEqual(await queryRunsPublicRank(d1, { appId: "bricks", settingsHash: cohortA, score: null }), { rank: null, totalPlayers: 150 });

  // Pool exclusion
  assert.deepEqual(await queryRunsPublicRank(d1, { appId: "super-backroom-pool", score: 10 }), { rank: null, totalPlayers: 0 });
  assert.deepEqual(await queryRunsPublicRank(null, { appId: "bricks", score: 10 }), { rank: null, totalPlayers: 0 });

  // Every query plan uses COVERING INDEX with zero TEMP B-TREE
  assert.ok(plans.length >= 6, `expected >= 6 query plans, got ${plans.length}`);
  assert.ok(plans.every((p) => p.includes("COVERING INDEX")), `expected COVERING INDEX in all plans: ${JSON.stringify(plans)}`);
  assert.ok(plans.every((p) => !p.includes("TEMP B-TREE")), `unexpected TEMP B-TREE in plans: ${JSON.stringify(plans)}`);
});

test("Oracle: R5-M1 POST /try/runs/{id}/verify returns numeric rank, totalPlayers, and syncState=synced for scored run", async (t) => {
  const { generateKeyPairSync, sign, verify } = await import("node:crypto");
  const { canonicalRunJson } = await import("../../id/examples/roc-web-wasm/web/live-session.mjs");
  const terminal = {
    score: 30, lives: 0, bricks_left: 37,
    app_result: { app_id: "bricks", outcome: "finished", players: ["player"], result_kind: "score", score: 30 },
  };
  const bytes = buildSyntheticRocWasmBytes(terminal);
  const buildSha256 = sha256HexSync(bytes);
  const release = {
    module: new WebAssembly.Module(bytes),
    buildSha256,
    validatorSha256: buildSha256,
    revision: "1".repeat(40),
    abi: "id.roc-web-wasm/v1",
  };
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const msg = (s) => Buffer.from("id.run.receipt/v1\n" + s);

  const doDb = new DatabaseSync(":memory:");
  const d1 = new DatabaseSync(":memory:");
  t.after(() => { doDb.close(); d1.close(); });
  for (const stmt of runsPublicSchemaSql) d1.exec(stmt);

  // Seed 149 higher scored runs in the same settings cohort so viewer's score=30 ranks #150
  const seedSettings = { appVersion: "1" };
  const seedSettingsHash = hashSettingsSync(seedSettings);
  const ins = d1.prepare(`
    INSERT INTO runs_public(
      run_id, owner, app_id, app_version, build_sha256, mode_root, world_id, cabinet_id, instance_id,
      seed, settings_hash, started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
      offline, next_tick_assisted, settings_changed, restarted, trust, replayed, score, metric,
      final_state_hash, graph_action_id, header_json, updated_at
    ) VALUES(?,?,?,?,?,?,NULL,NULL,NULL,'0',?,1000,2000,'ended',2,100,1,1,0,0,0,0,'verified',1,?,'points',NULL,NULL,?,?)
  `);
  const board = { issuer:origin, revision:release.revision, abi:release.abi, validatorSha256:buildSha256,
    gameMode:"solo", scoringPolicy:"bricks-classic-v1" };
  const seedRank = (i, build, receipt) => ins.run(`seed-hi-${i}`, `u-${String(i).padStart(64, "0")}`,
    "bricks", "1", build, "player", seedSettingsHash, 40 + 10*(i % 37),
    JSON.stringify({ scoreProof:{receipt} }), 2000+i);
  for (let i = 1; i <= 149; i++) seedRank(i, buildSha256, board);
  // Incompatible higher scores must not change the rank or denominator.
  seedRank(150, buildSha256, undefined);
  seedRank(151, buildSha256, {...board, scoringPolicy:"bricks-combo-v2"});
  seedRank(152, buildSha256, {...board, validatorSha256:"a".repeat(64)});
  seedRank(153, "b".repeat(64), board);

  const sql = {
    exec(query, ...params) {
      const stmt = doDb.prepare(query);
      const bound = params.map((p) => (p instanceof ArrayBuffer ? new Uint8Array(p) : p));
      if (/^\s*(SELECT|PRAGMA)/i.test(query) || /\bRETURNING\b/i.test(query)) {
        return { toArray: () => stmt.all(...bound) };
      }
      stmt.run(...bound);
      return { toArray: () => [] };
    },
  };
  const state = {
    id: { toString: () => "do-rank-test" },
    storage: {
      sql,
      async get() { return undefined; },
      async put() {},
      async getAlarm() { return null; },
      async setAlarm() {},
      async deleteAlarm() {},
      transactionSync(fn) {
        doDb.exec("BEGIN");
        try { const out = fn(); doDb.exec("COMMIT"); return out; }
        catch (err) { doDb.exec("ROLLBACK"); throw err; }
      },
    },
  };
  const owner = "u-" + "f".repeat(64);
  const env = {
    RUN_VALIDATORS: { bricks: release },
    RUN_ISSUER: origin,
    async signRunReceipt(text) {
      return { algorithm: "Ed25519", keyId: "e".repeat(64), signature: sign(null, msg(text), privateKey).toString("hex") };
    },
    async verifyRunReceipt(text, sig) {
      return verify(null, msg(text), publicKey, Buffer.from(sig.signature, "hex"));
    },
    async publishRunEvidence(object) {
      return { id: sha256HexSync(canonicalRunJson(object)) };
    },
    GRAPH: {
      async batch(stmts) { for (const st of stmts) await st.run(); },
      prepare(query) {
        const make = (args) => ({
          async run() { return d1.prepare(query).run(...args); },
          async all() { return { results: d1.prepare(query).all(...args) }; },
          async first() { return d1.prepare(query).get(...args); },
        });
        return { ...make([]), bind: (...args) => make(args) };
      },
    },
    STORE: {
      idFromName: () => state.id,
      get: () => ({ fetch: (url, init) => serveRuns(state, env, new Request(url, init)) }),
    },
  };
  const post = (p, body) =>
    routeRuns(
      new Request(origin + "/try/runs/" + p, {
        method: "POST",
        headers: { origin, "content-type": "application/json" },
        body: JSON.stringify(body),
      }),
      env,
      { id: owner, guest: false },
    );

  const session = new RunSession({
    runId: "r5m1-scored-rank-150",
    appId: "bricks",
    appVersion: "1",
    seed: 1n,
    settings: seedSettings,
    buildSha256,
    modeRoot: "player",
    startedAt: 1000,
    participants: [{ seat: 1, playerId: "local" }],
    guest: await WebWasmApp.fromModule(release.module, 1n, { buildSha256 }),
  });
  session.start();
  session.input("d", { nowMs: 2000 });
  session.input("a", { nowMs: 3000 });
  session.end({ nowMs: 3200 });
  const { header, frames } = session.exportBundle();
  delete header.consent;
  delete frames.at(-1).payload.app_result;

  await ok(post("start", header));
  const endRes = await (await ok(post("r5m1-scored-rank-150/frames", { frames }))).json();
  assert.equal(endRes.ok, true);
  assert.equal(endRes.verified, true);
  assert.equal(endRes.score, 30);
  assert.equal(endRes.rank, 150);
  assert.equal(endRes.totalPlayers, 150);
  assert.equal(endRes.syncState, "synced");

  const verRes = await (await ok(post("r5m1-scored-rank-150/verify", {}))).json();
  assert.equal(verRes.ok, true);
  assert.equal(verRes.verified, true);
  assert.equal(verRes.score, 30);
  assert.equal(verRes.rank, 150);
  assert.equal(verRes.totalPlayers, 150);
  assert.equal(verRes.syncState, "synced");
});

test("Oracle: R5-M1 Iteration 2 hardening (consent validation, tampered bricks/rally D1, runs-verify rate limit, proof_json graphActionId, issuer_unavailable, D1 outage pending)", async (t) => {
  const { generateKeyPairSync, sign, verify } = await import("node:crypto");
  const { canonicalRunJson } = await import("../../id/examples/roc-web-wasm/web/live-session.mjs");
  const terminal = {
    score: 30, lives: 0, bricks_left: 37,
    app_result: { app_id: "bricks", outcome: "finished", players: ["player"], result_kind: "score", score: 30 },
  };
  const bytes = buildSyntheticRocWasmBytes(terminal);
  const buildSha256 = sha256HexSync(bytes);
  const release = {
    module: new WebAssembly.Module(bytes),
    buildSha256,
    validatorSha256: buildSha256,
    revision: "2".repeat(40),
    abi: "id.roc-web-wasm/v1",
  };
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const msg = (s) => Buffer.from("id.run.receipt/v1\n" + s);

  const doDb = new DatabaseSync(":memory:");
  const d1 = new DatabaseSync(":memory:");
  t.after(() => { doDb.close(); d1.close(); });
  for (const stmt of runsPublicSchemaSql) d1.exec(stmt);

  const sql = {
    exec(query, ...params) {
      const stmt = doDb.prepare(query);
      const bound = params.map((p) => (p instanceof ArrayBuffer ? new Uint8Array(p) : p));
      if (/^\s*(SELECT|PRAGMA)/i.test(query) || /\bRETURNING\b/i.test(query)) {
        return { toArray: () => stmt.all(...bound) };
      }
      stmt.run(...bound);
      return { toArray: () => [] };
    },
  };
  const state = {
    id: { toString: () => "do-iter2-test" },
    storage: {
      sql,
      async get() { return undefined; },
      async put() {},
      async getAlarm() { return null; },
      async setAlarm() {},
      async deleteAlarm() {},
      transactionSync(fn) {
        doDb.exec("BEGIN");
        try { const out = fn(); doDb.exec("COMMIT"); return out; }
        catch (err) { doDb.exec("ROLLBACK"); throw err; }
      },
    },
  };
  const owner = "u-" + "e".repeat(64);
  let failD1Writes = false;
  let issuerEnabled = true;
  const verifyRateCounts = new Map();
  const admit = (key, limit) => {
    if (key.startsWith("runs-verify:")) {
      const next = (verifyRateCounts.get(key) ?? 0) + 1;
      verifyRateCounts.set(key, next);
      return next <= limit;
    }
    return true;
  };
  const env = {
    RUN_VALIDATORS: { bricks: release },
    get RUN_ISSUER() { return issuerEnabled ? origin : undefined; },
    async signRunReceipt(text) {
      return { algorithm: "Ed25519", keyId: "d".repeat(64), signature: sign(null, msg(text), privateKey).toString("hex") };
    },
    async verifyRunReceipt(text, sig) {
      return verify(null, msg(text), publicKey, Buffer.from(sig.signature, "hex"));
    },
    async publishRunEvidence(object) {
      return { id: sha256HexSync(canonicalRunJson(object)) };
    },
    GRAPH: {
      async batch(stmts) { for (const st of stmts) await st.run(); },
      prepare(query) {
        const make = (args) => ({
          async run() {
            if (failD1Writes && /INSERT\s+INTO\s+runs_public/i.test(query)) {
              throw new Error("Simulated D1 outage");
            }
            return d1.prepare(query).run(...args);
          },
          async all() { return { results: d1.prepare(query).all(...args) }; },
          async first() { return d1.prepare(query).get(...args); },
        });
        return { ...make([]), bind: (...args) => make(args) };
      },
    },
    STORE: {
      idFromName: () => state.id,
      get: () => ({ fetch: (url, init) => serveRuns(state, env, new Request(url, init)) }),
    },
  };
  const post = (p, body) =>
    routeRuns(
      new Request(origin + "/try/runs/" + p, {
        method: "POST",
        headers: { origin, "content-type": "application/json" },
        body: JSON.stringify(body),
      }),
      env,
      { id: owner, guest: false },
      admit,
    );
  const get = (p) =>
    routeRuns(
      new Request(origin + "/try/runs/" + p, { method: "GET" }),
      env,
      { id: owner, guest: false },
    );
  const makeBricksRun = async (runId) => {
    const s = new RunSession({
      runId,
      appId: "bricks",
      appVersion: "1",
      seed: 2n,
      settings: { appVersion: "1" },
      buildSha256,
      modeRoot: "player",
      startedAt: 1000,
      participants: [{ seat: 1, playerId: "local" }],
      guest: await WebWasmApp.fromModule(release.module, 2n, { buildSha256 }),
    });
    s.start();
    s.input("d", { nowMs: 2000 });
    s.end({ nowMs: 2500 });
    const bundle = s.exportBundle();
    delete bundle.header.consent;
    delete bundle.frames.at(-1).payload.app_result;
    return bundle;
  };
  const makeRallyRun = (runId, { tamper = false } = {}) => {
    const s = new RunSession({
      runId,
      appId: "rally",
      buildSha256: "rally-1",
      seed: 31n,
      settings: { hz: 60 },
      guest: rallyGame,
    });
    s.start();
    s.input({ direction: 1 });
    s.tick({ interval: 16, mode: "play", now: s.header.startedAt + 16 });
    s.end({ nowMs: s.header.startedAt + 32 });
    const frames = structuredClone(s.frames);
    if (tamper) frames.at(-1).stateHash = "b".repeat(64);
    const header = { ...s.header };
    delete header.consent;
    return { header, frames };
  };

  // 1. Non-boolean consent.publicGraph / consent.privateArchive rejected with HTTP 400
  const baseRally = makeRallyRun("iter2-consent-base-01");
  for (const field of ["publicGraph", "privateArchive"]) {
    for (const [idx, badVal] of [0, null, "false", ""].entries()) {
      const badRes = await post("start", {
        ...baseRally.header,
        runId: `iter2-bad-${field}-${idx}`,
        consent: { [field]: badVal },
      });
      assert.equal(badRes.status, 400, `expected 400 for consent.${field}=${JSON.stringify(badVal)}`);
    }
  }

  // 2. Tampered bricks (scoreGame) run: /frames HTTP 200, keeps replay, excluded from runs_public, /verify 422
  const badBricks = await makeBricksRun("iter2-tamper-bricks-01");
  badBricks.frames.at(-1).stateHash = "c".repeat(64);
  await ok(post("start", badBricks.header));
  const bEnd = await (await ok(post("iter2-tamper-bricks-01/frames", { frames: badBricks.frames }))).json();
  assert.equal(bEnd.ok, true);
  assert.equal(bEnd.ended, true);
  assert.equal(bEnd.verified, false);
  assert.equal(bEnd.verificationStatus, "divergent");
  const bOwned = await (await ok(get("iter2-tamper-bricks-01"))).json();
  assert.equal(bOwned.frames.length, badBricks.frames.length);
  assert.equal(
    d1.prepare("SELECT COUNT(*) AS n FROM runs_public WHERE run_id = ?").get("iter2-tamper-bricks-01").n,
    0,
  );
  const bVer = await post("iter2-tamper-bricks-01/verify", {});
  assert.equal(bVer.status, 422);

  // 3. HTTP 200 + verified:false emits verificationStatus='issuer_unavailable' on /frames
  issuerEnabled = false;
  const noIssuerBricks = await makeBricksRun("iter2-no-issuer-01");
  await ok(post("start", noIssuerBricks.header));
  const niEnd = await (await ok(post("iter2-no-issuer-01/frames", { frames: noIssuerBricks.frames }))).json();
  assert.equal(niEnd.ok, true);
  assert.equal(niEnd.verified, false);
  assert.equal(niEnd.verificationStatus, "issuer_unavailable");
  issuerEnabled = true;

  // 4. D1 outage after DO mark_verified keeps verified:true and returns syncState:'pending'
  failD1Writes = true;
  const d1OutageBricks = await makeBricksRun("iter2-d1-outage-01");
  await ok(post("start", d1OutageBricks.header));
  const outEnd = await (await ok(post("iter2-d1-outage-01/frames", { frames: d1OutageBricks.frames }))).json();
  assert.equal(outEnd.ok, true);
  assert.equal(outEnd.verified, true);
  assert.equal(outEnd.score, 30);
  assert.equal(outEnd.rank, null);
  assert.equal(outEnd.totalPlayers, null);
  assert.equal(outEnd.syncState, "pending");
  failD1Writes = false;

  // 5. Idempotent proof_json fast path returns top-level graphActionId when present
  doDb.prepare("UPDATE run_heads SET graph_action_id = ? WHERE run_id = ?").run("act-iter2-001", "iter2-d1-outage-01");
  const idemVer = await (await ok(post("iter2-d1-outage-01/verify", {}))).json();
  assert.equal(idemVer.ok, true);
  assert.equal(idemVer.verified, true);
  assert.equal(idemVer.graphActionId, "act-iter2-001");
  assert.equal(idemVer.syncState, "synced");

  // 6. Tampered rally run updates D1 runs_public to status='ended', replayed=0
  const badRally = makeRallyRun("iter2-tamper-rally-01", { tamper: true });
  await ok(post("start", badRally.header));
  const rEnd = await (await ok(post("iter2-tamper-rally-01/frames", { frames: badRally.frames }))).json();
  assert.equal(rEnd.ok, true);
  assert.equal(rEnd.verified, false);
  assert.equal(rEnd.verificationStatus, "diverged");
  const rRow = d1.prepare("SELECT status, replayed, frame_count FROM runs_public WHERE run_id = ?").get("iter2-tamper-rally-01");
  assert.equal(rRow.status, "ended");
  assert.equal(rRow.replayed, 0);
  assert.equal(rRow.frame_count, badRally.frames.length);

  // 7. Inline auto-verify enforces runs-verify:<viewer> rate limit (30/min) while still syncing rally to D1
  verifyRateCounts.set("runs-verify:" + owner, 30);
  const rlRally = makeRallyRun("iter2-ratelimit-rally-31");
  await ok(post("start", rlRally.header));
  const rlEnd = await (await ok(post("iter2-ratelimit-rally-31/frames", { frames: rlRally.frames }))).json();
  assert.equal(rlEnd.ok, true);
  assert.equal(rlEnd.ended, true);
  assert.equal(rlEnd.verified, false);
  assert.equal(rlEnd.verificationStatus, "rate_limited");
  assert.equal(rlEnd.score, null);
  assert.equal(rlEnd.rank, null);
  assert.equal(rlEnd.totalPlayers, null);
  assert.equal(rlEnd.syncState, "synced");
  const rlRow = d1.prepare("SELECT status, replayed, frame_count FROM runs_public WHERE run_id = ?").get("iter2-ratelimit-rally-31");
  assert.equal(rlRow.status, "ended");
  assert.equal(rlRow.replayed, 0);
  assert.equal(rlRow.frame_count, rlRally.frames.length);
});

test("Oracle: R5-M1 Iteration 3 regression (forged app_result scores stripped on non-scoreGame runs, GRAPH_BLOBS throw safe, D1 outage pending on /start and non-final/dup-final /frames, scoreGame rate limit pending)", async (t) => {
  const { generateKeyPairSync, sign, verify } = await import("node:crypto");
  const { canonicalRunJson } = await import("../../id/examples/roc-web-wasm/web/live-session.mjs");
  const terminal = {
    score: 30, lives: 0, bricks_left: 37,
    app_result: { app_id: "bricks", outcome: "finished", players: ["player"], result_kind: "score", score: 30 },
  };
  const bytes = buildSyntheticRocWasmBytes(terminal);
  const buildSha256 = sha256HexSync(bytes);
  const release = {
    module: new WebAssembly.Module(bytes),
    buildSha256,
    validatorSha256: buildSha256,
    revision: "3".repeat(40),
    abi: "id.roc-web-wasm/v1",
  };
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const msg = (s) => Buffer.from("id.run.receipt/v1\n" + s);

  const doDb = new DatabaseSync(":memory:");
  const d1 = new DatabaseSync(":memory:");
  t.after(() => { doDb.close(); d1.close(); });
  for (const stmt of runsPublicSchemaSql) d1.exec(stmt);

  const sql = {
    exec(query, ...params) {
      const stmt = doDb.prepare(query);
      const bound = params.map((p) => (p instanceof ArrayBuffer ? new Uint8Array(p) : p));
      if (/^\s*(SELECT|PRAGMA)/i.test(query) || /\bRETURNING\b/i.test(query)) {
        return { toArray: () => stmt.all(...bound) };
      }
      stmt.run(...bound);
      return { toArray: () => [] };
    },
  };
  const state = {
    id: { toString: () => "do-iter3-test" },
    storage: {
      sql,
      async get() { return undefined; },
      async put() {},
      async getAlarm() { return null; },
      async setAlarm() {},
      async deleteAlarm() {},
      transactionSync(fn) {
        doDb.exec("BEGIN");
        try { const out = fn(); doDb.exec("COMMIT"); return out; }
        catch (err) { doDb.exec("ROLLBACK"); throw err; }
      },
    },
  };
  const owner = "u-" + "d".repeat(64);
  let failD1Writes = false;
  let issuerEnabled = true;
  let throwGraphBlobs = false;
  let graphBlobThrowCount = 0;
  const verifyRateCounts = new Map();
  const admit = (key, limit) => {
    if (key.startsWith("runs-verify:")) {
      const next = (verifyRateCounts.get(key) ?? 0) + 1;
      verifyRateCounts.set(key, next);
      return next <= limit;
    }
    return true;
  };
  const doEnv = {
    RUN_VALIDATORS: { bricks: release },
    RUN_ISSUER: origin,
    GRAPH_BLOBS: null,
  };
  const env = {
    RUN_VALIDATORS: { bricks: release },
    get RUN_ISSUER() { return issuerEnabled ? origin : undefined; },
    get GRAPH_BLOBS() {
      if (throwGraphBlobs) {
        graphBlobThrowCount++;
        throw new Error("Simulated GRAPH_BLOBS failure");
      }
      return null;
    },
    async signRunReceipt(text) {
      return { algorithm: "Ed25519", keyId: "c".repeat(64), signature: sign(null, msg(text), privateKey).toString("hex") };
    },
    async verifyRunReceipt(text, sig) {
      return verify(null, msg(text), publicKey, Buffer.from(sig.signature, "hex"));
    },
    async publishRunEvidence(object) {
      return { id: sha256HexSync(canonicalRunJson(object)) };
    },
    GRAPH: {
      async batch(stmts) { for (const st of stmts) await st.run(); },
      prepare(query) {
        const make = (args) => ({
          async run() {
            if (failD1Writes && /INSERT\s+INTO\s+runs_public/i.test(query)) {
              throw new Error("Simulated D1 outage");
            }
            const res = d1.prepare(query).run(...args);
            return { ...res, meta: { changes: res.changes } };
          },
          async all() { return { results: d1.prepare(query).all(...args) }; },
          async first() { return d1.prepare(query).get(...args); },
        });
        return { ...make([]), bind: (...args) => make(args) };
      },
    },
    STORE: {
      idFromName: () => state.id,
      get: () => ({ fetch: (url, init) => serveRuns(state, doEnv, new Request(url, init)) }),
    },
  };
  doEnv.STORE = env.STORE;
  const post = (p, body) =>
    routeRuns(
      new Request(origin + "/try/runs/" + p, {
        method: "POST",
        headers: { origin, "content-type": "application/json" },
        body: JSON.stringify(body),
      }),
      env,
      { id: owner, guest: false },
      admit,
    );
  const getAnon = (p) =>
    routeRuns(new Request(origin + "/try/runs/" + p, { method: "GET" }), env, null, admit);
  const makeRallyRun = (runId, { tamper = false, forgedScore = false } = {}) => {
    const s = new RunSession({
      runId,
      appId: "rally",
      buildSha256: "rally-1",
      seed: 42n,
      settings: { hz: 60 },
      guest: rallyGame,
    });
    s.start();
    s.input({ direction: 1 });
    s.tick({ interval: 16, mode: "play", now: s.header.startedAt + 16 });
    s.end({ nowMs: s.header.startedAt + 32 });
    const frames = structuredClone(s.frames);
    if (tamper) frames.at(-1).stateHash = "b".repeat(64);
    if (forgedScore) frames.at(-1).payload.app_result = { score: 100, metric: "points" };
    const header = { ...s.header };
    delete header.consent;
    return { header, frames };
  };
  const makeUnregisteredRun = (runId) => {
    const startedAt = 1700000000000;
    const settings = { hz: 60 };
    const header = {
      format: "id.run/v1",
      runId,
      appId: "unregistered-toy",
      appVersion: "1",
      buildSha256: "a".repeat(64),
      modeRoot: "player",
      seed: "7",
      settings,
      settingsHash: hashSettingsSync(settings),
      startedAt,
      participants: [{ seat: 1, playerId: owner }],
      offline: false,
    };
    const frames = [
      { seq: 1, kind: "start", dtMs: 0, nowMs: startedAt, seat: 1, offline: false, payload: {} },
      { seq: 2, kind: "input", dtMs: 16, nowMs: startedAt + 16, seat: 1, offline: false, payload: { tap: 1 } },
      { seq: 3, kind: "end", dtMs: 16, nowMs: startedAt + 32, seat: 1, offline: false, payload: { app_result: { score: 100, metric: "points" } } },
    ];
    return { header, frames };
  };
  const makeBricksRun = async (runId) => {
    const s = new RunSession({
      runId,
      appId: "bricks",
      appVersion: "1",
      seed: 3n,
      settings: { appVersion: "1" },
      buildSha256,
      modeRoot: "player",
      startedAt: 1000,
      participants: [{ seat: 1, playerId: "local" }],
      guest: await WebWasmApp.fromModule(release.module, 3n, { buildSha256 }),
    });
    s.start();
    s.input("d", { nowMs: 2000 });
    s.end({ nowMs: 2500 });
    const bundle = s.exportBundle();
    delete bundle.header.consent;
    delete bundle.frames.at(-1).payload.app_result;
    return bundle;
  };

  // 1a. Forged app_result.{score:100, metric:"points"} on tampered rally -> null in D1 runs_public & response, unranked
  const forgedTamperedRally = makeRallyRun("iter3-forged-tamper-01", { tamper: true, forgedScore: true });
  await ok(post("start", forgedTamperedRally.header));
  const ftRes = await (await ok(post("iter3-forged-tamper-01/frames", { frames: forgedTamperedRally.frames }))).json();
  assert.equal(ftRes.ok, true);
  assert.equal(ftRes.verified, false);
  assert.equal(ftRes.verificationStatus, "diverged");
  assert.equal(ftRes.score, null);
  assert.equal(ftRes.run.score, null);
  assert.equal(ftRes.run.metric, null);
  const ftRow = d1.prepare("SELECT score, metric, status, replayed FROM runs_public WHERE run_id = ?").get("iter3-forged-tamper-01");
  assert.equal(ftRow.score, null);
  assert.equal(ftRow.metric, null);
  assert.equal(ftRow.status, "ended");
  assert.equal(ftRow.replayed, 0);
  const ftAnon = await (await ok(getAnon("iter3-forged-tamper-01"))).json();
  assert.equal(ftAnon.summary.score, null);
  assert.equal(ftAnon.summary.metric, null);

  // 1b. Forged app_result on rate-limited rally -> null in D1 runs_public & response, unranked
  verifyRateCounts.set("runs-verify:" + owner, 30);
  const forgedRlRally = makeRallyRun("iter3-forged-rl-01", { forgedScore: true });
  await ok(post("start", forgedRlRally.header));
  const frlRes = await (await ok(post("iter3-forged-rl-01/frames", { frames: forgedRlRally.frames }))).json();
  assert.equal(frlRes.ok, true);
  assert.equal(frlRes.verified, false);
  assert.equal(frlRes.verificationStatus, "rate_limited");
  assert.equal(frlRes.score, null);
  assert.equal(frlRes.run.score, null);
  assert.equal(frlRes.run.metric, null);
  assert.equal(frlRes.syncState, "synced");
  const frlRow = d1.prepare("SELECT score, metric, status, replayed FROM runs_public WHERE run_id = ?").get("iter3-forged-rl-01");
  assert.equal(frlRow.score, null);
  assert.equal(frlRow.metric, null);
  assert.equal(frlRow.status, "ended");
  assert.equal(frlRow.replayed, 0);
  assert.deepEqual(await queryRunsPublicRank(env.GRAPH, { appId: "rally", settingsHash: forgedRlRally.header.settingsHash, score: 100 }), { rank: null, totalPlayers: 0 });
  assert.equal(d1.prepare("SELECT COUNT(*) AS n FROM runs_public WHERE app_id = 'rally' AND score IS NOT NULL").get().n, 0);

  // 4. Rate-limited scoreGame (bricks) -> syncState:'pending', stays out of runs_public
  const rlBricks = await makeBricksRun("iter3-rl-bricks-01");
  await ok(post("start", rlBricks.header));
  const rlbRes = await (await ok(post("iter3-rl-bricks-01/frames", { frames: rlBricks.frames }))).json();
  assert.equal(rlbRes.ok, true);
  assert.equal(rlbRes.verified, false);
  assert.equal(rlbRes.verificationStatus, "rate_limited");
  assert.equal(rlbRes.score, null);
  assert.equal(rlbRes.syncState, "pending");
  assert.equal(d1.prepare("SELECT COUNT(*) AS n FROM runs_public WHERE run_id = ?").get("iter3-rl-bricks-01").n, 0);
  verifyRateCounts.clear();

  // 1c. Forged app_result on unregistered scoreless app -> null in DO mark_verified & D1 runs_public, unranked
  const toy = makeUnregisteredRun("iter3-forged-toy-01");
  await ok(post("start", toy.header));
  const toyRes = await (await ok(post("iter3-forged-toy-01/frames", { frames: toy.frames }))).json();
  assert.equal(toyRes.ok, true);
  assert.equal(toyRes.verified, false);
  assert.equal(toyRes.verificationStatus, "unverified_no_server_engine");
  assert.equal(toyRes.score, null);
  assert.equal(toyRes.run.score, null);
  assert.equal(toyRes.run.metric, null);
  const toyDoRow = doDb.prepare("SELECT score, metric FROM run_heads WHERE run_id = ?").get("iter3-forged-toy-01");
  assert.equal(toyDoRow.score, null);
  assert.equal(toyDoRow.metric, null);
  const toyD1Row = d1.prepare("SELECT score, metric, status, replayed FROM runs_public WHERE run_id = ?").get("iter3-forged-toy-01");
  assert.equal(toyD1Row.score, null);
  assert.equal(toyD1Row.metric, null);
  assert.deepEqual(await queryRunsPublicRank(env.GRAPH, { appId: "unregistered-toy", settingsHash: toy.header.settingsHash, score: 100 }), { rank: null, totalPlayers: 0 });
  assert.equal(d1.prepare("SELECT COUNT(*) AS n FROM runs_public WHERE app_id = 'unregistered-toy' AND score IS NOT NULL").get().n, 0);

  // 2. publishGraphRunAction throwing (env.GRAPH_BLOBS getter throws) during rally auto-verify AND manual /verify
  throwGraphBlobs = true;
  graphBlobThrowCount = 0;
  const gbRally = makeRallyRun("iter3-graphblob-throw-01");
  await ok(post("start", gbRally.header));
  const gbEnd = await (await ok(post("iter3-graphblob-throw-01/frames", { frames: gbRally.frames }))).json();
  assert.equal(gbEnd.ok, true);
  assert.equal(gbEnd.verified, true);
  assert.equal(gbEnd.run.replayed, true);
  assert.equal(gbEnd.run.trust, "verified");
  assert.equal(gbEnd.syncState, "synced");
  assert.ok(graphBlobThrowCount >= 1, "expected publishGraphRunAction to hit throwing GRAPH_BLOBS getter during auto-verify");
  const gbDoRow = doDb.prepare("SELECT replayed, trust FROM run_heads WHERE run_id = ?").get("iter3-graphblob-throw-01");
  assert.equal(gbDoRow.replayed, 1);
  assert.equal(gbDoRow.trust, "verified");

  const throwsBeforeManual = graphBlobThrowCount;
  const gbVerifyRes = await (await ok(post("iter3-graphblob-throw-01/verify", {}))).json();
  assert.equal(gbVerifyRes.ok, true);
  assert.equal(gbVerifyRes.verified, true);
  assert.equal(gbVerifyRes.replayed, true);
  assert.equal(gbVerifyRes.trust, "verified");
  assert.ok(graphBlobThrowCount > throwsBeforeManual, "expected publishGraphRunAction to hit throwing GRAPH_BLOBS getter during manual /verify");
  throwGraphBlobs = false;

  // 3. Simulated D1 outage on syncPublicD1 during /start, non-final /frames, and duplicate final /frames
  failD1Writes = true;
  const outageRally = makeRallyRun("iter3-d1-outage-rally-01");
  const outStart = await (await ok(post("start", outageRally.header))).json();
  assert.equal(outStart.ok, true);
  assert.equal(outStart.syncState, "pending");

  const nonFinalFrames = outageRally.frames.slice(0, -1);
  const outMid = await (await ok(post("iter3-d1-outage-rally-01/frames", { frames: nonFinalFrames }))).json();
  assert.equal(outMid.ok, true);
  assert.equal(outMid.syncState, "pending");

  const finalFrame = outageRally.frames.slice(-1);
  const outFinal = await (await ok(post("iter3-d1-outage-rally-01/frames", { frames: finalFrame }))).json();
  assert.equal(outFinal.ok, true);
  assert.equal(outFinal.verified, true);
  assert.equal(outFinal.syncState, "pending");

  const outDupFinal = await (await ok(post("iter3-d1-outage-rally-01/frames", { frames: finalFrame }))).json();
  assert.equal(outDupFinal.ok, true);
  assert.equal(outDupFinal.duplicate, true);
  assert.equal(outDupFinal.syncState, "pending");

  // Manual /verify intentionally keeps bestEffortSync: false so D1 outages surface loudly.
  await assert.rejects(() => post("iter3-d1-outage-rally-01/verify", {}), /Simulated D1 outage/);
  failD1Writes = false;

  // 4. Iteration 4: Duplicate final /frames on verified bricks keeps syncState:'synced' and run.score === 30
  const verBricks = await makeBricksRun("iter4-dup-verified-bricks-01");
  await ok(post("start", verBricks.header));
  const vbStartDupUnproved = await (await ok(post("start", verBricks.header))).json();
  assert.equal(vbStartDupUnproved.ok, true);
  assert.equal(vbStartDupUnproved.duplicate, true);
  assert.equal(vbStartDupUnproved.syncState, "pending");
  const vbNonFinal = verBricks.frames.slice(0, -1);
  const vbFinal = verBricks.frames.slice(-1);
  await ok(post("iter4-dup-verified-bricks-01/frames", { frames: vbNonFinal }));
  const vbEnd = await (await ok(post("iter4-dup-verified-bricks-01/frames", { frames: vbFinal }))).json();
  assert.equal(vbEnd.ok, true);
  assert.equal(vbEnd.verified, true);
  assert.equal(vbEnd.score, 30);
  assert.equal(vbEnd.run.score, 30);
  assert.equal(vbEnd.syncState, "synced");
  const vbDup = await (await ok(post("iter4-dup-verified-bricks-01/frames", { frames: vbFinal }))).json();
  assert.equal(vbDup.ok, true);
  assert.equal(vbDup.duplicate, true);
  assert.equal(vbDup.syncState, "synced");
  assert.equal(vbDup.run.score, 30);
  const vbStartDupVerified = await (await ok(post("start", verBricks.header))).json();
  assert.equal(vbStartDupVerified.ok, true);
  assert.equal(vbStartDupVerified.duplicate, true);
  assert.equal(vbStartDupVerified.syncState, "synced");
  assert.equal(vbStartDupVerified.run.score, 30);

  // 5. Iteration 4: Unproved scoreGame (issuer_unavailable AND tampered divergent) returns syncState:'pending'
  issuerEnabled = false;
  const niBricks = await makeBricksRun("iter4-no-issuer-bricks-01");
  await ok(post("start", niBricks.header));
  const niEnd = await (await ok(post("iter4-no-issuer-bricks-01/frames", { frames: niBricks.frames }))).json();
  assert.equal(niEnd.ok, true);
  assert.equal(niEnd.verified, false);
  assert.equal(niEnd.verificationStatus, "issuer_unavailable");
  assert.equal(niEnd.syncState, "pending");
  const niStartDup = await (await ok(post("start", niBricks.header))).json();
  assert.equal(niStartDup.ok, true);
  assert.equal(niStartDup.duplicate, true);
  assert.equal(niStartDup.syncState, "pending");
  issuerEnabled = true;

  const divBricks = await makeBricksRun("iter4-divergent-bricks-01");
  divBricks.frames.at(-1).stateHash = "c".repeat(64);
  await ok(post("start", divBricks.header));
  const divEnd = await (await ok(post("iter4-divergent-bricks-01/frames", { frames: divBricks.frames }))).json();
  assert.equal(divEnd.ok, true);
  assert.equal(divEnd.verified, false);
  assert.equal(divEnd.verificationStatus, "divergent");
  assert.equal(divEnd.score, null);
  assert.equal(divEnd.run.score, null);
  assert.equal(divEnd.syncState, "pending");
  const divStartDup = await (await ok(post("start", divBricks.header))).json();
  assert.equal(divStartDup.ok, true);
  assert.equal(divStartDup.duplicate, true);
  assert.equal(divStartDup.syncState, "pending");

  // 6. Iteration 4: Cross-owner D1 conflict on /frames and /verify reports syncState:'pending', never 'synced'
  const otherOwner = "u-" + "f".repeat(64);
  const seedOtherOwnerRow = (runId, appId, settingsHash, startedAt) => {
    d1.prepare(`
      INSERT INTO runs_public(
        run_id, owner, app_id, app_version, build_sha256, mode_root, world_id, cabinet_id, instance_id,
        seed, settings_hash, started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
        offline, next_tick_assisted, settings_changed, restarted, trust, replayed, score, metric,
        final_state_hash, graph_action_id, header_json, updated_at
      ) VALUES(?,?,?,?,?,?,NULL,NULL,NULL,?,?,?,NULL,'active',0,0,0,1,0,0,0,0,'self_reported',0,NULL,NULL,NULL,NULL,'{}',?)
    `).run(runId, otherOwner, appId, "1", appId === "rally" ? "rally-1" : buildSha256, "player", "1", settingsHash, startedAt, startedAt);
  };

  // 6a. Cross-owner conflict on rally /start (dup), /frames (non-final, auto-verify final), and /verify
  const conflictRally = makeRallyRun("iter4-conflict-rally-01");
  // /start inserts the rally row into runs_public; reassign its owner to simulate a cross-owner D1 conflict on subsequent syncs.
  await ok(post("start", conflictRally.header));
  d1.prepare("UPDATE runs_public SET owner = ? WHERE run_id = ?").run(otherOwner, "iter4-conflict-rally-01");
  const crStartDup = await post("start", conflictRally.header);
  assert.equal(crStartDup.status, 409);
  const crMid = await (await ok(post("iter4-conflict-rally-01/frames", { frames: conflictRally.frames.slice(0, -1) }))).json();
  assert.equal(crMid.ok, true);
  assert.equal(crMid.syncState, "pending");
  const crEnd = await (await ok(post("iter4-conflict-rally-01/frames", { frames: conflictRally.frames.slice(-1) }))).json();
  assert.equal(crEnd.ok, true);
  assert.equal(crEnd.verified, true);
  assert.equal(crEnd.syncState, "pending");
  const crVer = await (await ok(post("iter4-conflict-rally-01/verify", {}))).json();
  assert.equal(crVer.ok, true);
  assert.equal(crVer.verified, true);
  assert.equal(crVer.syncState, "pending");

  // 6b. Cross-owner conflict on bricks /verify and duplicate final /frames (both D1 conflict and D1 outage)
  const conflictBricks = await makeBricksRun("iter4-conflict-bricks-01");
  await ok(post("start", conflictBricks.header));
  seedOtherOwnerRow("iter4-conflict-bricks-01", "bricks", conflictBricks.header.settingsHash, conflictBricks.header.startedAt);
  const cbEnd = await (await ok(post("iter4-conflict-bricks-01/frames", { frames: conflictBricks.frames }))).json();
  assert.equal(cbEnd.ok, true);
  assert.equal(cbEnd.verified, true);
  assert.equal(cbEnd.syncState, "pending");
  const cbDupConflict = await (await ok(post("iter4-conflict-bricks-01/frames", { frames: conflictBricks.frames }))).json();
  assert.equal(cbDupConflict.ok, true);
  assert.equal(cbDupConflict.duplicate, true);
  assert.equal(cbDupConflict.syncState, "pending");
  assert.equal(d1.prepare("SELECT owner FROM runs_public WHERE run_id = ?").get("iter4-conflict-bricks-01").owner, otherOwner);
  failD1Writes = true;
  const cbDupOutage = await (await ok(post("iter4-conflict-bricks-01/frames", { frames: conflictBricks.frames }))).json();
  failD1Writes = false;
  assert.equal(cbDupOutage.ok, true);
  assert.equal(cbDupOutage.duplicate, true);
  assert.equal(cbDupOutage.syncState, "pending");
  assert.equal(d1.prepare("SELECT owner FROM runs_public WHERE run_id = ?").get("iter4-conflict-bricks-01").owner, otherOwner);
  const cbVer = await (await ok(post("iter4-conflict-bricks-01/verify", {}))).json();
  assert.equal(cbVer.ok, true);
  assert.equal(cbVer.verified, true);
  assert.equal(cbVer.syncState, "pending");
});



