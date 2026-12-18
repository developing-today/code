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
  hashSettingsSync,
  sha256HexSync,
} from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { WebWasmApp, computeWasmSha256 } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { subjectOf } from "../community/action-record.mjs";
import { verifyServerRun } from "../src/runs.mjs";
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
