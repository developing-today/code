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
import { routeRuns, serveRuns, sweepRuns, verifyServerRun } from "../src/runs.mjs";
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

