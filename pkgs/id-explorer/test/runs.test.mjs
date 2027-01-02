import test from "node:test";
import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, sign, verify } from "node:crypto";
import { DatabaseSync } from "node:sqlite";

import {
  RUN_FORMAT,
  RunSession,
  canonicalRunJson,
  hashSettingsSync,
  sha256HexSync,
} from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { verifyPeerReceipt } from "../player/club/score-proof.mjs";
import { createRecordedAdapter, encodeVmReplayToRunFrames } from "../platforms/vm-replay.mjs";
import { createAdapter as createChip8Adapter } from "../platforms/adapters/chip8.mjs";
import { resolveVmCoreModule } from "../src/vm-score-verifier.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";
import { routeRuns, runsPublicSchemaSql, serveRuns, verifyServerRun } from "../src/runs.mjs";
import vendoredCartridgesIndex from "../src/vendored-cartridges.json" with { type: "json" };
import { build as esbuild } from "esbuild";

const ORIGIN = "https://id.test";
const OWNER = "u-" + "1".repeat(64);
const OTHER_OWNER = "u-" + "2".repeat(64);

function sha256Hex(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

function makeMockR2() {
  const store = new Map();
  let putCount = 0;
  return {
    store,
    get putCount() {
      return putCount;
    },
    async put(key, value, opts) {
      putCount += 1;
      const bytes =
        value instanceof Uint8Array
          ? value.slice()
          : value instanceof ArrayBuffer
            ? new Uint8Array(value.slice(0))
            : new Uint8Array(Buffer.from(String(value)));
      const digest = createHash("sha256").update(bytes).digest();
      store.set(key, { bytes, opts, digest });
      return { key, size: bytes.byteLength, checksums: { sha256: digest.buffer.slice(digest.byteOffset, digest.byteOffset + digest.byteLength) } };
    },
    async get(key) {
      const entry = store.get(key);
      if (!entry) return null;
      return {
        key,
        size: entry.bytes.byteLength,
        body: true,
        checksums: { sha256: entry.digest.buffer.slice(entry.digest.byteOffset, entry.digest.byteOffset + entry.digest.byteLength) },
        async arrayBuffer() {
          return entry.bytes.buffer.slice(entry.bytes.byteOffset, entry.bytes.byteOffset + entry.bytes.byteLength);
        },
        async bytes() {
          return entry.bytes.slice();
        },
      };
    },
    async delete(key) {
      store.delete(key);
    },
  };
}

function makeEd25519Env(t) {
  const storageByOwner = new Map();
  const db = new DatabaseSync(":memory:");
  t.after(() => {
    for (const s of storageByOwner.values()) s.close();
    db.close();
  });
  for (const stmt of runsPublicSchemaSql) db.exec(stmt);
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const rawPub = publicKey.export({ type: "spki", format: "der" }).subarray(-32);
  const publicKeyHex = Buffer.from(rawPub).toString("hex");
  const keyId = sha256Hex(rawPub);
  const blobs = makeMockR2();
  const packages = makeMockR2();

  const env = {
    RUN_ISSUER: ORIGIN,
    VERSION: "a".repeat(40),
    GRAPH_BLOBS: blobs,
    PACKAGES: packages,
    async runKey() {
      return { algorithm: "Ed25519", keyId, publicKey: publicKeyHex };
    },
    async signRunReceipt(text) {
      const sig = sign(null, Buffer.from("id.run.receipt/v1\n" + text), privateKey).toString("hex");
      return { algorithm: "Ed25519", keyId, signature: sig };
    },
    async verifyRunReceipt(text, proof) {
      return (
        proof?.algorithm === "Ed25519" &&
        proof?.keyId === keyId &&
        verify(null, Buffer.from("id.run.receipt/v1\n" + text), publicKey, Buffer.from(proof.signature, "hex"))
      );
    },
    GRAPH: {
      async batch(stmts) {
        for (const s of stmts) await s.run();
      },
      prepare(sql) {
        const make = (args) => ({
          async run() {
            return db.prepare(sql).run(...args);
          },
          async all() {
            return { results: db.prepare(sql).all(...args) };
          },
          async first() {
            return db.prepare(sql).get(...args) ?? null;
          },
        });
        return { ...make([]), bind: (...args) => make(args) };
      },
    },
    STORE: {
      idFromName(name) {
        return { toString: () => String(name) };
      },
      get(id) {
        const key = id.toString();
        if (!storageByOwner.has(key)) storageByOwner.set(key, catalogDb());
        const storage = storageByOwner.get(key);
        return {
          fetch: (urlOrReq, init) => {
            const req = urlOrReq instanceof Request ? urlOrReq : new Request(urlOrReq, init);
            return serveRuns({ id, storage }, env, req);
          },
        };
      },
    },
  };
  return { env, blobs, packages, db, publicKeyHex };
}

async function buildRocBundle({ appId, terminalRecords, offline = false, nextTick = false, end = true, checkpoint = false }) {
  const wasmBytes = buildSyntheticRocWasmBytes(terminalRecords);
  const buildSha256 = sha256Hex(wasmBytes);
  const module = new WebAssembly.Module(wasmBytes);
  const guest = await WebWasmApp.fromModule(module, 7n, { buildSha256 });
  const session = new RunSession({
    runId: `run-${appId}-${Date.now()}-${Math.floor(Math.random() * 1e6)}`,
    appId,
    appVersion: "1",
    seed: 7n,
    settings: { appVersion: "1" },
    buildSha256,
    modeRoot: "player",
    startedAt: 1000,
    offline,
    participants: [{ seat: 1, playerId: OWNER }],
    guest,
    consent: { publicGraph: true, privateArchive: true },
  });
  session.start();
  session.input("a", { nowMs: 1200 });
  if (nextTick) {
    session.pause({ nowMs: 1220 });
    session.tick({ interval: 50, now: 1250, mode: "next_tick" });
  } else {
    session.tick({ interval: 50, now: 1250, mode: "play" });
  }
  if (checkpoint) session.checkpoint({ nowMs: 1350 });
  if (end) session.end({ nowMs: 1500 });
  return { bundle: session.exportBundle(), wasmBytes, buildSha256 };
}

test("PUT /try/runs/:runId/rom accepts >4 MiB (5 MiB) ROM into GRAPH_BLOBS and enforces >16 MiB, empty, auth, ownership, and SHA-256 mismatch fail-closed", async (t) => {
  const { env, blobs } = makeEd25519Env(t);
  const romBytes = new Uint8Array(5 * 1024 * 1024);
  for (let i = 0; i < romBytes.length; i += 8192) {
    romBytes[i] = (i >>> 13) & 0xff;
    romBytes[i + 1] = 0x42;
  }
  const romSha = sha256Hex(romBytes);
  const runId = "run_rom_upload_5mib_01";
  const settings = {
    abi: "id.vm-replay/v1",
    systemId: "gba",
    cartridgeId: "gba/local-5mib",
    cartridgeSha256: romSha,
  };
  const header = {
    format: RUN_FORMAT,
    runId,
    appId: `gba-sha256-${romSha}`,
    appVersion: "1",
    buildSha256: romSha,
    modeRoot: "system",
    seed: "1",
    settings,
    settingsHash: hashSettingsSync(settings),
    startedAt: 1000,
    participants: [{ seat: 1, playerId: OWNER }],
    offline: false,
    consent: { privateArchive: true, publicGraph: false },
  };

  const startRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/start`, {
      method: "POST",
      headers: { origin: ORIGIN, "content-type": "application/json" },
      body: JSON.stringify({ header }),
    }),
    env,
    { id: OWNER, guest: false },
  );
  assert.equal(startRes.status, 200);

  // Unauthenticated -> 401
  const unauth = await routeRuns(
    new Request(`${ORIGIN}/try/runs/${runId}/rom`, {
      method: "PUT",
      headers: { origin: ORIGIN, "content-type": "application/octet-stream" },
      body: romBytes.subarray(0, 16),
    }),
    env,
    null,
  );
  assert.equal(unauth.status, 401);

  // Cross-origin -> 403
  const xorigin = await routeRuns(
    new Request(`${ORIGIN}/try/runs/${runId}/rom`, {
      method: "PUT",
      headers: { origin: "https://evil.example", "content-type": "application/octet-stream" },
      body: romBytes.subarray(0, 16),
    }),
    env,
    { id: OWNER, guest: false },
  );
  assert.equal(xorigin.status, 403);

  // Different owner -> 404
  const wrongOwner = await routeRuns(
    new Request(`${ORIGIN}/try/runs/${runId}/rom`, {
      method: "PUT",
      headers: { origin: ORIGIN, "content-type": "application/octet-stream" },
      body: romBytes.subarray(0, 16),
    }),
    env,
    { id: OTHER_OWNER, guest: false },
  );
  assert.equal(wrongOwner.status, 404);

  // Empty body -> 400
  const emptyRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/${runId}/rom`, {
      method: "PUT",
      headers: { origin: ORIGIN, "content-type": "application/octet-stream", "content-length": "0" },
      body: new Uint8Array(0),
    }),
    env,
    { id: OWNER, guest: false },
  );
  assert.equal(emptyRes.status, 400);

  // >16 MiB -> 413 before R2 write
  const oversized = new Uint8Array(16 * 1024 * 1024 + 1);
  const tooBig = await routeRuns(
    new Request(`${ORIGIN}/try/runs/${runId}/rom`, {
      method: "PUT",
      headers: {
        origin: ORIGIN,
        "content-type": "application/octet-stream",
        "content-length": String(oversized.byteLength),
      },
      body: oversized,
    }),
    env,
    { id: OWNER, guest: false },
  );
  assert.equal(tooBig.status, 413);
  assert.equal(blobs.putCount, 0);

  // SHA mismatch -> 422 before R2 write
  const badBytes = new Uint8Array(1024).fill(0xaa);
  const mismatch = await routeRuns(
    new Request(`${ORIGIN}/try/runs/${runId}/rom`, {
      method: "PUT",
      headers: { origin: ORIGIN, "content-type": "application/octet-stream" },
      body: badBytes,
    }),
    env,
    { id: OWNER, guest: false },
  );
  assert.equal(mismatch.status, 422);
  assert.equal(blobs.putCount, 0);

  // Valid 5 MiB binary ROM -> 200 and stored under runs/v1/<owner>/<runId>/rom/<sha>
  const okRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/${runId}/rom`, {
      method: "PUT",
      headers: { origin: ORIGIN, "content-type": "application/octet-stream" },
      body: romBytes,
    }),
    env,
    { id: OWNER, guest: false },
  );
  assert.equal(okRes.status, 200);
  const okBody = await okRes.json();
  assert.equal(okBody.ok, true);
  assert.equal(okBody.runId, runId);
  assert.equal(okBody.cartridgeSha256, romSha);
  assert.equal(okBody.sha256, romSha);
  assert.equal(okBody.bytes, romBytes.byteLength);
  const expectedKey = `runs/v1/${OWNER}/${runId}/rom/${romSha}`;
  assert.equal(okBody.blobKey, expectedKey);
  assert.equal(blobs.putCount, 1);
  const stored = await blobs.get(expectedKey);
  assert.ok(stored);
  assert.equal(stored.size, romBytes.byteLength);
  assert.equal(sha256Hex(await stored.bytes()), romSha);
});

test("Binary PUT /try/runs/:runId/rom integrates end-to-end with /verify via resolvePinnedRomBytes without romBase64", async (t) => {
  const { env, publicKeyHex } = makeEd25519Env(t);
  // Minimal valid CHIP-8 ROM (loop forever: 0x1200)
  const rom = new Uint8Array([0x12, 0x00, 0x00, 0x00]);
  const romSha = sha256Hex(rom);
  const coreRes = await resolveVmCoreModule("chip8");
  assert.equal(coreRes.ok, true);
  const raw = createChip8Adapter({ profileId: "chip8", coreWasmModule: coreRes.module });
  const recorded = createRecordedAdapter(raw, {
    systemId: "chip8",
    profileId: "chip8",
    cartridgeSha256: romSha,
    keyframeInterval: 1,
  });
  t.after(() => raw.eject?.());
  assert.equal(recorded.load(rom).ok, true);
  recorded.runFrame();
  recorded.runFrame();
  const scope = `chip8-sha256-${romSha}`;
  const encoded = encodeVmReplayToRunFrames(recorded.getReplayRecording(), { appId: scope });
  const runId = "vm_uploaded_rom_e2e_01";
  const header = {
    ...encoded.header,
    runId,
    appId: scope,
    participants: [OWNER],
    consent: { privateArchive: true, publicGraph: true },
  };

  // Start run, upload binary ROM via PUT, upload frames, then verify WITHOUT romBase64
  const sRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/start`, {
      method: "POST",
      headers: { origin: ORIGIN, "content-type": "application/json" },
      body: JSON.stringify({ header }),
    }),
    env,
    { id: OWNER, guest: false },
  );
  assert.equal(sRes.status, 200);

  const pRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/${runId}/rom`, {
      method: "PUT",
      headers: { origin: ORIGIN, "content-type": "application/octet-stream" },
      body: rom,
    }),
    env,
    { id: OWNER, guest: false },
  );
  assert.equal(pRes.status, 200);

  const fRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/${runId}/frames`, {
      method: "POST",
      headers: { origin: ORIGIN, "content-type": "application/json" },
      body: JSON.stringify({ frames: encoded.frames }),
    }),
    env,
    { id: OWNER, guest: false },
  );
  assert.equal(fRes.status, 200);
  const fBody = await fRes.json();
  assert.equal(fBody.verified, true, JSON.stringify(fBody));
  assert.ok(fBody.receipt, "Expected Ed25519 receipt minted from GRAPH_BLOBS uploaded ROM");
  assert.equal(await verifyPeerReceipt(fBody.receipt, publicKeyHex, canonicalRunJson), true);
});

test("Universal verified_roc verifier mints Ed25519 receipts in Node, via workerd wasm-interpreter fallback, and via CONTAINER_VERIFIER", async (t) => {
  const { env, publicKeyHex, db } = makeEd25519Env(t);
  const terminalRecords = {
    debt: 0,
    hint_debt: 0,
    app_result: {
      app_id: "maze-race",
      outcome: "won",
      score: 1850,
      leaderboard_eligible: true,
      level: 5,
      ticks: 120,
    },
  };
  const { bundle, wasmBytes, buildSha256 } = await buildRocBundle({
    appId: "maze-race",
    terminalRecords,
  });

  // 1. Native Node WebAssembly.compile path
  const nodeRes = await verifyServerRun(bundle, env, {
    owner: OWNER,
    receivedAt: 2000,
    wasmBytes,
    expectedBuildSha256: buildSha256,
  });
  assert.equal(nodeRes.statusCode, 200, JSON.stringify(nodeRes));
  assert.equal(nodeRes.result.verified, true);
  assert.equal(nodeRes.result.verificationTier, "verified_roc");
  assert.equal(nodeRes.result.score, 1850);
  assert.equal(nodeRes.result.metric, "score");
  assert.equal(nodeRes.result.sortDirection, "desc");
  assert.equal(nodeRes.result.metrics.level, 5);
  assert.equal(nodeRes.result.receipt?.format, "id.run.receipt/v1");
  assert.equal(nodeRes.result.receipt?.verificationTier, "verified_roc");
  assert.equal(await verifyPeerReceipt(nodeRes.result.receipt, publicKeyHex, canonicalRunJson), true);

  // 2. Simulated production workerd (allowDynamicWasm: false, NO CONTAINER_VERIFIER) -> wasm-interpreter.mjs fallback
  const interpRes = await verifyServerRun(bundle, env, {
    owner: OWNER,
    receivedAt: 2000,
    wasmBytes,
    expectedBuildSha256: buildSha256,
    allowDynamicWasm: false,
    hostBackend: "workerd",
  });
  assert.equal(interpRes.statusCode, 200, JSON.stringify(interpRes));
  assert.equal(interpRes.result.verified, true, JSON.stringify(interpRes));
  assert.equal(interpRes.result.verificationTier, "verified_roc");
  assert.equal(interpRes.result.executionBackend, "wasm_interpreter");
  assert.equal(interpRes.result.score, 1850);
  assert.equal(
    interpRes.result.finalStateHash,
    nodeRes.result.finalStateHash,
    "Interpreted Roc WASM replay must produce bit-identical finalStateHash to native WASM",
  );
  assert.equal(await verifyPeerReceipt(interpRes.result.receipt, publicKeyHex, canonicalRunJson), true);

  // 3. Simulated production workerd WITH CONTAINER_VERIFIER bound -> tries CONTAINER_VERIFIER first
  let containerCalls = 0;
  const containerEnv = {
    ...env,
    CONTAINER_VERIFIER: {
      async verifyRocRun({ appId, buildSha256: sha }) {
        containerCalls += 1;
        return {
          ok: true,
          verified: true,
          ended: true,
          buildSha256: sha,
          finalStateHash: nodeRes.result.finalStateHash,
          records: terminalRecords,
          updates: 2,
          ticks: 1,
          rounds: 1,
          nextTickAssisted: false,
          settingsChanged: false,
          restarted: false,
          offline: false,
        };
      },
    },
  };
  const cvRes = await verifyServerRun(bundle, containerEnv, {
    owner: OWNER,
    receivedAt: 2000,
    wasmBytes,
    expectedBuildSha256: buildSha256,
    allowDynamicWasm: false,
    hostBackend: "workerd",
  });
  assert.equal(containerCalls, 1);
  assert.equal(cvRes.statusCode, 200);
  assert.equal(cvRes.result.verified, true);
  assert.equal(cvRes.result.executionBackend, "container_verifier");
  assert.equal(cvRes.result.score, 1850);
  assert.equal(await verifyPeerReceipt(cvRes.result.receipt, publicKeyHex, canonicalRunJson), true);

  // 4. Explicit opt-out (allowInterpreterFallback: false, no CONTAINER_VERIFIER) -> fails closed
  const optOutRes = await verifyServerRun(bundle, env, {
    owner: OWNER,
    receivedAt: 2000,
    wasmBytes,
    expectedBuildSha256: buildSha256,
    allowDynamicWasm: false,
    allowInterpreterFallback: false,
  });
  assert.equal(optOutRes.statusCode, 200);
  assert.equal(optOutRes.result.verified, false);
  assert.equal(optOutRes.result.status, "unverified_wasm_worker_limit");
  assert.equal(optOutRes.result.receipt, undefined);

  // 5. Full HTTP /try/runs pipeline persists verified_roc score and receipt to runs_public
  const starterEnv = {
    ...env,
    STARTER: {
      async fetch(req) {
        const u = new URL(req.url);
        if (u.pathname === "/try/player/catalog.json") {
          return Response.json([{ id: "maze-race", wasmSha256: buildSha256 }]);
        }
        if (u.pathname === "/try/player/apps/maze-race-web.wasm") {
          return new Response(wasmBytes, { status: 200 });
        }
        return new Response("not found", { status: 404 });
      },
    },
  };
  const runId = bundle.header.runId;
  const stRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/start`, {
      method: "POST",
      headers: { origin: ORIGIN, "content-type": "application/json" },
      body: JSON.stringify({ header: bundle.header }),
    }),
    starterEnv,
    { id: OWNER, guest: false },
  );
  assert.equal(stRes.status, 200);

  const frRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/${runId}/frames`, {
      method: "POST",
      headers: { origin: ORIGIN, "content-type": "application/json" },
      body: JSON.stringify({ frames: bundle.frames }),
    }),
    starterEnv,
    { id: OWNER, guest: false },
    null,
    { allowDynamicWasm: false, hostBackend: "workerd" },
  );
  assert.equal(frRes.status, 200);
  const frBody = await frRes.json();
  assert.equal(frBody.verified, true, JSON.stringify(frBody));
  assert.equal(frBody.verificationTier, "verified_roc");
  assert.equal(frBody.score, 1850);
  assert.ok(frBody.receipt);
  const pubRow = db.prepare("SELECT score, verification_tier, trust FROM runs_public WHERE run_id = ?").get(runId);
  assert.equal(pubRow?.score, 1850);
  assert.equal(pubRow?.verification_tier, "verified_roc");
  assert.equal(pubRow?.trust, "verified");
});

test("Universal verified_roc verifier fails closed on non-scoring utilities, non-terminal outcomes, assisted runs, and build mismatch", async (t) => {
  const { env } = makeEd25519Env(t);

  // Non-scoring utility (bill-split) must NEVER mint verified_roc or score
  const utilRun = await buildRocBundle({
    appId: "bill-split",
    terminalRecords: {
      debt: 0,
      app_result: { app_id: "bill-split", outcome: "completed", score: 500, leaderboard_eligible: true },
    },
  });
  const utilRes = await verifyServerRun(utilRun.bundle, env, {
    owner: OWNER,
    receivedAt: 2000,
    wasmBytes: utilRun.wasmBytes,
    expectedBuildSha256: utilRun.buildSha256,
  });
  assert.equal(utilRes.result.score, null);
  assert.equal(utilRes.result.receipt, undefined);

  // Non-terminal outcome on scoring app -> ineligible_practice, score: null, receipt: null
  const inProgress = await buildRocBundle({
    appId: "maze-race",
    terminalRecords: {
      debt: 0,
      app_result: { app_id: "maze-race", outcome: "in_progress", score: 999, leaderboard_eligible: true },
    },
  });
  const progRes = await verifyServerRun(inProgress.bundle, env, {
    owner: OWNER,
    receivedAt: 2000,
    wasmBytes: inProgress.wasmBytes,
    expectedBuildSha256: inProgress.buildSha256,
  });
  assert.equal(progRes.statusCode, 200);
  assert.equal(progRes.result.verified, false);
  assert.equal(progRes.result.status, "ineligible_practice");
  assert.equal(progRes.result.score, null);
  assert.equal(progRes.result.receipt, null);

  // Assisted next_tick run on scoring app -> ineligible_practice, score: null, receipt: null
  const assisted = await buildRocBundle({
    appId: "maze-race",
    terminalRecords: {
      debt: 0,
      app_result: { app_id: "maze-race", outcome: "won", score: 999, leaderboard_eligible: true },
    },
    nextTick: true,
  });
  const assistRes = await verifyServerRun(assisted.bundle, env, {
    owner: OWNER,
    receivedAt: 2000,
    wasmBytes: assisted.wasmBytes,
    expectedBuildSha256: assisted.buildSha256,
  });
  assert.equal(assistRes.statusCode, 200);
  assert.equal(assistRes.result.verified, false);
  assert.equal(assistRes.result.status, "ineligible_practice");
  assert.equal(assistRes.result.score, null);
  assert.equal(assistRes.result.receipt, null);

  // Mismatched buildSha256 -> HTTP 422 build_mismatch
  const wrongBuild = await verifyServerRun(assisted.bundle, env, {
    owner: OWNER,
    receivedAt: 2000,
    wasmBytes: assisted.wasmBytes,
    expectedBuildSha256: "f".repeat(64),
  });
  assert.equal(wrongBuild.statusCode, 422);
  assert.equal(wrongBuild.result.status, "build_mismatch");
});

test("starter.ts fetchPinnedVendoredRomBytes enforces SHA-256 pinning, maxBytes cap, PACKAGES R2 cache, and fail-closed rejection", async () => {
  const bundled = await esbuild({
    entryPoints: [new URL("../src/starter.ts", import.meta.url).pathname],
    bundle: true,
    write: false,
    format: "esm",
    external: ["cloudflare:*", "node:*"],
  });
  const modUrl = "data:text/javascript;base64," + Buffer.from(bundled.outputFiles[0].contents).toString("base64");
  const { fetchPinnedVendoredRomBytes } = await import(modUrl);
  assert.equal(typeof fetchPinnedVendoredRomBytes, "function");

  const sample = vendoredCartridgesIndex.cartridges.find(
    (c) => c && typeof c.cartridgeId === "string" && /^[0-9a-f]{64}$/.test(c.sha256 || ""),
  );
  assert.ok(sample, "Expected at least one SHA-pinned vendored cartridge");

  // 1. Mismatched SHA-256 bytes from upstream MUST fail closed (return null)
  const packages = makeMockR2();
  const mismatch = await fetchPinnedVendoredRomBytes(
    { cartridgeId: sample.cartridgeId, cartridgeSha256: sample.sha256 },
    { PACKAGES: packages },
    async () => new Response(new Uint8Array([1, 2, 3, 4]), { status: 200 }),
  );
  assert.equal(mismatch, null);
  assert.equal(packages.putCount, 0);

  // 2. Caller passing wrong cartridgeSha256 against vendored cartridgeId MUST fail closed before fetch
  let fetchCalled = false;
  const wrongPin = await fetchPinnedVendoredRomBytes(
    { cartridgeId: sample.cartridgeId, cartridgeSha256: "0".repeat(64) },
    { PACKAGES: packages },
    async () => {
      fetchCalled = true;
      return new Response(new Uint8Array([1]), { status: 200 });
    },
  );
  assert.equal(wrongPin, null);
  assert.equal(fetchCalled, false);

  // 3. Cached valid ROM in PACKAGES R2 (cartridges/sha256/<sha>) is verified on read and returned without network fetch
  const cachedBytes = new Uint8Array([0x52, 0x38, 0x4f, 0x4b]);
  const cachedSha = sha256Hex(cachedBytes);
  await packages.put(`cartridges/sha256/${cachedSha}`, cachedBytes);
  const fromCache = await fetchPinnedVendoredRomBytes(
    { cartridgeSha256: cachedSha },
    { PACKAGES: packages },
    async () => {
      throw new Error("Should not hit network on verified PACKAGES cache hit");
    },
  );
  assert.ok(fromCache instanceof Uint8Array);
  assert.deepEqual([...fromCache], [...cachedBytes]);

  // 4. Exceeding maxBytes cap fails closed
  const tooSmallCap = await fetchPinnedVendoredRomBytes(
    { cartridgeSha256: cachedSha, maxBytes: 2 },
    { PACKAGES: packages },
    async () => new Response(cachedBytes, { status: 200 }),
  );
  assert.equal(tooSmallCap, null);
});

test("mark_verified rejects non-scoring native Roc app under verified_ram_watch (C2-2) and forged non-Ed25519 receipts (C2-3)", async (t) => {
  const { env } = makeEd25519Env(t);
  const doStore = env.STORE.get(env.STORE.idFromName("player-runs-v1-" + OWNER));
  const postDo = (body) =>
    doStore.fetch("https://runs.internal/internal/player-runs", {
      method: "POST",
      headers: { "x-runs-owner": OWNER, "content-type": "application/json" },
      body: JSON.stringify(body),
    });

  const startAndEnd = async (runId, appId, extraHeader = {}) => {
    const startRes = await postDo({
      op: "start",
      headerBytes: 220,
      body: {
        format: RUN_FORMAT,
        runId,
        appId,
        modeRoot: "player",
        startedAt: 1000,
        ...extraHeader,
      },
    });
    assert.equal(startRes.status, 200);
    const framesRes = await postDo({
      op: "frames",
      runId,
      body: {
        frames: [
          { seq: 1, kind: "start", dtMs: 0, nowMs: 1000 },
          { seq: 2, kind: "end", dtMs: 500, nowMs: 1500 },
        ],
      },
    });
    assert.equal(framesRes.status, 200);
    const listRes = await postDo({ op: "list_mine", limit: 25, history: true });
    assert.equal(listRes.status, 200);
    const item = (await listRes.json()).items.find((x) => x.runId === runId);
    assert.ok(item?.historyGeneration, `Expected generation for ${runId}`);
    return item.historyGeneration;
  };

  const validHexReceipt = (appId) => ({
    receipt: {
      appId,
      resultId: "a".repeat(64),
      signature: {
        algorithm: "Ed25519",
        keyId: "b".repeat(64),
        signature: "c".repeat(128),
      },
    },
  });

  // C2-2: bill-split MUST NOT be authorized under verified_ram_watch (even with valid Ed25519 shape & spoofed systemId)
  const billGen = await startAndEnd("run_c2_2_billsplit_01", "bill-split");
  const billRes = await postDo({
    op: "mark_verified",
    runId: "run_c2_2_billsplit_01",
    generation: billGen,
    proof: validHexReceipt("bill-split"),
    trust: "verified",
    replayed: true,
    verificationTier: "verified_ram_watch",
    systemId: "nes",
    score: 9999,
    metric: "score",
  });
  assert.equal(billRes.status, 200);
  const billBody = await billRes.json();
  assert.equal(billBody.row.score, null);
  assert.equal(billBody.run.score, null);
  assert.equal(billBody.run.verificationTier, "self_reported");
  assert.equal(billBody.row.proof_json ?? null, null);

  // C2-3: Forged non-Ed25519 receipt on maze-race MUST be rejected
  const mazeForgedGen = await startAndEnd("run_c2_3_forged_01", "maze-race");
  const mazeForgedRes = await postDo({
    op: "mark_verified",
    runId: "run_c2_3_forged_01",
    generation: mazeForgedGen,
    proof: {
      receipt: {
        appId: "maze-race",
        resultId: "not-hex",
        signature: { algorithm: "none", keyId: "bad", signature: "zzz" },
      },
    },
    trust: "verified",
    replayed: true,
    verificationTier: "verified_roc",
    score: 8888,
    metric: "score",
  });
  assert.equal(mazeForgedRes.status, 200);
  const mazeForgedBody = await mazeForgedRes.json();
  assert.equal(mazeForgedBody.row.score, null);
  assert.equal(mazeForgedBody.run.score, null);
  assert.equal(mazeForgedBody.run.verificationTier, "self_reported");
  assert.equal(mazeForgedBody.row.proof_json ?? null, null);

  // C2-3b: Receipt with valid Ed25519 hex format but mismatched receipt.appId MUST be rejected
  const mazeMismatchGen = await startAndEnd("run_c2_3_appid_01", "maze-race");
  const mazeMismatchRes = await postDo({
    op: "mark_verified",
    runId: "run_c2_3_appid_01",
    generation: mazeMismatchGen,
    proof: validHexReceipt("asteroids"),
    trust: "verified",
    replayed: true,
    verificationTier: "verified_roc",
    score: 7777,
    metric: "score",
  });
  assert.equal(mazeMismatchRes.status, 200);
  const mazeMismatchBody = await mazeMismatchRes.json();
  assert.equal(mazeMismatchBody.row.score, null);
  assert.equal(mazeMismatchBody.run.score, null);
  assert.equal(mazeMismatchBody.row.proof_json ?? null, null);

  // C2-2 positive check: non-VM unregistered app without systemId/VM header rejected for verified_ram_watch
  const nonVmGen = await startAndEnd("run_c2_2_nonvm_01", "custom-player-app");
  const nonVmRes = await postDo({
    op: "mark_verified",
    runId: "run_c2_2_nonvm_01",
    generation: nonVmGen,
    proof: validHexReceipt("custom-player-app"),
    trust: "verified",
    replayed: true,
    verificationTier: "verified_ram_watch",
    score: 5555,
    metric: "score",
  });
  assert.equal(nonVmRes.status, 200);
  const nonVmBody = await nonVmRes.json();
  assert.equal(nonVmBody.row.score, null);
  assert.equal(nonVmBody.run.score, null);
});

test("verifyServerRun CONTAINER_VERIFIER fails closed with 422 on unended/mismatched/rejected payloads and enforces ended === true at signing boundary", async (t) => {
  const { env, publicKeyHex } = makeEd25519Env(t);
  const terminalRecords = {
    debt: 0,
    hint_debt: 0,
    app_result: {
      app_id: "maze-race",
      outcome: "won",
      score: 1850,
      leaderboard_eligible: true,
    },
  };
  const { bundle, wasmBytes, buildSha256 } = await buildRocBundle({
    appId: "maze-race",
    terminalRecords,
  });
  const baseline = await verifyServerRun(bundle, env, {
    owner: OWNER,
    receivedAt: 2000,
    wasmBytes,
    expectedBuildSha256: buildSha256,
  });
  assert.equal(baseline.statusCode, 200);
  assert.equal(baseline.result.verified, true);
  const validHash = baseline.result.finalStateHash;

  const makeValidDelegated = () => ({
    ok: true,
    verified: true,
    ended: true,
    appId: "maze-race",
    runId: bundle.header.runId,
    buildSha256,
    finalStateHash: validHash,
    records: terminalRecords,
    updates: 2,
    ticks: 1,
    rounds: 1,
    nextTickAssisted: false,
    settingsChanged: false,
    restarted: false,
    offline: false,
  });

  const protoPayload = JSON.parse(
    `{"__proto__":{"polluted":true},"ok":true,"verified":true,"ended":true,"buildSha256":"${buildSha256}","finalStateHash":"${validHash}","records":${JSON.stringify(terminalRecords)}}`,
  );

  const rejectCases = [
    ["explicit ok: false rejection", { ok: false, status: "divergent", error: "Hash diverged" }, "divergent"],
    ["omitted ended flag", (() => { const d = makeValidDelegated(); delete d.ended; return d; })(), "container_replay_not_ended"],
    ["ended: false", { ...makeValidDelegated(), ended: false }, "container_replay_not_ended"],
    ["omitted buildSha256", (() => { const d = makeValidDelegated(); delete d.buildSha256; return d; })(), "build_mismatch"],
    ["mismatched buildSha256", { ...makeValidDelegated(), buildSha256: "f".repeat(64) }, "build_mismatch"],
    ["mismatched appId", { ...makeValidDelegated(), appId: "asteroids" }, "app_id_mismatch"],
    ["mismatched runId", { ...makeValidDelegated(), runId: "wrong_run_id_999" }, "run_id_mismatch"],
    ["invalid finalStateHash", { ...makeValidDelegated(), finalStateHash: "not-hex" }, "invalid_container_response"],
    ["prototype-polluting keys", protoPayload, "invalid_container_response"],
    ["non-object primitive response", "forged", "invalid_container_response"],
  ];

  for (const [label, payload, expectedStatus] of rejectCases) {
    const cvEnv = {
      ...env,
      CONTAINER_VERIFIER: {
        async verifyRocRun() {
          return payload;
        },
      },
    };
    const res = await verifyServerRun(bundle, cvEnv, {
      owner: OWNER,
      receivedAt: 2000,
      wasmBytes,
      expectedBuildSha256: buildSha256,
      allowDynamicWasm: false,
      hostBackend: "workerd",
    });
    assert.equal(res.statusCode, 422, `${label} must fail closed with HTTP 422, got ${JSON.stringify(res)}`);
    assert.equal(res.result.ok, false, `${label} ok`);
    assert.equal(res.result.verified, false, `${label} verified`);
    assert.equal(res.result.receipt, null, `${label} must emit zero receipt`);
    assert.equal(res.result.score, null, `${label} must emit null score`);
    assert.equal(res.result.status, expectedStatus, `${label} status`);
  }

  // Transport error (throw) falls back cleanly to wasm_interpreter when allowed
  const transportErrEnv = {
    ...env,
    CONTAINER_VERIFIER: {
      async verifyRocRun() {
        throw new Error("ECONNREFUSED");
      },
    },
  };
  const fallbackRes = await verifyServerRun(bundle, transportErrEnv, {
    owner: OWNER,
    receivedAt: 2000,
    wasmBytes,
    expectedBuildSha256: buildSha256,
    allowDynamicWasm: false,
    hostBackend: "workerd",
  });
  assert.equal(fallbackRes.statusCode, 200);
  assert.equal(fallbackRes.result.verified, true);
  assert.equal(fallbackRes.result.executionBackend, "wasm_interpreter");
  assert.equal(await verifyPeerReceipt(fallbackRes.result.receipt, publicKeyHex, canonicalRunJson), true);

  // Signing boundary: unended checkpointed transcript (no end frame) MUST NOT mint a verified_roc receipt
  const unendedRun = await buildRocBundle({
    appId: "maze-race",
    terminalRecords,
    end: false,
    checkpoint: true,
  });
  const unendedRes = await verifyServerRun(unendedRun.bundle, env, {
    owner: OWNER,
    receivedAt: 2000,
    wasmBytes: unendedRun.wasmBytes,
    expectedBuildSha256: unendedRun.buildSha256,
  });
  assert.equal(unendedRes.statusCode, 200);
  assert.equal(unendedRes.result.verified, false);
  assert.equal(unendedRes.result.status, "incomplete");
  assert.equal(unendedRes.result.receipt ?? null, null);
  assert.equal(unendedRes.result.score ?? null, null);
});

test("DELETE /try/runs/:runId retires and sweeps uploaded ROM blob from GRAPH_BLOBS", async (t) => {
  const { env, blobs } = makeEd25519Env(t);
  const romBytes = new Uint8Array([0x12, 0x00, 0xaa, 0xbb, 0xcc, 0xdd]);
  const romSha = sha256Hex(romBytes);
  const runId = "run_delete_rom_sweep_01";
  const settings = {
    abi: "id.vm-replay/v1",
    systemId: "chip8",
    cartridgeId: "chip8/delete-test",
    cartridgeSha256: romSha,
  };
  const header = {
    format: RUN_FORMAT,
    runId,
    appId: `chip8-sha256-${romSha}`,
    appVersion: "1",
    buildSha256: romSha,
    modeRoot: "system",
    seed: "1",
    settings,
    settingsHash: hashSettingsSync(settings),
    startedAt: 1000,
    participants: [{ seat: 1, playerId: OWNER }],
    offline: false,
    consent: { privateArchive: true, publicGraph: false },
  };
  const startRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/start`, {
      method: "POST",
      headers: { origin: ORIGIN, "content-type": "application/json" },
      body: JSON.stringify({ header }),
    }),
    env,
    { id: OWNER, guest: false },
  );
  assert.equal(startRes.status, 200);

  const putRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/${runId}/rom`, {
      method: "PUT",
      headers: { origin: ORIGIN, "content-type": "application/octet-stream" },
      body: romBytes,
    }),
    env,
    { id: OWNER, guest: false },
  );
  assert.equal(putRes.status, 200);
  const blobKey = `runs/v1/${OWNER}/${runId}/rom/${romSha}`;
  assert.ok(await blobs.get(blobKey), "ROM blob must exist before delete");

  const delRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/${runId}`, {
      method: "DELETE",
      headers: { origin: ORIGIN },
    }),
    env,
    { id: OWNER, guest: false },
  );
  assert.equal(delRes.status, 200);
  assert.equal(await blobs.get(blobKey), null, "Uploaded ROM blob must be swept on run delete");
});


