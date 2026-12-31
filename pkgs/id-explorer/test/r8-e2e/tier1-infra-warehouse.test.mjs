// Round 8 Independent Opaque-Box E2E Tests — Tier 1A:
// Infra, Deploy, Provenance, Wasm Interpreter & Warehouse
// Covers Findings #1–#6, #15–#17 + Pass-1 A1–A5, D1–D6, E2.
//
// Zero implementation modifications; all R8 modules loaded dynamically inside
// test bodies via harness.mjs so plain `node --test` executes every test in
// isolation and reports crisp, requirement-driven PASS/FAIL diagnostics.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

import {
  ID_EXPLORER_DIR,
  WT_ROOT,
  buildMinimalWasm4Cart,
  buildMinimalWasmLoopCart,
  buildMinimalWasmOobCart,
  buildMinimalWatSource,
  createEd25519Keypair,
  createMockD1Database,
  createMockR2Bucket,
  createMockStorage,
  loadFixtureBytes,
  readRepoText,
  requireFile,
  requireModule,
  sha256Hex,
  stripJsComments,
} from "./harness.mjs";

const ACTOR_USER_A = Object.freeze({
  id: "u-" + "1".repeat(64),
  guest: false,
});

const ACTOR_ADMIN = Object.freeze({
  id: "u-" + "a".repeat(64),
  guest: false,
  admin: true,
});

const VALID_COMMIT_SHA = "19fb77cc32ffff53e292d35e0d2389910a15a9d8";
const DT_REPO_URL = "https://git.security.cab/developing-today/code.git";
const WASM_MAGIC_HEADER = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

/**
 * Build a minimal Ed25519 run-receipt signing service compatible with `verifyVmRun`.
 */
async function createEd25519RunEnv(issuer = "https://launchpad.test") {
  const utf8 = new TextEncoder();
  const toHex = (bytes) => Array.from(new Uint8Array(bytes), (b) => b.toString(16).padStart(2, "0")).join("");
  const fromHex = (s) => Uint8Array.from(s.match(/../g), (p) => parseInt(p, 16));
  const pair = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const publicKey = toHex(await crypto.subtle.exportKey("raw", pair.publicKey));
  const keyId = sha256Hex(fromHex(publicKey));
  const prefix = (text) => utf8.encode("id.run.receipt/v1\n" + text);
  return {
    RUN_ISSUER: issuer,
    async runKey() {
      return { algorithm: "Ed25519", keyId, publicKey };
    },
    async signRunReceipt(text) {
      const sig = toHex(await crypto.subtle.sign("Ed25519", pair.privateKey, prefix(text)));
      return { algorithm: "Ed25519", keyId, signature: sig };
    },
    async verifyRunReceipt(text, proof) {
      if (
        proof?.algorithm !== "Ed25519" ||
        proof.keyId !== keyId ||
        !/^[a-f0-9]{128}$/.test(proof.signature ?? "")
      ) {
        return false;
      }
      return crypto.subtle.verify("Ed25519", pair.publicKey, fromHex(proof.signature), prefix(text));
    },
  };
}

function parseWranglerLaunchpadJsonc() {
  const raw = readRepoText("pkgs/id-explorer/wrangler.launchpad.jsonc");
  const stripped = stripJsComments(raw);
  // Strip trailing commas before } or ] (valid JSONC)
  const clean = stripped.replace(/,\s*([}\]])/g, "$1");
  return JSON.parse(clean);
}

/**
 * Extract the Roc function body for `square = |m, x, y| { ... }` by balanced braces.
 */
function extractRocFunctionBlock(source, fnName) {
  const defRe = new RegExp(`^${fnName}\\s*=\\s*\\|[^|]*\\|\\s*\\{`, "m");
  const match = defRe.exec(source);
  assert.ok(match, `Expected top-level Roc function definition for '${fnName}'`);
  let depth = 0;
  let start = match.index + match[0].length - 1;
  for (let i = start; i < source.length; i += 1) {
    const ch = source[i];
    if (ch === "{") depth += 1;
    else if (ch === "}") {
      depth -= 1;
      if (depth === 0) {
        return source.slice(match.index, i + 1);
      }
    }
  }
  assert.fail(`Unterminated brace block for Roc function '${fnName}'`);
}

/**
 * Extract the full balanced-parenthesis call expression `fnName(...)` from JS/TS source,
 * skipping string literals and comments so nested parens like `(p: Promise<unknown>)`
 * never truncate the match early.
 */
function extractCallExpression(source, fnName) {
  const re = new RegExp(`\\b${fnName}\\s*\\(`);
  const match = re.exec(source);
  if (!match) return null;
  const openIdx = match.index + match[0].length - 1;
  let depth = 0;
  let quote = null;
  let escaped = false;
  let inLineComment = false;
  let inBlockComment = false;
  for (let i = openIdx; i < source.length; i += 1) {
    const ch = source[i];
    const next = source[i + 1];
    if (inLineComment) {
      if (ch === "\n") inLineComment = false;
      continue;
    }
    if (inBlockComment) {
      if (ch === "*" && next === "/") {
        inBlockComment = false;
        i += 1;
      }
      continue;
    }
    if (quote) {
      if (escaped) {
        escaped = false;
      } else if (ch === "\\") {
        escaped = true;
      } else if (ch === quote) {
        quote = null;
      }
      continue;
    }
    if (ch === "/" && next === "/") {
      inLineComment = true;
      i += 1;
      continue;
    }
    if (ch === "/" && next === "*") {
      inBlockComment = true;
      i += 1;
      continue;
    }
    if (ch === "'" || ch === '"' || ch === "`") {
      quote = ch;
      continue;
    }
    if (ch === "(") {
      depth += 1;
    } else if (ch === ")") {
      depth -= 1;
      if (depth === 0) {
        return source.slice(match.index, i + 1);
      }
    }
  }
  return null;
}

// ===========================================================================
// 1. Pass-1 A1–A3 — Baseline Regression: Launchpad Catalog, Usage Stats,
//    Unified BM25 Search & Autocomplete Dropdown
// ===========================================================================

test("Pass-1 A1–A3 [Baseline]: Launchpad catalog (>=418 listings, taxonomy, usage stats, BM25 & autocomplete)", async (t) => {
  // Oracle: ORIGINAL_REQUEST.md Pass-1 A1–A3 (418+ visible listings, rich categories/tags/genres/topics,
  // per-app usage stats fields users/opens/playHours/replays, BM25 + autocomplete dropdown search).
  const { storeResponse, discoverCatalog } = await requireModule("src/store.mjs", [
    "storeResponse",
    "discoverCatalog",
  ]);
  const { buildIndex, search, suggest } = await requireModule("store/search.mjs", [
    "buildIndex",
    "search",
    "suggest",
  ]);

  const storage = createMockStorage();
  t.after(() => storage.close());

  const res = await storeResponse(
    new Request("https://launchpad.test/try/store/api"),
    storage,
    ACTOR_USER_A,
    null,
    null,
  );
  assert.equal(res.status, 200, "GET /try/store/api must return HTTP 200");
  const payload = await res.json();
  assert.ok(Array.isArray(payload.listings), "storeResponse must return listings array");
  assert.ok(
    payload.listings.length >= 418,
    `Expected >=418 visible listings, got ${payload.listings.length}`,
  );

  // discoverCatalog parity
  const discovery = discoverCatalog({ listings: payload.listings, includeFixtures: false });
  assert.ok(
    discovery.appCount >= 418 && Array.isArray(discovery.apps) && discovery.apps.length >= 418,
    `Expected discoverCatalog({ includeFixtures: false }) to expose >=418 apps, got appCount=${discovery.appCount}`,
  );

  // A1: Rich taxonomy across visible listings
  const categories = new Set();
  const tags = new Set();
  const genres = new Set();
  const topics = new Set();
  for (const item of payload.listings) {
    if (typeof item.category === "string" && item.category.trim()) categories.add(item.category.trim());
    if (Array.isArray(item.tags)) for (const tag of item.tags) if (tag) tags.add(tag);
    if (Array.isArray(item.genres)) for (const g of item.genres) if (g) genres.add(g);
    if (typeof item.primaryGenre === "string" && item.primaryGenre) genres.add(item.primaryGenre);
    if (Array.isArray(item.topics)) for (const tp of item.topics) if (tp) topics.add(tp);
  }
  assert.ok(categories.size >= 15, `Expected >=15 categories, got ${categories.size}`);
  assert.ok(tags.size >= 100, `Expected >=100 distinct tags, got ${tags.size}`);
  assert.ok(genres.size >= 50, `Expected >=50 distinct genres, got ${genres.size}`);
  assert.ok(topics.size >= 20, `Expected >=20 distinct topics, got ${topics.size}`);

  // A2: Per-app usage stats fields on every listing + live open increment
  for (const item of payload.listings) {
    assert.equal(typeof item.users, "number", `listing ${item.id} missing numeric 'users' (unique users)`);
    assert.equal(typeof item.opens, "number", `listing ${item.id} missing numeric 'opens' (total opens)`);
    assert.equal(typeof item.playHours, "number", `listing ${item.id} missing numeric 'playHours'`);
    assert.equal(typeof item.replays, "number", `listing ${item.id} missing numeric 'replays'`);
    assert.ok(Number.isFinite(item.users) && item.users >= 0);
    assert.ok(Number.isFinite(item.opens) && item.opens >= 0);
    assert.ok(Number.isFinite(item.playHours) && item.playHours >= 0);
    assert.ok(Number.isFinite(item.replays) && item.replays >= 0);
  }

  const targetApp = payload.listings.find((l) => l.id === "sokoban") ?? payload.listings[0];
  const pingRes = await storeResponse(
    new Request("https://launchpad.test/try/store/api", {
      method: "POST",
      headers: {
        origin: "https://launchpad.test",
        "content-type": "application/json",
      },
      body: JSON.stringify({ op: "ping", id: targetApp.id, shard: 1 }),
    }),
    storage,
    ACTOR_USER_A,
    null,
    null,
  );
  assert.equal(pingRes.status, 200, "POST op:'ping' (authenticated app open) must succeed");
  const afterOpenRes = await storeResponse(
    new Request("https://launchpad.test/try/store/api"),
    storage,
    ACTOR_USER_A,
    null,
    null,
  );
  const afterPayload = await afterOpenRes.json();
  const updatedTarget = afterPayload.listings.find((l) => l.id === targetApp.id);
  assert.ok(
    updatedTarget.opens >= targetApp.opens + 1,
    `Expected opens for ${targetApp.id} to increment after authenticated ping`,
  );
  assert.ok(
    updatedTarget.users >= 1,
    `Expected unique users for ${targetApp.id} to be >=1 after authenticated ping`,
  );

  // A3: BM25 search & dropdown autocomplete
  const idx = buildIndex(payload.listings);
  const exactHits = search(idx, "sokoban");
  assert.ok(exactHits.length >= 1, "BM25 search('sokoban') must return matches");
  assert.equal(exactHits[0].id, "sokoban", "BM25 search('sokoban') must rank sokoban first");
  assert.ok(exactHits[0].score > 0, "BM25 hit must carry positive score");

  const genreHits = search(idx, "puzzle");
  assert.ok(genreHits.length >= 10, `BM25 search('puzzle') must return rich ranked results, got ${genreHits.length}`);
  for (let i = 1; i < genreHits.length; i += 1) {
    assert.ok(
      genreHits[i - 1].score >= genreHits[i].score,
      `BM25 results must be sorted non-increasing at index ${i}`,
    );
  }

  const auto = suggest(idx, "soko");
  assert.ok(Array.isArray(auto.apps) && auto.apps.length >= 1, "suggest('soko') must return autocomplete app hits");
  assert.equal(auto.apps[0].id, "sokoban", "suggest('soko') must suggest 'sokoban'");
  assert.ok(Array.isArray(auto.filters), "suggest('soko') must return filter suggestions array");
});

// ===========================================================================
// 2. Finding #1 + Pass-1 A4 — CI Deploy Unblock (`missile-command` shadowing)
//    & Workers AI Binding
// ===========================================================================

test("Finding #1 + Pass-1 A4: missile-command Game.roc has zero local 'falling' shadowing in square & wrangler enables Workers AI", () => {
  // Oracle: PROJECT_R8.md Finding #1 (missile-command/game/Game.roc:486 shadowing) & Pass-1 A4 (wrangler AI binding).
  const rocSrc = readRepoText("pkgs/id/apps/missile-command/game/Game.roc");
  const squareBlock = extractRocFunctionBlock(rocSrc, "square");

  assert.equal(
    /\bfalling\s*=/.test(squareBlock),
    false,
    "Finding #1: missile-command/game/Game.roc `square` must NOT shadow top-level `falling` with a local `falling =` binding",
  );
  assert.equal(
    /\bList\.len\(\s*falling\s*\)/.test(squareBlock),
    false,
    "Finding #1: `square` must not reference shadowed local `falling`",
  );
  assert.match(
    rocSrc,
    /^falling\s*:\s*I64,\s*I64\s*->\s*Warhead/m,
    "Top-level `falling : I64, I64 -> Warhead` helper must remain intact",
  );

  // If `roc` CLI is installed, verify `roc test` succeeds cleanly on main.roc (all 136 tests)
  const rocCheck = spawnSync("roc", ["test", "pkgs/id/apps/missile-command/game/main.roc"], {
    cwd: WT_ROOT,
    encoding: "utf8",
    timeout: 60_000,
  });
  if (!rocCheck.error || rocCheck.error.code !== "ENOENT") {
    assert.equal(
      rocCheck.status,
      0,
      `roc test missile-command/game/main.roc failed (exit ${rocCheck.status}):\n${rocCheck.stderr || rocCheck.stdout}`,
    );
  }

  // Pass-1 A4: Workers AI binding enabled in wrangler.launchpad.jsonc
  const wrangler = parseWranglerLaunchpadJsonc();
  assert.deepEqual(
    wrangler.ai,
    { binding: "AI" },
    'Pass-1 A4: wrangler.launchpad.jsonc must enable `"ai": { "binding": "AI" }`',
  );
});

// ===========================================================================
// 3. Finding #2 + Pass-1 D5 — Live Runtime `compileService` Wiring,
//    Roc `id.roc.source-plan/v1` Proof Admission & In-Runtime `.wat` Compile
// ===========================================================================

test("Finding #2a + Pass-1 D5: createLiveCompileService contract and src/public.ts compileService wiring", async () => {
  // Oracle: PROJECT_R8.md Interface Contract #2 (`src/compile-service.mjs` <-> `src/public.ts`).
  const { createLiveCompileService } = await requireModule("src/compile-service.mjs", [
    "createLiveCompileService",
  ]);

  assert.equal(createLiveCompileService({}), null, "createLiveCompileService({}) must return null when unconfigured");
  assert.equal(createLiveCompileService(undefined), null, "createLiveCompileService(undefined) must return null");
  assert.equal(
    createLiveCompileService({ COMPILE_BUILDER_PUBLIC_KEY: "not-a-64-hex-key" }),
    null,
    "createLiveCompileService must fail closed (return null) on malformed builder public key",
  );

  const keypair = createEd25519Keypair();
  const svc = createLiveCompileService({ COMPILE_BUILDER_PUBLIC_KEY: keypair.publicKeyHex });
  assert.ok(svc && typeof svc === "object", "createLiveCompileService with valid 64-hex key must return service object");
  assert.equal(svc.builder, keypair.publicKeyHex, "service.builder must equal configured 64-hex Ed25519 public key");

  // Verify src/public.ts wires compileService into storeResponse(...)
  const publicTs = readRepoText("pkgs/id-explorer/src/public.ts");
  assert.match(
    publicTs,
    /compile-service\.mjs/,
    "Finding #2: src/public.ts must import createLiveCompileService from ./compile-service.mjs",
  );
  const storeCall = extractCallExpression(publicTs, "storeResponse");
  assert.ok(storeCall, "Expected storeResponse(...) invocation in src/public.ts");
  assert.match(
    storeCall,
    /\bcompileService\s*(?::|,|\})/,
    "Finding #2: src/public.ts must pass compileService into storeResponse(...) options",
  );
});

test("Finding #2b + Pass-1 D5: source-compile admits Ed25519-signed id.roc.source-plan/v1 buildProof over live HTTP inline-files flow", async () => {
  // Oracle: PROJECT_R8.md Finding #2 (live HTTP Roc proof admission without R2 authorizedFile).
  const sourceCompileMod = await requireModule("src/source-compile.mjs", ["compileSource"]);
  const { compileSource } = sourceCompileMod;

  const keypair = createEd25519Keypair();
  const rocFiles = [
    {
      path: "apps/r8demo/web/main.roc",
      content: 'app [program] { pf: platform "../../../examples/roc-web-wasm/platform.roc" }\nprogram = 1\n',
    },
  ];
  const licenseFiles = [
    {
      filename: "LICENSE-MIT",
      content: "MIT License\n\nCopyright (c) 2026 R8 Test\n",
      spdxId: "MIT",
    },
  ];

  // Step 1: Request plan without buildProof -> deterministic id.roc.source-plan/v1
  const planRes = await compileSource({
    targetKind: "roc",
    profile: "roc-web-wasm",
    files: rocFiles,
    spdx: "MIT",
    licenseFiles,
    service: { builder: keypair.publicKeyHex },
  });
  assert.equal(planRes.ok, false);
  assert.equal(planRes.status, "isolated-build-required");
  assert.equal(planRes.buildPlan?.schema, "id.roc.source-plan/v1");
  assert.equal(typeof planRes.buildPlan?.planKey, "string");

  // Step 2: Sign proof with isolated builder Ed25519 key and submit inline-files (NO service.authorizedFile)
  const wasmBytes = buildMinimalWasm4Cart({ scoreValue: 9, writeDisk: false });
  const at = Date.now();
  const record =
    typeof sourceCompileMod.buildRocSourcePlanProofStatement === "function"
      ? await sourceCompileMod.buildRocSourcePlanProofStatement(planRes.buildPlan, wasmBytes, at)
      : JSON.stringify({
          schema: "id.roc.source-plan/v1",
          planKey: planRes.buildPlan.planKey,
          profile: planRes.buildPlan.profile,
          artifactSha256: sha256Hex(wasmBytes),
          sizeBytes: wasmBytes.byteLength,
          at,
        });
  const signature = keypair.sign(record);

  const admitted = await compileSource({
    targetKind: "roc",
    profile: "roc-web-wasm",
    files: rocFiles,
    spdx: "MIT",
    licenseFiles,
    service: { builder: keypair.publicKeyHex },
    buildProof: { record, signature, bytes: wasmBytes },
  });
  assert.equal(
    admitted.ok,
    true,
    `Finding #2: Ed25519-signed id.roc.source-plan/v1 buildProof must be admitted over inline-files HTTP flow (got status=${admitted.status})`,
  );
  assert.equal(admitted.status, "compiled");
  assert.equal(admitted.compilerMode, "isolated-proof");
  assert.ok(admitted.artifactBytes instanceof Uint8Array && admitted.artifactBytes.byteLength === wasmBytes.byteLength);
  assert.deepEqual([...admitted.artifactBytes.subarray(0, 8)], WASM_MAGIC_HEADER);

  // Step 3: Fail closed on tampered signature
  const tamperedSig = (signature[0] === "0" ? "1" : "0") + signature.slice(1);
  await assert.rejects(
    () =>
      compileSource({
        targetKind: "roc",
        profile: "roc-web-wasm",
        files: rocFiles,
        spdx: "MIT",
        licenseFiles,
        service: { builder: keypair.publicKeyHex },
        buildProof: { record, signature: tamperedSig, bytes: wasmBytes },
      }),
    (err) => err?.status === 400,
    "Tampered Ed25519 signature on id.roc.source-plan/v1 buildProof must fail closed with HTTP 400",
  );
});

test("Finding #2c + Pass-1 D5: platforms/cartridge-compiler.mjs compiles .wat source in-runtime for wasm4 producing valid \\0asm bytes", async () => {
  // Oracle: PROJECT_R8.md Finding #2 (clean-room in-runtime .wat compiler for wasm4).
  const { compileCartridgeSource } = await requireModule("platforms/cartridge-compiler.mjs", [
    "compileCartridgeSource",
  ]);
  const wat = buildMinimalWatSource({ system: "wasm4", pixelByte: 0x55 });

  const compiled = await compileCartridgeSource({
    systemId: "wasm4",
    files: [{ path: "main.wat", content: wat }],
    entry: "main.wat",
  });

  assert.equal(
    compiled.ok,
    true,
    `Finding #2: compileCartridgeSource(wasm4, .wat) must compile in-runtime (got code=${compiled.code}, reason=${compiled.reason})`,
  );
  assert.ok(compiled.artifactBytes instanceof Uint8Array, "Compiled .wat artifact must be Uint8Array");
  assert.ok(compiled.artifactBytes.byteLength >= 8, "Compiled .wat artifact must be >= 8 bytes");
  assert.deepEqual(
    [...compiled.artifactBytes.subarray(0, 8)],
    WASM_MAGIC_HEADER,
    "Compiled .wat output must start with valid WebAssembly 1.0 magic header (\\0asm\\x01\\0\\0\\0)",
  );
  // Compiled bytes must be structurally valid WebAssembly (compiles in Node V8)
  assert.doesNotThrow(
    () => new WebAssembly.Module(compiled.artifactBytes),
    "Compiled .wat bytes must pass WebAssembly.Module validation",
  );
});

// ===========================================================================
// 4. Finding #3 + Pass-1 A5 — Atlas Search Service Binding (`PM_SEARCH_DOOR_SVC`)
// ===========================================================================

test("Finding #3a + Pass-1 A5: wrangler.launchpad.jsonc binds PM_SEARCH_DOOR_SVC to pm-search-door LaunchpadSearch", () => {
  // Oracle: PROJECT_R8.md Finding #3 & docs/atlas-door-transport.md.
  const wrangler = parseWranglerLaunchpadJsonc();
  assert.ok(
    Array.isArray(wrangler.services),
    'Finding #3: wrangler.launchpad.jsonc must declare a top-level "services" array',
  );
  const binding = wrangler.services.find((s) => s?.binding === "PM_SEARCH_DOOR_SVC");
  assert.deepEqual(
    binding,
    {
      binding: "PM_SEARCH_DOOR_SVC",
      service: "pm-search-door",
      entrypoint: "LaunchpadSearch",
    },
    'Finding #3: wrangler.launchpad.jsonc "services" must include { binding: "PM_SEARCH_DOOR_SVC", service: "pm-search-door", entrypoint: "LaunchpadSearch" }',
  );
});

test("Finding #3b + Pass-1 A5: atlasSearchResponse routes through PM_SEARCH_DOOR_SVC with ATLAS_DOOR_TOKEN and returns HTTP 200 merged results", async () => {
  // Oracle: ORIGINAL_REQUEST.md Pass-1 A5 + src/store.mjs atlasSearchResponse contract.
  const { atlasSearchResponse } = await requireModule("src/store.mjs", ["atlasSearchResponse"]);

  const doorToken = "launchpad-door-test-token-0123456789abcdef";
  const seenCalls = [];
  const mockEnv = {
    ATLAS_DOOR_TOKEN: doorToken,
    PM_SEARCH_DOOR_SVC: {
      async fetch(url, init) {
        const reqBody = JSON.parse(String(init?.body ?? "{}"));
        seenCalls.push({ url, headers: init?.headers, body: reqBody });
        return Response.json(
          {
            launchpadUser: reqBody.launchpad_user,
            query: reqBody.query,
            groups: [
              {
                source: "atlas-live",
                status: "ok",
                results: [
                  {
                    title: "Sokoban Design Notes",
                    snippet: "Warehouse puzzle mechanics and deadlock detector",
                    url: "https://id-launchpad.developing-today.workers.dev/try/player/?app=sokoban",
                    score: 0.94,
                  },
                  {
                    title: "Arcade Cabinet Guide",
                    snippet: "Flocking placement and Super Warehouse overview",
                    url: "https://id-launchpad.developing-today.workers.dev/try/super/",
                    score: 0.81,
                  },
                ],
              },
            ],
          },
          { status: 200 },
        );
      },
    },
  };

  const res = await atlasSearchResponse(
    new Request("https://launchpad.test/try/store/api/atlas?q=sokoban&limit=5"),
    mockEnv,
    ACTOR_USER_A,
  );
  assert.equal(res.status, 200, "Atlas search with PM_SEARCH_DOOR_SVC + ATLAS_DOOR_TOKEN must return HTTP 200");
  const data = await res.json();
  assert.equal(data.source, "atlas-live");
  assert.equal(data.results.length, 2, "Atlas search must return merged upstream results");
  assert.equal(data.results[0].title, "Sokoban Design Notes");
  assert.equal(data.results[1].title, "Arcade Cabinet Guide");

  assert.equal(seenCalls.length, 1, "PM_SEARCH_DOOR_SVC.fetch must be invoked exactly once");
  assert.equal(seenCalls[0].url, "https://pm-search-door.internal/search");
  assert.equal(seenCalls[0].headers?.authorization, `Bearer ${doorToken}`);
  assert.equal(seenCalls[0].body.launchpad_user, ACTOR_USER_A.id);
  assert.equal(seenCalls[0].body.query, "sokoban");

  // Fail-closed 503 when unbound
  const unboundRes = await atlasSearchResponse(
    new Request("https://launchpad.test/try/store/api/atlas?q=sokoban"),
    {},
    ACTOR_USER_A,
  );
  assert.equal(unboundRes.status, 503, "Atlas search must fail closed with HTTP 503 when unbound");
});

// ===========================================================================
// 5. Finding #4 + Pass-1 D6 — CI Deploy Provenance Persisted to Live D1/R2
// ===========================================================================

test("Finding #4a + Pass-1 D6: build-deploy-provenance.mjs produces id.graph-pack/v2 binary pack and complete provenance JSON summary", async (t) => {
  // Oracle: PROJECT_R8.md Finding #4 & Interface Contract #3.
  const scriptPath = requireFile("pkgs/id-explorer/scripts/build-deploy-provenance.mjs");
  const { unpack } = await requireModule("graph/pack.mjs", ["unpack"]);
  const { licenseFileNode, spdxLicenseNode } = await requireModule("src/provenance-graph.mjs", [
    "licenseFileNode",
    "spdxLicenseNode",
  ]);

  const workDir = mkdtempSync(join(tmpdir(), "r8-deploy-prov-"));
  t.after(() => rmSync(workDir, { recursive: true, force: true }));

  const outPack = join(workDir, "deploy.pack");
  const outJson = join(workDir, "deploy.json");

  const run = spawnSync(
    process.execPath,
    [
      scriptPath,
      "--commit",
      VALID_COMMIT_SHA,
      "--dt-repo-url",
      DT_REPO_URL,
      "--out-pack",
      outPack,
      "--out-json",
      outJson,
    ],
    {
      cwd: ID_EXPLORER_DIR,
      encoding: "utf8",
      timeout: 30_000,
    },
  );
  assert.equal(
    run.status,
    0,
    `build-deploy-provenance.mjs exited ${run.status}: stderr=${run.stderr} stdout=${run.stdout}`,
  );
  assert.ok(existsSync(outPack), "build-deploy-provenance.mjs must write --out-pack binary pack");
  assert.ok(existsSync(outJson), "build-deploy-provenance.mjs must write --out-json summary");

  const packBytes = new Uint8Array(readFileSync(outPack));
  assert.ok(packBytes.byteLength > 0, "Deploy provenance pack must be non-empty");
  const unpacked = unpack(packBytes);
  assert.ok(unpacked.objects.size > 0, "Unpacked id.graph-pack/v2 must contain graph objects");
  assert.ok(unpacked.blobs.size >= 3, "Unpacked pack must contain record and license file blobs");

  const summary = JSON.parse(readFileSync(outJson, "utf8"));
  const ids = summary.ids;
  assert.ok(ids && typeof ids === "object", "JSON summary must contain an `ids` object");
  for (const key of ["repoId", "githubRepoId", "dtRepoId", "commitId", "deployId"]) {
    assert.equal(typeof ids[key], "string", `summary.ids.${key} must be a non-empty string`);
    assert.ok(ids[key].length > 0, `summary.ids.${key} must be non-empty`);
  }

  // Verify SPDX nodes for MIT and Apache-2.0 exist in both summary.ids.spdxIds and unpacked.objects
  const mitSpdx = spdxLicenseNode("MIT");
  const apacheSpdx = spdxLicenseNode("Apache-2.0");
  for (const [spdxName, spdxNode] of [
    ["MIT", mitSpdx],
    ["Apache-2.0", apacheSpdx],
  ]) {
    assert.ok(
      unpacked.objects.has(spdxNode.id),
      `Unpacked deploy.pack must contain id.spdx-license/v1 object for ${spdxName} (${spdxNode.id})`,
    );
    const spdxCovered = Array.isArray(ids.spdxIds)
      ? ids.spdxIds.includes(spdxNode.id) || ids.spdxIds.includes(spdxName)
      : ids.spdxIds && typeof ids.spdxIds === "object"
        ? ids.spdxIds[spdxName] === spdxNode.id ||
          Object.values(ids.spdxIds).includes(spdxNode.id) ||
          Object.hasOwn(ids.spdxIds, spdxName)
        : false;
    assert.ok(
      spdxCovered,
      `summary.ids.spdxIds must cover ${spdxName} (${spdxNode.id}), got ${JSON.stringify(ids.spdxIds)}`,
    );
  }

  // Compute actual content-addressed descriptor IDs, BLAKE3 blob hashes, and SHA-256 content hashes
  // for repo LICENSE-MIT, LICENSE-APACHE-2.0, and NOTICE. `id.license-file/v1` nodes are content-addressed
  // without filenames so identical files (e.g. LICENSE-MIT and NOTICE) deduplicate cleanly.
  const repoLicenses = ["LICENSE-MIT", "LICENSE-APACHE-2.0", "NOTICE"].map((filename) => {
    const rawBytes = new Uint8Array(readFileSync(requireFile(filename)));
    const node = licenseFileNode(rawBytes);
    return {
      filename,
      id: node.id,
      blobHash: node.hash,
      sha256: sha256Hex(rawBytes),
    };
  });

  const reportedLicenseIds = new Set();
  const reportedLicenseHashes = new Set();
  if (Array.isArray(ids.licenseFileIds)) {
    for (const entry of ids.licenseFileIds) {
      if (typeof entry === "string") {
        reportedLicenseIds.add(entry);
        reportedLicenseHashes.add(entry);
      } else if (entry && typeof entry === "object") {
        if (typeof entry.id === "string") reportedLicenseIds.add(entry.id);
        if (typeof entry.hash === "string") reportedLicenseHashes.add(entry.hash);
        if (typeof entry.sha256 === "string") reportedLicenseHashes.add(entry.sha256);
      }
    }
  } else if (ids.licenseFileIds && typeof ids.licenseFileIds === "object") {
    for (const [k, v] of Object.entries(ids.licenseFileIds)) {
      if (typeof v === "string") {
        reportedLicenseIds.add(v);
        reportedLicenseHashes.add(v);
      } else if (v && typeof v === "object") {
        if (typeof v.id === "string") reportedLicenseIds.add(v.id);
        if (typeof v.hash === "string") reportedLicenseHashes.add(v.hash);
        if (typeof v.sha256 === "string") reportedLicenseHashes.add(v.sha256);
      }
      if (/^[0-9a-f]{64}$/.test(k)) reportedLicenseIds.add(k);
    }
  }

  for (const lic of repoLicenses) {
    assert.ok(
      reportedLicenseIds.has(lic.id) ||
        reportedLicenseHashes.has(lic.blobHash) ||
        reportedLicenseHashes.has(lic.sha256),
      `summary.ids.licenseFileIds must include content-addressed entry for ${lic.filename} (id=${lic.id}, blobHash=${lic.blobHash})`,
    );
    const obj = unpacked.objects.get(lic.id);
    assert.ok(
      obj && obj.label === "id.license-file/v1" && obj.hash === lic.blobHash,
      `Unpacked deploy.pack objects must contain id.license-file/v1 descriptor for ${lic.filename} (${lic.id})`,
    );
    const blobBytes = unpacked.blobs.get(lic.blobHash);
    assert.ok(
      blobBytes instanceof Uint8Array,
      `Unpacked deploy.pack blobs must contain blob ${lic.blobHash} for ${lic.filename}`,
    );
    assert.equal(
      sha256Hex(blobBytes),
      lic.sha256,
      `Unpacked deploy.pack blob for ${lic.filename} must match repo file SHA-256 (${lic.sha256})`,
    );
  }

  // Confirm identical repo license files (e.g. LICENSE-MIT and NOTICE) deduplicate to the same content-addressed node
  const mitLic = repoLicenses.find((l) => l.filename === "LICENSE-MIT");
  const noticeLic = repoLicenses.find((l) => l.filename === "NOTICE");
  if (mitLic.sha256 === noticeLic.sha256) {
    assert.equal(
      mitLic.id,
      noticeLic.id,
      "Identical LICENSE-MIT and NOTICE bytes must deduplicate to the same id.license-file/v1 descriptor ID",
    );
    assert.equal(
      mitLic.blobHash,
      noticeLic.blobHash,
      "Identical LICENSE-MIT and NOTICE bytes must deduplicate to the same blob hash",
    );
  }
});

test("Finding #4b + Pass-1 D6: src/public.ts exposes GET /try/provenance/deploy and id-explorer-deploy.yml wires provenance persistence safely", () => {
  // Oracle: PROJECT_R8.md Finding #4 + launchpad-release.test.mjs ordering invariant.
  const publicTs = readRepoText("pkgs/id-explorer/src/public.ts");
  assert.match(
    publicTs,
    /\/try\/provenance\/deploy/,
    "Finding #4: src/public.ts must expose GET /try/provenance/deploy route",
  );
  assert.match(
    publicTs,
    /ingestProvenanceGraph/,
    "Finding #4: src/public.ts must persist deploy provenance via ingestProvenanceGraph into D1/R2",
  );

  const workflow = readRepoText(".github/workflows/id-explorer-deploy.yml");
  const buildProvIdx = workflow.indexOf("build-deploy-provenance.mjs");
  const launchpadIdIdx = workflow.indexOf("id: launchpad");
  const censusIdx =
    launchpadIdIdx !== -1
      ? workflow.indexOf("node release-census.mjs", launchpadIdIdx)
      : workflow.indexOf("node release-census.mjs");
  const liveVerifyIdx =
    censusIdx !== -1
      ? workflow.indexOf("/try/provenance/deploy", censusIdx)
      : workflow.indexOf("/try/provenance/deploy");

  assert.ok(
    buildProvIdx !== -1,
    "Finding #4: .github/workflows/id-explorer-deploy.yml must invoke scripts/build-deploy-provenance.mjs",
  );
  assert.ok(launchpadIdIdx !== -1, "Expected `id: launchpad` step in id-explorer-deploy.yml");
  assert.ok(
    buildProvIdx < launchpadIdIdx,
    "Finding #4: build-deploy-provenance.mjs must run BEFORE `id: launchpad` wrangler deploy",
  );

  // Verify `node release-census.mjs` step remains immediately after `id: launchpad`
  assert.ok(censusIdx > launchpadIdIdx, "node release-census.mjs must run after id: launchpad");
  const betweenLaunchpadAndCensus = workflow.slice(launchpadIdIdx, censusIdx);
  const stepBoundariesBetween = (betweenLaunchpadAndCensus.match(/^\s*-\s+name:/gm) || []).length;
  assert.equal(
    stepBoundariesBetween,
    1,
    `node release-census.mjs must remain the IMMEDIATELY next step after id: launchpad (found ${stepBoundariesBetween} step headers between them)`,
  );

  // Verify live provenance check hits /try/provenance/deploy and checks `persisted`
  assert.ok(
    liveVerifyIdx > censusIdx,
    "Finding #4: workflow must verify live /try/provenance/deploy after release-census.mjs",
  );
  const postVerifySlice = workflow.slice(liveVerifyIdx, liveVerifyIdx + 2000);
  assert.match(
    postVerifySlice,
    /persisted/,
    "Finding #4: workflow live /try/provenance/deploy check must assert persisted === true",
  );
});

// ===========================================================================
// 6. Finding #5 + Pass-1 E2 — Pure-ESM WebAssembly 1.0 Interpreter &
//    `wasm4`/`microw8` Verification in `workerd`
// ===========================================================================

test("Finding #5a + Pass-1 E2: pure-ESM WebAssembly 1.0 interpreter executes WASM-4 cart deterministically and traps on infinite loop & OOB memory", async () => {
  // Oracle: PROJECT_R8.md Interface Contract #1 (`platforms/wasm-interpreter.mjs`).
  const { instantiateWasmInterpreted } = await requireModule("platforms/wasm-interpreter.mjs", [
    "instantiateWasmInterpreted",
  ]);

  const cartBytes = buildMinimalWasm4Cart({ scoreValue: 77, writeDisk: true });
  const sharedBuf = new ArrayBuffer(65536);
  const memView = new Uint8Array(sharedBuf);
  const memDataView = new DataView(sharedBuf);
  const mockMemory = {
    buffer: sharedBuf,
    grow() {
      return -1;
    },
  };
  const diskWrites = [];
  const imports = {
    env: {
      memory: mockMemory,
      diskw(ptr, size) {
        diskWrites.push({ ptr, size, slice: memView.slice(ptr, ptr + size) });
        return size;
      },
    },
  };

  const instantiated = instantiateWasmInterpreted(cartBytes, imports, {
    maxMemoryPages: 1,
    fuel: 1_000_000,
  });
  assert.ok(instantiated?.instance?.exports, "instantiateWasmInterpreted must return { instance: { exports }, memory }");
  assert.equal(typeof instantiated.instance.exports.update, "function", "WASM-4 cart must export update()");
  assert.ok(
    instantiated.memory?.buffer instanceof ArrayBuffer,
    "Interpreted instance memory.buffer must be an ArrayBuffer",
  );

  instantiated.instance.exports.update();

  const outBytes = new Uint8Array(instantiated.memory.buffer);
  const outDv = new DataView(instantiated.memory.buffer);
  assert.equal(outBytes[0x00a0], 0x55, "WASM-4 update() must draw framebuffer byte 0x55 at 0x00A0");
  assert.equal(outDv.getInt32(0x2000, true), 77, "WASM-4 update() must write i32 LE score 77 at 0x2000");
  assert.equal(diskWrites.length, 1, "WASM-4 update() must invoke imported env.diskw once");
  assert.equal(diskWrites[0].ptr, 0x2000);
  assert.equal(diskWrites[0].size, 4);
  assert.equal(memDataView.getInt32(0x2000, true), 77);

  // Fuel-exhaustion safety trap on infinite loop
  const loopInst = instantiateWasmInterpreted(buildMinimalWasmLoopCart(), {}, { fuel: 500 });
  assert.throws(
    () => loopInst.instance.exports.run(),
    "Interpreter must trap deterministically on infinite loop when fuel is exhausted",
  );

  // Out-of-bounds linear memory load trap
  const oobInst = instantiateWasmInterpreted(buildMinimalWasmOobCart(), {}, { fuel: 100_000 });
  assert.throws(
    () => oobInst.instance.exports.run(),
    "Interpreter must trap deterministically on out-of-bounds linear memory access",
  );
});

test("Finding #5b + Pass-1 E2: verifyVmRun verifies wasm4 & microw8 with allowDynamicWasm:false (simulated workerd) bit-identically to native WebAssembly", async () => {
  // Oracle: PROJECT_R8.md Finding #5 (no requires_container_verifier in prod workerd; bit-identical finalStateHash & score + verifiable Ed25519 receipt).
  const { verifyVmRun } = await requireModule("src/vm-score-verifier.mjs", ["verifyVmRun"]);
  const { createRecordedAdapter, encodeVmReplayToRunFrames } = await requireModule("platforms/vm-replay.mjs", [
    "createRecordedAdapter",
    "encodeVmReplayToRunFrames",
  ]);
  const { createAdapter: createWasm4Adapter } = await requireModule("platforms/adapters/wasm4.mjs", [
    "createAdapter",
  ]);
  const { createAdapter: createMicrow8Adapter } = await requireModule("platforms/adapters/microw8.mjs", [
    "createAdapter",
  ]);
  const { verifyPeerReceipt } = await requireModule("player/club/score-proof.mjs", ["verifyPeerReceipt"]);
  const { canonicalRunJson } = await requireModule("../id/examples/roc-web-wasm/web/live-session.mjs", [
    "canonicalRunJson",
  ]);

  const runEnv = await createEd25519RunEnv("https://launchpad.test");
  const keyInfo = await runEnv.runKey();

  for (const [systemId, factory, fixtureRel] of [
    ["wasm4", createWasm4Adapter, "wasm4/beacon.wasm"],
    ["microw8", createMicrow8Adapter, "microw8/beacon.wasm"],
  ]) {
    const romBytes = loadFixtureBytes(fixtureRel);
    const rawAdapter = factory();
    const recorded = createRecordedAdapter(rawAdapter, {
      systemId,
      profileId: rawAdapter.describe().profileId,
      cartridgeSha256: sha256Hex(romBytes),
      keyframeInterval: 1,
    });
    let encoded;
    try {
      assert.equal(recorded.load(romBytes).ok, true, `${systemId} fixture must load cleanly`);
      recorded.runFrame();
      recorded.runFrame();
      recorded.runFrame();
      encoded = encodeVmReplayToRunFrames(recorded.getReplayRecording(), {
        appId: `${systemId}-beacon`,
        modeRoot: "system",
      });
    } finally {
      recorded.dispose?.();
    }

    // Native Node WebAssembly baseline
    const nativeRes = await verifyVmRun({
      env: runEnv,
      header: encoded.header,
      frames: encoded.frames,
      romBytes,
      allowDynamicWasm: true,
    });
    assert.equal(nativeRes.ok, true, `Native Node verifyVmRun(${systemId}) failed: ${JSON.stringify(nativeRes)}`);

    // Simulated production workerd: allowDynamicWasm: false, NO CONTAINER_VERIFIER
    const workerdRes = await verifyVmRun({
      env: runEnv,
      header: encoded.header,
      frames: encoded.frames,
      romBytes,
      allowDynamicWasm: false,
    });
    assert.equal(
      workerdRes.ok,
      true,
      `Finding #5: verifyVmRun(${systemId}) with allowDynamicWasm:false must SUCCEED via pure-ESM interpreter (got status=${workerdRes.status}, reason=${workerdRes.reason})`,
    );
    assert.notEqual(
      workerdRes.status,
      "requires_container_verifier",
      `Finding #5: ${systemId} must not fail with requires_container_verifier when interpreter fallback is enabled`,
    );
    assert.ok(workerdRes.receipt, `Finding #5: ${systemId} workerd verification must mint an Ed25519 receipt`);
    assert.equal(
      await verifyPeerReceipt(workerdRes.receipt, keyInfo.publicKey, canonicalRunJson),
      true,
      `Finding #5: ${systemId} receipt signature must verify against issuer public key`,
    );
    assert.equal(
      workerdRes.finalStateHash,
      nativeRes.finalStateHash,
      `Finding #5: ${systemId} interpreted finalStateHash must be bit-identical to native Node WebAssembly`,
    );
    assert.equal(
      workerdRes.score,
      nativeRes.score,
      `Finding #5: ${systemId} interpreted score must be bit-identical to native Node WebAssembly`,
    );
  }
});

// ===========================================================================
// 7. Finding #6 + Pass-1 D1 & D6 — >1 MiB R2 `PUT` Upload: `extraProvenance`,
//    O(1) Provenance Graph Persistence, Cartridge `launch` Hydration & Sync
// ===========================================================================

test("Finding #6a + Pass-1 D1 & D6: store/publish.mjs forwards extraProvenance on >1 MiB prepare and src/public.ts triggers SuperWorld sync on PUT", () => {
  // Oracle: PROJECT_R8.md Finding #6 (client publish.mjs:864 & worker public.ts:933-942).
  const publishSrc = readRepoText("pkgs/id-explorer/store/publish.mjs");
  const prepareCallMatch = publishSrc.match(/submit\(\s*\{\s*op:\s*["']prepare["'][\s\S]{0,240}?\}\s*\)/);
  assert.ok(prepareCallMatch, 'Expected `submit({ op: "prepare", ... })` in store/publish.mjs');
  assert.match(
    prepareCallMatch[0],
    /\.\.\.extraProvenance/,
    'Finding #6: store/publish.mjs must spread `...extraProvenance` into `submit({ op: "prepare", ... })` on >1 MiB uploads',
  );

  // Verify src/public.ts triggers SuperWorld /internal/cabinets/sync on PUT /try/store/api
  const publicTs = readRepoText("pkgs/id-explorer/src/public.ts");
  const syncWindowStart = publicTs.indexOf("pendingSyncOp");
  assert.ok(syncWindowStart !== -1, "Expected pendingSyncOp logic in src/public.ts");
  const syncSlice = publicTs.slice(Math.max(0, syncWindowStart - 100), syncWindowStart + 1800);
  assert.match(
    syncSlice,
    /request\.method\s*===\s*["']PUT["']/,
    'Finding #6: src/public.ts must trigger SuperWorld /internal/cabinets/sync on successful `PUT` /try/store/api uploads (not only `POST`)',
  );
});

test("Finding #6b + Pass-1 D1 & D6: E2E >1 MiB POST op:'prepare' + PUT /try/store/api persists O(1) id.r2-package-artifact/v1 provenance, hydrates cartridge launch, and places cabinet", async (t) => {
  // Oracle: PROJECT_R8.md Finding #6 & Interface Contract #4.
  const { storeResponse, storeCatalog } = await requireModule("src/store.mjs", [
    "storeResponse",
    "storeCatalog",
  ]);

  const storage = createMockStorage();
  const packagesBucket = createMockR2Bucket();
  const graphDb = createMockD1Database();
  const graphBlobs = createMockR2Bucket();
  t.after(() => {
    storage.close();
    graphDb.close();
  });

  // Synthetic 1,200,000-byte NES cartridge payload (> 1 MiB)
  const payloadSize = 1_200_000;
  const payload = new Uint8Array(payloadSize);
  // Valid iNES magic header "NES\x1A" + deterministic body pattern
  payload[0] = 0x4e;
  payload[1] = 0x45;
  payload[2] = 0x53;
  payload[3] = 0x1a;
  payload[4] = 2; // 32 KiB PRG
  payload[5] = 1; // 8 KiB CHR
  for (let i = 16; i < payloadSize; i += 4096) payload[i] = (i >>> 12) & 0xff;
  const payloadSha256 = sha256Hex(payload);

  const listing = {
    namespace: ACTOR_USER_A.id,
    name: "big-nes-e2e-cart",
    title: "Big NES E2E Cart",
    description: "Synthetic >1 MiB NES cartridge verifying R2 PUT provenance, launch hydration, and warehouse cabinet creation.",
    version: "1.0.0",
    kind: "cartridge",
    systemId: "nes",
    spdx: "MIT",
    licenseState: "declared",
    cartridgeSha256: payloadSha256,
    topology: "local",
    platforms: ["Web"],
    primaryGenre: "action",
  };

  // Step 1: POST op: "prepare" with provenance fields
  const prepareReq = new Request("https://launchpad.test/try/store/api", {
    method: "POST",
    headers: {
      origin: "https://launchpad.test",
      "content-type": "application/json",
    },
    body: JSON.stringify({
      op: "prepare",
      listing,
      filename: "big-nes-e2e-cart.nes",
      size: payloadSize,
      sha256: payloadSha256,
      spdx: "MIT",
      licenseFiles: [
        {
          filename: "LICENSE",
          content: "MIT License\n\nCopyright (c) 2026 Big NES E2E Author\n",
          spdxId: "MIT",
        },
      ],
      repo: { fullName: "test-org/big-nes-e2e-cart" },
      commit: VALID_COMMIT_SHA,
    }),
  });
  const prepareRes = await storeResponse(prepareReq, storage, ACTOR_USER_A, null, packagesBucket, {
    graph: graphDb,
    graphBlobs,
  });
  assert.equal(prepareRes.status, 200, `POST op:'prepare' failed: ${prepareRes.status}`);
  const prepareBody = await prepareRes.json();
  assert.equal(typeof prepareBody.upload, "string", "prepare must return upload UUID token");
  assert.equal(prepareBody.upload.length, 36, "upload token must be a 36-char UUID");

  // Step 2: PUT /try/store/api?upload=<uuid> streaming payload to R2
  const putReq = new Request(`https://launchpad.test/try/store/api?upload=${encodeURIComponent(prepareBody.upload)}`, {
    method: "PUT",
    headers: {
      origin: "https://launchpad.test",
      "content-type": "application/octet-stream",
      "content-length": String(payloadSize),
    },
    body: payload,
  });
  const putRes = await storeResponse(putReq, storage, ACTOR_USER_A, null, packagesBucket, {
    graph: graphDb,
    graphBlobs,
  });
  assert.equal(putRes.status, 200, `PUT /try/store/api?upload=<uuid> must return HTTP 200 (got ${putRes.status})`);
  const putBody = await putRes.json();
  assert.equal(typeof putBody.id, "string", "PUT response must include published listing id");

  // Assert O(1) provenance graph persisted to D1/R2
  assert.equal(
    putBody.provenance?.graphPersisted,
    true,
    `Finding #6: >1 MiB PUT upload must persist provenance graph (got provenance=${JSON.stringify(putBody.provenance)})`,
  );
  const { results: d1Objects } = await graphDb.prepare("SELECT id, body FROM objects").all();
  assert.ok(d1Objects.length > 0, "Expected persisted provenance objects in D1 `objects` table");
  const hasR2ArtifactNode = d1Objects.some((row) => String(row.body || "").includes("id.r2-package-artifact/v1"));
  assert.equal(
    hasR2ArtifactNode,
    true,
    "Finding #6: D1 provenance graph must contain an O(1) `id.r2-package-artifact/v1` node for >1 MiB R2 uploads",
  );

  // Assert cartridge launch metadata hydrated
  assert.equal(
    typeof putBody.launch,
    "string",
    `Finding #6: >1 MiB cartridge PUT response must hydrate 'launch' URL (got ${JSON.stringify(putBody.launch)})`,
  );
  assert.match(
    putBody.launch,
    /\/try\/system\/nes\/?(?:\?|$)/,
    `Expected hydrated NES cartridge launch URL (/try/system/nes/...), got ${putBody.launch}`,
  );

  // Assert Catalog auto-placed a warehouse cabinet
  const catalog = storeCatalog(storage);
  const placement = catalog.getPlacement(putBody.id);
  assert.ok(placement && placement.slot && placement.worldPos, "Catalog must auto-place a warehouse cabinet on >1 MiB PUT publish");
});

// ===========================================================================
// 8. Finding #15 + Pass-1 D2 — Warehouse Contested Zones Model & Simulator UI
// ===========================================================================

test("Finding #15a + Pass-1 D2: warehouse-placement exports computeContestedZones and computeClusterOverlay emits deterministic contestedZones", async () => {
  // Oracle: PROJECT_R8.md Finding #15 & Interface Contract #5.
  const {
    createPlacementState,
    placeNextCabinet,
    moveCabinetManual,
    computeClusterOverlay,
    computeContestedZones,
  } = await requireModule("super/warehouse-placement.mjs", [
    "createPlacementState",
    "placeNextCabinet",
    "moveCabinetManual",
    "computeClusterOverlay",
    "computeContestedZones",
  ]);
  assert.equal(typeof computeContestedZones, "function");

  // Build a deterministic multi-group overlapping warehouse
  let state = createPlacementState();
  const specs = [
    { id: "cz-roc-1", title: "Roc 1", kind: "roc", origin: "repo" },
    { id: "cz-roc-2", title: "Roc 2", kind: "roc", origin: "repo" },
    { id: "cz-roc-web-1", title: "Roc Web 1", kind: "roc", origin: "web" },
    { id: "cz-nes-1", title: "NES 1", kind: "cartridge", vmFamily: "nes", origin: "repo" },
    { id: "cz-nes-2", title: "NES 2", kind: "cartridge", vmFamily: "nes", origin: "repo" },
    { id: "cz-snes-1", title: "SNES 1", kind: "cartridge", vmFamily: "snes", origin: "repo" },
    { id: "cz-snes-2", title: "SNES 2", kind: "cartridge", vmFamily: "snes", origin: "repo" },
    { id: "cz-gb-1", title: "GB 1", kind: "cartridge", vmFamily: "gb", origin: "web" },
    { id: "cz-wasm4-1", title: "WASM4 1", kind: "cartridge", vmFamily: "wasm4", origin: "web" },
    { id: "cz-pico8-1", title: "PICO8 1", kind: "cartridge", vmFamily: "pico8", origin: "repo" },
  ];
  for (let i = 0; i < specs.length; i += 1) {
    const res = placeNextCabinet(state, specs[i], {
      timestamp: `2026-01-01T00:00:${String(i).padStart(2, "0")}.000Z`,
    });
    state = res.state;
  }
  // Ensure direct rival-group overlap near the roc cluster center to guarantee contested territory
  const rocPos = state.placements["cz-roc-1"].worldPos;
  state = moveCabinetManual(state, "cz-nes-1", {
    worldPos: { x: rocPos.x + 120, y: rocPos.y - 80 },
    actor: "test",
    reason: "admin-move",
    timestamp: "2026-01-01T00:01:00.000Z",
  }).state;

  const overlay1 = computeClusterOverlay(state);
  const overlay2 = computeClusterOverlay(state);

  assert.ok(Array.isArray(overlay1.clusters), "computeClusterOverlay must return clusters");
  assert.ok(overlay1.epicenters && typeof overlay1.epicenters === "object", "computeClusterOverlay must return epicenters");
  assert.ok(overlay1.edgeCurves && typeof overlay1.edgeCurves === "object", "computeClusterOverlay must return edgeCurves");
  assert.ok(
    Array.isArray(overlay1.contestedZones),
    "Finding #15: computeClusterOverlay(state) must return contestedZones array",
  );
  assert.ok(
    overlay1.contestedZones.length > 0,
    "Finding #15: multi-group overlapping warehouse must produce non-empty contestedZones",
  );

  // Verify every contested zone has finite coordinates & positive intensity
  for (const zone of overlay1.contestedZones) {
    const pos = zone.worldCenter ?? zone.worldPos ?? zone.center ?? {
      x: zone.x ?? zone.worldX,
      y: zone.y ?? zone.worldY,
    };
    const x = pos?.x;
    const y = pos?.y;
    assert.ok(Number.isFinite(x) && Number.isFinite(y), `Contested zone must have finite world coordinates: ${JSON.stringify(zone)}`);
    assert.ok(
      Number.isFinite(zone.intensity) && zone.intensity > 0,
      `Contested zone must have finite positive intensity: ${JSON.stringify(zone)}`,
    );
  }

  // Deterministic across repeated invocations
  assert.deepEqual(overlay1.contestedZones, overlay2.contestedZones, "contestedZones must be strictly deterministic");
});

test("Finding #15b + Pass-1 D2: warehouse-sim HTML and app.mjs expose contested zones layer toggle, HUD stat, and config flag", async () => {
  // Oracle: PROJECT_R8.md Finding #15 (warehouse-sim UI overlay & HUD counter).
  const html = readRepoText("pkgs/id-explorer/warehouse-sim/index.html");
  assert.match(
    html,
    /id=["']layer-contested-zones["']/,
    'Finding #15: warehouse-sim/index.html must expose checkbox `#layer-contested-zones`',
  );
  assert.match(
    html,
    /id=["']stat-contested["']/,
    'Finding #15: warehouse-sim/index.html must expose HUD counter `#stat-contested`',
  );

  const { DEFAULT_SIM_CONFIG } = await requireModule("warehouse-sim/app.mjs", ["DEFAULT_SIM_CONFIG"]);
  assert.equal(
    typeof DEFAULT_SIM_CONFIG?.layers?.contestedZones,
    "boolean",
    "Finding #15: warehouse-sim/app.mjs DEFAULT_SIM_CONFIG.layers.contestedZones must be a boolean toggle",
  );
});

// ===========================================================================
// 9. Finding #16 + Pass-1 D2 — `super_cabinet_history` Bidirectional Sync
// ===========================================================================

test("Finding #16 + Pass-1 D2: Catalog website moves mirror idempotently into SuperWorld super_cabinet_history via /internal/cabinets/sync", async (t) => {
  // Oracle: PROJECT_R8.md Finding #16 & Interface Contract #4.
  const { Catalog } = await requireModule("src/catalog.mjs", ["Catalog"]);
  const { SuperWorld } = await requireModule("super/world.mjs", ["SuperWorld"]);

  const catStorage = createMockStorage();
  const worldStorage = createMockStorage();
  t.after(() => {
    catStorage.close();
    worldStorage.close();
  });

  const seeds = [
    { id: "flight", name: "flight", title: "Flight", namespace: "id", kind: "app", programKind: "roc-world", platforms: ["Web"], version: "1.0.0" },
    { id: "bricks", name: "bricks", title: "Bricks", namespace: "id", kind: "app", programKind: "roc-world", platforms: ["Web"], version: "1.0.0" },
    { id: "sokoban", name: "sokoban", title: "Sokoban", namespace: "id", kind: "app", programKind: "roc-world", platforms: ["Web"], version: "1.0.0" },
  ];
  const catalog = new Catalog(catStorage.sql, seeds);
  const world = new SuperWorld(
    {
      storage: worldStorage,
      getWebSockets: () => [],
      waitUntil: () => {},
    },
    {},
  );

  // Seed initial placements, capturing an optional delta-history watermark if exposed
  catalog.listPlacements();
  const hasDeltaHistoryApi =
    typeof catalog.maxHistoryRowId === "function" && typeof catalog.historyAfterRowId === "function";
  const beforeRowId = hasDeltaHistoryApi ? catalog.maxHistoryRowId() : null;
  if (hasDeltaHistoryApi) {
    assert.ok(Number.isSafeInteger(beforeRowId) && beforeRowId >= 3, "Initial seed placements must populate history");
  }

  // Website-originated admin move on Catalog DO
  const moveResult = catalog.moveCabinet(
    ACTOR_ADMIN,
    {
      id: "flight",
      worldPos: { x: 2450, y: -1550 },
      reason: "admin-move",
    },
    Date.UTC(2026, 11, 31, 19, 0, 0),
  );
  assert.equal(moveResult?.ok, true, "Catalog.moveCabinet must succeed for admin move");

  // Obtain website-originated move history via public Catalog API (or historyAfterRowId if exposed)
  let deltaHistory;
  if (hasDeltaHistoryApi) {
    deltaHistory = catalog.historyAfterRowId(beforeRowId);
  } else if (moveResult?.historyEntry) {
    deltaHistory = [moveResult.historyEntry];
  } else if (typeof catalog.getCabinetHistory === "function") {
    deltaHistory = catalog.getCabinetHistory("flight").history;
  } else {
    deltaHistory = catalog.cabinetHistory("flight").history;
  }
  assert.ok(Array.isArray(deltaHistory) && deltaHistory.length >= 1, "Expected website-originated move history entries");
  const moveEntry = deltaHistory.find((h) => h.id === "flight" && h.reason === "admin-move");
  assert.ok(moveEntry, `Expected admin-move history entry for 'flight', got ${JSON.stringify(deltaHistory)}`);

  const placements = catalog.listPlacements().placements;
  const syncReq = () =>
    new Request("https://super.internal/internal/cabinets/sync", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ placements, history: deltaHistory }),
    });

  // Sync to SuperWorld DO
  const syncRes1 = await world.fetch(syncReq());
  assert.equal(syncRes1.status, 200, "POST /internal/cabinets/sync must return HTTP 200");

  const mirroredRows1 = worldStorage.sql
    .exec("SELECT * FROM super_cabinet_history WHERE cabinet_id = ? ORDER BY seq ASC", "flight")
    .toArray();
  assert.ok(
    mirroredRows1.length >= 1,
    "Finding #16: SuperWorld super_cabinet_history must contain mirrored move record from /internal/cabinets/sync",
  );
  assert.ok(
    mirroredRows1.some((r) => r.reason === "admin-move" && r.actor === ACTOR_ADMIN.id),
    `Expected mirrored admin-move row by ${ACTOR_ADMIN.id} in super_cabinet_history`,
  );

  // Idempotency: re-posting exact same history must not duplicate rows
  const syncRes2 = await world.fetch(syncReq());
  assert.equal(syncRes2.status, 200);
  const mirroredRows2 = worldStorage.sql
    .exec("SELECT * FROM super_cabinet_history WHERE cabinet_id = ? ORDER BY seq ASC", "flight")
    .toArray();
  assert.equal(
    mirroredRows2.length,
    mirroredRows1.length,
    "Finding #16: /internal/cabinets/sync must idempotently deduplicate repeated history entries",
  );

  // Verify src/public.ts forwards `history` in its /internal/cabinets/sync payload
  const publicTs = readRepoText("pkgs/id-explorer/src/public.ts");
  const syncCallIdx = publicTs.indexOf("/internal/cabinets/sync");
  assert.ok(syncCallIdx !== -1, "Expected /internal/cabinets/sync call in src/public.ts");
  const syncCallSlice = publicTs.slice(syncCallIdx, syncCallIdx + 400);
  assert.match(
    syncCallSlice,
    /\bhistory\b/,
    "Finding #16: src/public.ts must forward `history` in its POST /internal/cabinets/sync body",
  );
});

// ===========================================================================
// 10. Finding #17 + Pass-1 D4 — Exact Incremental Warehouse Placement &
//     Deletion of `placeNextCabinetFast`
// ===========================================================================

test("Finding #17a + Pass-1 D4: createIncrementalPlacementSession matches placeNextCabinet with exact deterministic parity across 30 mixed cabinets", async () => {
  // Oracle: PROJECT_R8.md Finding #17 & Interface Contract #5.
  const {
    createPlacementState,
    placeNextCabinet,
    createIncrementalPlacementSession,
  } = await requireModule("super/warehouse-placement.mjs", [
    "createPlacementState",
    "placeNextCabinet",
    "createIncrementalPlacementSession",
  ]);
  assert.equal(typeof createIncrementalPlacementSession, "function");

  const vmFamilies = ["nes", "snes", "gb", "gba", "wasm4", "pico8", "chip8", "dos", "genesis", "psx"];
  const descriptors = [];
  for (let i = 0; i < 30; i += 1) {
    const origin = i % 3 === 0 ? "web" : "repo";
    if (i % 5 === 0) {
      descriptors.push({ id: `mix-roc-${i}`, title: `Mix Roc ${i}`, kind: "roc", origin });
    } else if (i % 5 === 1) {
      descriptors.push({ id: `mix-wasm-${i}`, title: `Mix Wasm ${i}`, kind: "custom-wasm", origin });
    } else {
      const vmFamily = vmFamilies[i % vmFamilies.length];
      descriptors.push({
        id: `mix-cart-${vmFamily}-${i}`,
        title: `Mix ${vmFamily.toUpperCase()} ${i}`,
        kind: "cartridge",
        vmFamily,
        origin,
      });
    }
  }

  let seqState = createPlacementState();
  const session = createIncrementalPlacementSession(createPlacementState());
  assert.equal(typeof session?.placeNext, "function", "Incremental session must expose placeNext(cabinet, opts)");

  for (let i = 0; i < descriptors.length; i += 1) {
    const desc = descriptors[i];
    const opts = {
      timestamp: `2026-01-01T00:00:${String(i).padStart(2, "0")}.000Z`,
      actor: "parity-test",
      reason: "auto",
    };
    const seqRes = placeNextCabinet(seqState, desc, opts);
    seqState = seqRes.state;
    const incRes = session.placeNext(desc, opts);

    assert.deepEqual(
      incRes.placement.slot,
      seqRes.placement.slot,
      `Cabinet #${i} (${desc.id}): incremental slot must exactly match placeNextCabinet`,
    );
    assert.equal(
      incRes.placement.worldPos.x,
      seqRes.placement.worldPos.x,
      `Cabinet #${i} (${desc.id}): incremental worldPos.x must exactly match placeNextCabinet`,
    );
    assert.equal(
      incRes.placement.worldPos.y,
      seqRes.placement.worldPos.y,
      `Cabinet #${i} (${desc.id}): incremental worldPos.y must exactly match placeNextCabinet`,
    );
    assert.equal(
      incRes.placement.telemetry?.mode,
      seqRes.placement.telemetry?.mode,
      `Cabinet #${i} (${desc.id}): incremental placement mode must exactly match placeNextCabinet`,
    );
  }
});

test("Finding #17b + Pass-1 D4: warehouse-sim/app.mjs deletes divergent heuristic placeNextCabinetFast", () => {
  // Oracle: PROJECT_R8.md Finding #17 (delete placeNextCabinetFast from warehouse-sim/app.mjs).
  const appSrc = readRepoText("pkgs/id-explorer/warehouse-sim/app.mjs");
  assert.equal(
    /\bplaceNextCabinetFast\b/.test(appSrc),
    false,
    "Finding #17: warehouse-sim/app.mjs must NOT define or call heuristic `placeNextCabinetFast`",
  );
  assert.match(
    appSrc,
    /\bcreateIncrementalPlacementSession\b/,
    "Finding #17: warehouse-sim/app.mjs must use exact `createIncrementalPlacementSession` from warehouse-placement.mjs",
  );
});
