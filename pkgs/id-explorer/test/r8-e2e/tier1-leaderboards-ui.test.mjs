// Round 8 Tier 1C Opaque-Box E2E Tests:
//   - Finding #8  + Pass-1 E1: RAM-Watch Coverage Scale, Precedence & matchTier,
//                              >4 MiB Binary ROM Upload, Server Resolver & Auto-Submit
//   - Finding #9  + Pass-1 E4: Universal Native `verified_roc` Option 4 Validators
//                              (23 missing Roc games, manifest >= 243, fail-closed
//                              extractor, store.mjs & runs.mjs receipt wiring)
//   - Finding #10 + Pass-1 E5: Multi-Metric / Elo / Splits UI Across `/try/system/`,
//                              `/try/super/`, `/try/store/` + Backend Smoke
//   - Finding #11 + Pass-1 E3: Option 3 Default-Unhide Exception for Unconfigured ROMs
//                              & Safe `enableTelemetry` Policy
//
// Rules:
//   - Pure opaque-box requirement-driven tests; zero tautologies, zero skipped tests.
//   - All repo/R8 module imports happen dynamically inside test bodies via `./harness.mjs`
//     so `node --check` passes and every test executes independently under `node --test`.

import test from "node:test";
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

import {
  ID_DIR,
  buildMinimalWasm4Cart,
  createMockD1Database,
  createMockR2Bucket,
  createMockStorage,
  createSystemAdapter,
  readRepoJson,
  readRepoText,
  requireModule,
  sha256Hex,
  stripJsComments,
} from "./harness.mjs";

const ORIGIN = "https://developing.today";

function makeActor(hexNum) {
  return { id: "u-" + hexNum.toString(16).padStart(64, "0"), guest: false };
}

function makeLeaguePost(url, payload) {
  const body = JSON.stringify(payload);
  return new Request(url, {
    method: "POST",
    headers: {
      origin: ORIGIN,
      "content-type": "application/json",
      "content-length": String(Buffer.byteLength(body, "utf8")),
    },
    body,
  });
}

function makeMockRunsStoreNamespace(storage, envRef) {
  const stubs = new Map();
  return {
    idFromName(name) {
      return { toString: () => String(name) };
    },
    get(id) {
      const key = id.toString();
      if (!stubs.has(key)) {
        stubs.set(key, {
          async fetch(urlOrReq, init) {
            const req =
              urlOrReq instanceof Request ? urlOrReq : new Request(urlOrReq, init);
            const { serveRuns } = await requireModule("src/runs.mjs", ["serveRuns"]);
            return serveRuns({ id, storage }, envRef.current, req);
          },
        });
      }
      return stubs.get(key);
    },
  };
}

function extractBraceBlock(source, anchorIndex) {
  const openIdx = source.indexOf("{", anchorIndex);
  if (openIdx === -1) return "";
  let depth = 0;
  let inSingle = false;
  let inDouble = false;
  let inTemplate = false;
  let escaped = false;
  for (let i = openIdx; i < source.length; i++) {
    const ch = source[i];
    if (escaped) {
      escaped = false;
      continue;
    }
    if (ch === "\\" && (inSingle || inDouble || inTemplate)) {
      escaped = true;
      continue;
    }
    if (!inDouble && !inTemplate && ch === "'") {
      inSingle = !inSingle;
      continue;
    }
    if (!inSingle && !inTemplate && ch === '"') {
      inDouble = !inDouble;
      continue;
    }
    if (!inSingle && !inDouble && ch === "`") {
      inTemplate = !inTemplate;
      continue;
    }
    if (inSingle || inDouble || inTemplate) continue;
    if (ch === "{") depth++;
    else if (ch === "}") {
      depth--;
      if (depth === 0) return source.slice(openIdx, i + 1);
    }
  }
  return source.slice(openIdx);
}

function extractParenBlock(source, anchorIndex) {
  const openIdx = source.indexOf("(", anchorIndex);
  if (openIdx === -1) return "";
  let depth = 0;
  let inSingle = false;
  let inDouble = false;
  let inTemplate = false;
  let escaped = false;
  for (let i = openIdx; i < source.length; i++) {
    const ch = source[i];
    if (escaped) {
      escaped = false;
      continue;
    }
    if (ch === "\\" && (inSingle || inDouble || inTemplate)) {
      escaped = true;
      continue;
    }
    if (!inDouble && !inTemplate && ch === "'") {
      inSingle = !inSingle;
      continue;
    }
    if (!inSingle && !inTemplate && ch === '"') {
      inDouble = !inDouble;
      continue;
    }
    if (!inSingle && !inDouble && ch === "`") {
      inTemplate = !inTemplate;
      continue;
    }
    if (inSingle || inDouble || inTemplate) continue;
    if (ch === "(") depth++;
    else if (ch === ")") {
      depth--;
      if (depth === 0) return source.slice(openIdx, i + 1);
    }
  }
  return source.slice(openIdx);
}

function hasHtmlElementId(html, id) {
  const escaped = id.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return new RegExp(`\\bid\\s*=\\s*["']${escaped}["']`, "i").test(html);
}

function hasCheckboxWithId(html, id) {
  const escaped = id.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const tagRe = new RegExp(`<input\\b[^>]*\\bid\\s*=\\s*["']${escaped}["'][^>]*>`, "i");
  const match = html.match(tagRe);
  return Boolean(match && /\btype\s*=\s*["']checkbox["']/i.test(match[0]));
}

// ===========================================================================
// 1. Finding #8 + Pass-1 E1: RAM-Watch Scale, Precedence, >4 MiB ROMs, Auto-Submit
// ===========================================================================

test("R8-F8.1 [RAM-Watch Scale] BUILTIN_WATCH_DESCRIPTORS >= 300 and vendored cartridge coverage expands across previously-0% VMs", async () => {
  const ramWatch = await requireModule("platforms/ram-watch/index.mjs", [
    "BUILTIN_WATCH_DESCRIPTORS",
    "BUILTIN_WATCH_PATTERNS",
  ]);
  const vmWatch = await requireModule("platforms/vm-watch.mjs", [
    "findWatchDescriptor",
  ]);
  const vendored = readRepoJson("pkgs/id-explorer/src/vendored-cartridges.json");
  const cartridges = Array.isArray(vendored)
    ? vendored
    : Array.isArray(vendored?.cartridges)
      ? vendored.cartridges
      : [];

  assert.ok(
    cartridges.length >= 1393,
    `Expected >= 1,393 vendored cartridges in vendored-cartridges.json, got ${cartridges.length}`,
  );

  // Requirement: BUILTIN_WATCH_DESCRIPTORS expanded from 60 -> >= 300.
  assert.ok(
    ramWatch.BUILTIN_WATCH_DESCRIPTORS.length >= 300,
    `Expected BUILTIN_WATCH_DESCRIPTORS.length >= 300 (up from 60 baseline), got ${ramWatch.BUILTIN_WATCH_DESCRIPTORS.length}`,
  );

  // Evaluate real findWatchDescriptor coverage across ALL vendored cartridges.
  const PREVIOUSLY_ZERO_VMS = [
    "gb",
    "snes",
    "genesis",
    "uxn",
    "liko12",
    "gba",
    "n64",
    "psx",
    "gbc",
    "lowres-nx",
    "vircon32",
    "microw8",
  ];
  let matchedTotal = 0;
  let explicitShaMatches = 0;
  const matchedBySystem = new Map();

  for (const cart of cartridges) {
    const systemId = cart.systemId || cart.system;
    const cartridgeSha256 = cart.sha256 || cart.cartridgeSha256 || null;
    const cartridgeId = cart.cartridgeId || cart.id || null;
    const desc = vmWatch.findWatchDescriptor({
      systemId,
      cartridgeSha256,
      cartridgeId,
    });
    if (desc) {
      matchedTotal++;
      matchedBySystem.set(systemId, (matchedBySystem.get(systemId) || 0) + 1);
      if (
        cartridgeSha256 &&
        typeof desc.cartridgeSha256 === "string" &&
        desc.cartridgeSha256.toLowerCase() === cartridgeSha256.toLowerCase()
      ) {
        explicitShaMatches++;
      }
    }
  }

  const coveragePct = (matchedTotal / cartridges.length) * 100;
  assert.ok(
    matchedTotal >= 300,
    `Expected >= 300 matched vendored cartridges (baseline was 62/${cartridges.length} = 4.45%), got ${matchedTotal}/${cartridges.length} (${coveragePct.toFixed(2)}%, explicitSha=${explicitShaMatches})`,
  );
  assert.ok(
    explicitShaMatches >= 200 || coveragePct >= 35,
    `Expected >= 200 explicit SHA-pinned vendored matches or >= 35% overall coverage, got explicitSha=${explicitShaMatches}, overall=${coveragePct.toFixed(2)}%`,
  );

  const newlyCoveredZeroVms = PREVIOUSLY_ZERO_VMS.filter(
    (sys) => (matchedBySystem.get(sys) || 0) > 0,
  );
  assert.ok(
    newlyCoveredZeroVms.length >= 6,
    `Expected >= 6 of the 12 previously-0%-coverage VMs to have RAM-watch matches, got ${newlyCoveredZeroVms.length}: [${newlyCoveredZeroVms.join(", ")}]`,
  );
});

test("R8-F8.2 [RAM-Watch Precedence & matchTier] findWatchDescriptor preserves exact-sha > cartridge-id > autoMatchSystem and annotates matchTier", async () => {
  const vmWatch = await requireModule("platforms/vm-watch.mjs", [
    "findWatchDescriptor",
  ]);

  const VALID_MATCH_TIERS = new Set([
    "exact-sha",
    "cartridge-id",
    "system-convention",
    "session-only",
  ]);

  // 1. Exact (systemId, sha256) match must win over cartridgeId & autoMatchSystem
  //    and carry matchTier === "exact-sha".
  const zztDemoSha =
    "b54610b5a52b125fa3083f38f6beec1cf2178655575fc0d60e999e2659253831";
  const exactMatch = vmWatch.findWatchDescriptor({
    systemId: "zzt",
    cartridgeSha256: zztDemoSha,
    cartridgeId: "zzt/basic", // intentionally different cartridgeId to prove SHA wins
  });
  assert.ok(exactMatch, "Expected exact SHA lookup for zzt/demo to return a descriptor");
  assert.equal(
    exactMatch.descriptorId,
    "zzt/demo",
    "Exact (systemId, cartridgeSha256) must take precedence over (systemId, cartridgeId)",
  );
  assert.equal(
    exactMatch.matchTier,
    "exact-sha",
    `Exact SHA lookup must annotate matchTier="exact-sha", got ${JSON.stringify(exactMatch.matchTier)}`,
  );

  // 2. Exact (systemId, cartridgeId) without caller SHA must win over autoMatchSystem
  //    and carry matchTier === "cartridge-id".
  const cartIdMatch = vmWatch.findWatchDescriptor({
    systemId: "zzt",
    cartridgeId: "zzt/demo",
  });
  assert.ok(cartIdMatch, "Expected cartridgeId lookup for zzt/demo to return a descriptor");
  assert.equal(
    cartIdMatch.descriptorId,
    "zzt/demo",
    "Exact (systemId, cartridgeId) must take precedence over autoMatchSystem",
  );
  assert.equal(
    cartIdMatch.matchTier,
    "cartridge-id",
    `Cartridge-ID lookup must annotate matchTier="cartridge-id", got ${JSON.stringify(cartIdMatch.matchTier)}`,
  );

  // 3. Fallback autoMatchSystem must match unknown ZZT ROM and carry
  //    matchTier === "system-convention".
  const autoMatch = vmWatch.findWatchDescriptor({
    systemId: "zzt",
    cartridgeSha256: "a".repeat(64),
    cartridgeId: "zzt/unlisted-homebrew-r8",
  });
  assert.ok(autoMatch, "Expected autoMatchSystem fallback for unknown ZZT ROM");
  assert.equal(
    autoMatch.descriptorId,
    "pattern:zzt-world-standard",
    "Unknown ZZT ROM should resolve to system autoMatchSystem pattern",
  );
  assert.ok(
    VALID_MATCH_TIERS.has(autoMatch.matchTier) &&
      autoMatch.matchTier === "system-convention",
    `autoMatchSystem fallback must annotate matchTier="system-convention", got ${JSON.stringify(autoMatch.matchTier)}`,
  );

  // 4. Mismatched SHA on a pinned cartridgeId must NOT silently match that pinned descriptor
  //    as exact-sha or cartridge-id (fail-closed cryptographic pin enforcement).
  const mismatchLookup = vmWatch.findWatchDescriptor({
    systemId: "zmachine",
    cartridgeSha256: "b".repeat(64),
    cartridgeId: "zmachine/zork1",
  });
  if (mismatchLookup) {
    assert.notEqual(
      mismatchLookup.descriptorId,
      "zmachine/zork1",
      "SHA mismatch must never return the SHA-pinned descriptor for zmachine/zork1",
    );
    assert.ok(
      VALID_MATCH_TIERS.has(mismatchLookup.matchTier),
      `Fallback matchTier must be a valid tier, got ${JSON.stringify(mismatchLookup.matchTier)}`,
    );
  }
});

test("R8-F8.3 [>4 MiB Binary ROM Upload] PUT /try/runs/:runId/rom accepts 5 MiB raw binary ROM into GRAPH_BLOBS and rejects digest mismatch", async (t) => {
  const { routeRuns } = await requireModule("src/runs.mjs", [
    "routeRuns",
    "serveRuns",
  ]);
  const liveSession = await requireModule(
    "../id/examples/roc-web-wasm/web/live-session.mjs",
    ["hashSettingsSync"],
  );

  const storage = createMockStorage();
  const d1 = createMockD1Database();
  const graphBlobs = createMockR2Bucket();
  t.after(() => {
    storage.close();
    d1.close();
  });

  const actor = makeActor(101);
  const envRef = { current: null };
  const STORE = makeMockRunsStoreNamespace(storage, envRef);
  const env = {
    STORE,
    GRAPH: d1,
    GRAPH_BLOBS: graphBlobs,
    PACKAGES: createMockR2Bucket(),
  };
  envRef.current = env;

  // Build deterministic 5 MiB (> 4 MiB romBase64 cap) synthetic ROM bytes.
  const romBytes = new Uint8Array(5 * 1024 * 1024);
  for (let i = 0; i < romBytes.length; i += 4096) {
    romBytes[i] = (i >>> 12) & 0xff;
    romBytes[i + 1] = 0x52; // 'R'
    romBytes[i + 2] = 0x38; // '8'
  }
  const romSha = sha256Hex(romBytes);
  const runId = "r8-big-rom-upload-001";
  const settings = {
    abi: "id.vm-replay/v1",
    systemId: "gba",
    cartridgeId: "gba/r8-big-rom",
    cartridgeSha256: romSha,
  };
  const header = {
    format: "id.run/v1",
    runId,
    appId: "gba/r8-big-rom",
    appVersion: "1",
    buildSha256: romSha,
    modeRoot: "system",
    seed: "1",
    settings,
    settingsHash: liveSession.hashSettingsSync(settings),
    startedAt: Date.now() - 1000,
    participants: [{ seat: 1, playerId: actor.id }],
    offline: false,
    consent: { privateArchive: true, publicGraph: false },
  };

  // 1. Start the run first.
  const startRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/start`, {
      method: "POST",
      headers: {
        origin: ORIGIN,
        "content-type": "application/json",
      },
      body: JSON.stringify({ header }),
    }),
    env,
    actor,
  );
  assert.equal(
    startRes.status,
    200,
    `Expected /try/runs/start to return 200, got ${startRes.status}: ${await startRes.clone().text()}`,
  );

  // 2. Upload the raw 5 MiB binary ROM via PUT /try/runs/:runId/rom.
  const putRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/${runId}/rom`, {
      method: "PUT",
      headers: {
        origin: ORIGIN,
        "content-type": "application/octet-stream",
      },
      body: romBytes,
    }),
    env,
    actor,
  );
  assert.equal(
    putRes.status,
    200,
    `Expected PUT /try/runs/${runId}/rom to return 200 for 5 MiB ROM, got ${putRes.status}: ${await putRes.clone().text()}`,
  );
  const putBody = await putRes.json();
  assert.equal(putBody.ok, true, "PUT /try/runs/:runId/rom response should have ok: true");

  // 3. Assert the 5 MiB ROM blob is stored in GRAPH_BLOBS under runs/v1/.../rom/<sha>.
  const storedKeys = [...graphBlobs.store.keys()];
  const romKey = storedKeys.find(
    (k) => k.startsWith("runs/v1/") && k.includes(`/rom/${romSha}`),
  );
  assert.ok(
    romKey,
    `Expected GRAPH_BLOBS to store uploaded ROM under runs/v1/.../rom/${romSha}, found keys: [${storedKeys.join(", ")}]`,
  );
  const storedObj = await graphBlobs.get(romKey);
  assert.ok(storedObj, "Stored ROM object must be retrievable from GRAPH_BLOBS");
  const storedBytes = await storedObj.bytes();
  assert.equal(storedBytes.byteLength, romBytes.byteLength, "Stored ROM byteLength must be 5 MiB");
  assert.equal(sha256Hex(storedBytes), romSha, "Stored ROM SHA-256 must match pinned digest");

  // 4. Fail-closed check: mismatched ROM bytes must be rejected.
  const badBytes = new Uint8Array(1024);
  badBytes.fill(0xee);
  const badPutRes = await routeRuns(
    new Request(`${ORIGIN}/try/runs/${runId}/rom`, {
      method: "PUT",
      headers: {
        origin: ORIGIN,
        "content-type": "application/octet-stream",
      },
      body: badBytes,
    }),
    env,
    actor,
  );
  assert.ok(
    badPutRes.status >= 400 && badPutRes.status < 500,
    `PUT /try/runs/${runId}/rom with mismatched SHA-256 must fail closed (4xx), got ${badPutRes.status}`,
  );
});

test("R8-F8.4 [Server ROM Resolver Wiring] src/public.ts injects resolveRomBytes into runEnvironment(...) and src/starter.ts exports a vendored ROM byte fetcher", async () => {
  const starterSrc = stripJsComments(readRepoText("pkgs/id-explorer/src/starter.ts"));
  const publicSrc = stripJsComments(readRepoText("pkgs/id-explorer/src/public.ts"));

  const starterExportMatch = starterSrc.match(
    /\bexport\s+(?:async\s+function|function|const)\s+((?:fetch|resolve)(?:Pinned)?(?:Vendored)?RomBytes)\b|\bexport\s*\{[^}]*\b((?:fetch|resolve)(?:Pinned)?(?:Vendored)?RomBytes)\b[^}]*\}/,
  );
  assert.ok(
    starterExportMatch,
    "src/starter.ts must export a server-side vendored ROM byte fetcher (e.g. fetchPinnedVendoredRomBytes, resolveVendoredRomBytes, or resolveRomBytes)",
  );
  const starterFetcherName = starterExportMatch[1] || starterExportMatch[2];

  assert.match(
    publicSrc,
    /\bresolveRomBytes\b/,
    "src/public.ts must inject resolveRomBytes into runEnvironment(...) so server-side VM replay verification resolves vendored ROMs > 4 MiB",
  );
  assert.ok(
    /\brunEnvironment\s*\(/.test(publicSrc) &&
      (publicSrc.includes(starterFetcherName) ||
        /\bimport\s*\{[^}]*(?:RomBytes|resolveRom)[^}]*\}\s*from\s*["']\.\/starter(?:\.ts)?["']/.test(
          publicSrc,
        )),
    `src/public.ts must wire src/starter.ts's ${starterFetcherName} into runEnvironment(...) / resolveRomBytes`,
  );
});

test("R8-F8.5 [Auto-Submit Replay UI] system/index.html has #toggle-auto-submit-replay and system/system.mjs triggers auto-submit on terminal, level advance, and VM halt", async () => {
  const indexHtml = readRepoText("pkgs/id-explorer/system/index.html");
  const systemSrc = stripJsComments(readRepoText("pkgs/id-explorer/system/system.mjs"));

  assert.ok(
    hasCheckboxWithId(indexHtml, "toggle-auto-submit-replay"),
    "system/index.html must include <input id=\"toggle-auto-submit-replay\" type=\"checkbox\">",
  );

  assert.match(
    systemSrc,
    /toggle-auto-submit-replay/,
    "system/system.mjs must read/wire #toggle-auto-submit-replay",
  );

  // Replay submission (/try/runs/start) must be factored out of the manual btn-submit-replay click handler
  // so it can be invoked automatically without requiring one exact internal helper identifier.
  const btnListenerMatch = systemSrc.match(
    /btn-submit-replay["']\s*\)?\s*\??\.addEventListener\s*\(/,
  );
  assert.ok(btnListenerMatch, "system/system.mjs must wire #btn-submit-replay click listener");
  const listenerCallIdx =
    btnListenerMatch.index + btnListenerMatch[0].lastIndexOf("(");
  const btnListenerCall = extractParenBlock(systemSrc, listenerCallIdx);
  const outsideManualHandler =
    systemSrc.slice(0, listenerCallIdx) +
    systemSrc.slice(listenerCallIdx + btnListenerCall.length);
  assert.match(
    outsideManualHandler,
    /\/try\/runs\/start/,
    "system/system.mjs must factor replay submission (/try/runs/start) out of the manual #btn-submit-replay click handler so automatic triggers can invoke it",
  );

  // Auto-submit must observe terminal HUD state, level progression, and VM halt.
  assert.match(
    systemSrc,
    /\?\.\s*terminal\b|\.\s*terminal\b/,
    "system/system.mjs must observe HUD .terminal state to trigger automatic replay submission",
  );
  assert.match(
    systemSrc,
    /\bcurrentLevel\b/,
    "system/system.mjs must check currentLevel progression for automatic level-board submission",
  );

  const runLoopIdx = systemSrc.indexOf("function startRunLoop");
  assert.ok(runLoopIdx !== -1, "system/system.mjs must define startRunLoop");
  const runLoopBlock = extractBraceBlock(systemSrc, runLoopIdx);
  const haltCondIdx = runLoopBlock.indexOf("halted === true");
  assert.ok(haltCondIdx !== -1, "startRunLoop must detect VM halt (halted === true)");
  const haltBranch = extractBraceBlock(runLoopBlock, haltCondIdx);
  assert.match(
    haltBranch,
    /submit|replay/i,
    "system/system.mjs startRunLoop() VM halt branch must trigger automatic replay submission",
  );

  assert.match(
    systemSrc,
    /\/try\/runs\/[^"'`\n]*\/rom\b/,
    "system/system.mjs must support binary PUT /try/runs/:runId/rom for > 4 MiB local cartridges",
  );
});

// ===========================================================================
// 2. Finding #9 + Pass-1 E4: Universal Native `verified_roc` Option 4 Validators
// ===========================================================================

const MISSING_23_ROC_GAMES = [
  "artillery-wind",
  "aurora-reach",
  "berzerk-rooms",
  "binairo",
  "bomber-arena",
  "bridge",
  "burrow-bell",
  "codenames",
  "harbor-hex",
  "hnefatafl",
  "lantern-logic",
  "marble-roll",
  "maze-race",
  "mirror-market",
  "orbit-arcade",
  "orbit-sweep",
  "pipe-puzzle",
  "reef-rush",
  "river-crossing",
  "shikaku",
  "tents-and-trees",
  "tower-defense-grid",
  "window-tax",
];

function stripRocComments(rocSrc) {
  return String(rocSrc ?? "")
    .split("\n")
    .map((line) => line.replace(/#.*$/, ""))
    .join("\n");
}

function collectRocSourcesForApp(slug) {
  const appRoot = join(ID_DIR, "apps", slug);
  assert.ok(existsSync(appRoot), `Missing Roc app directory: pkgs/id/apps/${slug}`);
  const dirsToScan = [join(appRoot, "game"), join(appRoot, "core")].filter((d) => existsSync(d));
  assert.ok(
    dirsToScan.length > 0,
    `Expected pkgs/id/apps/${slug}/game or pkgs/id/apps/${slug}/core to exist`,
  );
  const sources = [];
  for (const dir of dirsToScan) {
    for (const file of readdirSync(dir).sort()) {
      if (file.endsWith(".roc")) {
        sources.push(readFileSync(join(dir, file), "utf8"));
      }
    }
  }
  assert.ok(sources.length > 0, `No .roc source files found for pkgs/id/apps/${slug}`);
  return sources.join("\n");
}

test("R8-F9.1 [23 Missing Roc Games] All 23 previously missing Roc games emit app_result in game/Game.roc or core/App.roc", async () => {
  const missing = [];
  for (const slug of MISSING_23_ROC_GAMES) {
    const combined = stripRocComments(collectRocSourcesForApp(slug));
    if (!/\\?"app_result\\?"/.test(combined)) {
      missing.push(slug);
    }
  }
  assert.equal(
    missing.length,
    0,
    `Expected all 23 previously missing Roc games to emit "app_result", still missing (${missing.length}/23): [${missing.join(", ")}]`,
  );
});

test("R8-F9.2 [Manifest Coverage] src/roc-validators-manifest.json declares >= 243 scoring apps and explicit scoring: false utility/tool entries", async () => {
  const manifest = readRepoJson("pkgs/id-explorer/src/roc-validators-manifest.json");

  let entries = [];
  if (Array.isArray(manifest)) {
    entries = manifest;
  } else if (Array.isArray(manifest?.apps)) {
    entries = manifest.apps;
  } else if (manifest?.apps && typeof manifest.apps === "object") {
    entries = Object.entries(manifest.apps).map(([appId, val]) => ({
      appId,
      ...(val && typeof val === "object" ? val : {}),
    }));
  } else if (Array.isArray(manifest?.entries)) {
    entries = manifest.entries;
  } else if (manifest && typeof manifest === "object") {
    entries = Object.entries(manifest)
      .filter(([, val]) => val && typeof val === "object" && "scoring" in val)
      .map(([appId, val]) => ({ appId, ...val }));
  }

  assert.ok(
    entries.length >= 380,
    `Expected roc-validators-manifest.json to catalog all packaged Roc apps (>= 380), got ${entries.length}`,
  );

  const byId = new Map();
  let scoringTrue = 0;
  let scoringFalse = 0;
  for (const entry of entries) {
    const id = entry.appId || entry.id || entry.slug;
    assert.ok(typeof id === "string" && id.length > 0, "Every manifest entry must have an appId");
    assert.equal(
      typeof entry.scoring,
      "boolean",
      `Manifest entry "${id}" must explicitly declare boolean scoring`,
    );
    byId.set(id, entry);
    if (entry.scoring === true) scoringTrue++;
    else scoringFalse++;
  }

  assert.ok(
    scoringTrue >= 243,
    `Expected >= 243 scoring apps (scoring: true) in roc-validators-manifest.json, got ${scoringTrue}`,
  );
  assert.ok(
    scoringFalse >= 100,
    `Expected >= 100 explicit non-scoring utility/tool/social entries (scoring: false), got ${scoringFalse}`,
  );

  const missingInManifest = MISSING_23_ROC_GAMES.filter(
    (slug) => byId.get(slug)?.scoring !== true,
  );
  assert.equal(
    missingInManifest.length,
    0,
    `All 23 newly instrumented Roc games must be marked scoring: true in roc-validators-manifest.json; missing: [${missingInManifest.join(", ")}]`,
  );

  assert.equal(
    byId.get("bill-split")?.scoring,
    false,
    "Non-scoring utility app bill-split must be explicitly marked scoring: false",
  );
});

test("R8-F9.3 [Fail-Closed Extractor] src/roc-score-extractor.mjs extracts verified score & rich metrics and rejects invalid/assisted/non-terminal runs", async () => {
  const mod = await requireModule("src/roc-score-extractor.mjs", [
    "extractVerifiedRocScore",
  ]);
  const { extractVerifiedRocScore } = mod;

  const manifestEntry = {
    appId: "maze-race",
    scoring: true,
    resultKind: "score",
    metric: "points",
    direction: "desc",
    maxScore: 1000000,
    terminalOutcomes: ["win", "loss", "complete", "finished"],
  };
  const cleanReplay = {
    ok: true,
    nextTickAssisted: false,
    settingsChanged: false,
    restarted: false,
    offline: false,
    ticks: 420,
    updates: 420,
  };
  const header = {
    format: "id.run/v1",
    runId: "r8-roc-extract-001",
    appId: "maze-race",
    offline: false,
  };

  // 1. Valid terminal app_result with zero assist/debt and rich racing/level metrics.
  const validRecords = {
    debt: 0,
    hint_debt: 0,
    app_result: {
      app_id: "maze-race",
      outcome: "win",
      score: 1250,
      leaderboard_eligible: true,
      level: 4,
      laps: 3,
      best_lap_ms: 41250,
      bestLapMs: 41250,
      splits_ms: [13500, 14100, 13650],
      splitsMs: [13500, 14100, 13650],
    },
  };
  const res = extractVerifiedRocScore(
    "maze-race",
    validRecords,
    cleanReplay,
    header,
    manifestEntry,
  );
  assert.ok(res && typeof res === "object", "extractVerifiedRocScore must return an object");
  assert.equal(
    res.ok ?? res.eligible ?? res.verified,
    true,
    `Expected valid terminal app_result to be accepted, got ${JSON.stringify(res)}`,
  );
  assert.equal(
    res.score,
    1250,
    `Expected extracted finite score === 1250, got ${JSON.stringify(res.score)}`,
  );
  const metrics = res.metrics || {};
  assert.equal(metrics.level ?? res.level, 4, "Extracted metrics must preserve level");
  assert.equal(metrics.outcome ?? res.outcome, "win", "Extracted metrics must preserve outcome");
  assert.equal(metrics.laps ?? res.laps, 3, "Extracted metrics must preserve laps");
  assert.equal(
    metrics.bestLapMs ?? res.bestLapMs,
    41250,
    "Extracted metrics must preserve bestLapMs",
  );
  assert.deepEqual(
    metrics.splitsMs ?? res.splitsMs,
    [13500, 14100, 13650],
    "Extracted metrics must preserve splitsMs",
  );

  // Helper to assert fail-closed rejection across possible result shapes.
  const assertRejected = (out, label) => {
    const accepted = out && (out.ok === true || out.eligible === true || out.verified === true);
    assert.ok(
      !accepted,
      `${label}: extractVerifiedRocScore MUST fail closed, got ${JSON.stringify(out)}`,
    );
  };

  // 2. Fail-closed: mismatched app_id.
  assertRejected(
    extractVerifiedRocScore(
      "maze-race",
      {
        ...validRecords,
        app_result: { ...validRecords.app_result, app_id: "asteroids" },
      },
      cleanReplay,
      header,
      manifestEntry,
    ),
    "Mismatched app_id",
  );

  // 3. Fail-closed: non-terminal outcome.
  assertRejected(
    extractVerifiedRocScore(
      "maze-race",
      {
        ...validRecords,
        app_result: { ...validRecords.app_result, outcome: "in_progress" },
      },
      cleanReplay,
      header,
      manifestEntry,
    ),
    "Non-terminal outcome=in_progress",
  );

  // 4. Fail-closed: leaderboard_eligible: false.
  assertRejected(
    extractVerifiedRocScore(
      "maze-race",
      {
        ...validRecords,
        app_result: { ...validRecords.app_result, leaderboard_eligible: false },
      },
      cleanReplay,
      header,
      manifestEntry,
    ),
    "leaderboard_eligible=false",
  );

  // 5. Fail-closed: step-assisted replay.
  assertRejected(
    extractVerifiedRocScore(
      "maze-race",
      validRecords,
      { ...cleanReplay, nextTickAssisted: true },
      header,
      manifestEntry,
    ),
    "nextTickAssisted=true",
  );

  // 6. Fail-closed: non-zero assist/hint debt.
  assertRejected(
    extractVerifiedRocScore(
      "maze-race",
      { ...validRecords, debt: 2 },
      cleanReplay,
      header,
      manifestEntry,
    ),
    "Non-zero records.debt",
  );
});

test("R8-F9.4 [Store & Runs Wiring] store.mjs advertises verified_roc for all newly covered manifest games and runs.mjs invokes extractVerifiedRocScore for Ed25519 receipts", async () => {
  const store = await requireModule("src/store.mjs", ["discoverApp"]);

  // These 5 games were missing verified_roc on base 19fb77cc32; all 23 newly covered games must advertise verified_roc.
  const newlyCoveredSample = [
    "aurora-reach",
    "bridge",
    "codenames",
    "harbor-hex",
    "hnefatafl",
    "artillery-wind",
    "binairo",
    "maze-race",
    "tower-defense-grid",
  ];
  const missingVerifiedTier = [];
  for (const id of newlyCoveredSample) {
    const app = store.discoverApp({ id });
    const tiers = app?.leaderboardSupport?.verificationTiers ?? [];
    if (!tiers.includes("verified_roc")) {
      missingVerifiedTier.push(`${id}: [${tiers.join(", ")}]`);
    }
  }
  assert.equal(
    missingVerifiedTier.length,
    0,
    `store.mjs discoverApp().leaderboardSupport.verificationTiers must advertise "verified_roc" for newly covered manifest games; missing: ${missingVerifiedTier.join("; ")}`,
  );

  // Non-scoring utilities must NOT falsely claim verified_roc.
  const utilApp = store.discoverApp({ id: "bill-split" });
  assert.ok(utilApp, "Expected real packaged utility app bill-split to exist in store.discoverApp()");
  const utilTiers = utilApp?.leaderboardSupport?.verificationTiers ?? [];
  assert.ok(
    !utilTiers.includes("verified_roc"),
    `Non-scoring utility bill-split must not advertise verified_roc, got [${utilTiers.join(", ")}]`,
  );

  // runs.mjs must import & invoke extractVerifiedRocScore to extract scores and mint signed Ed25519 verified_roc receipts.
  const runsSrc = stripJsComments(readRepoText("pkgs/id-explorer/src/runs.mjs"));
  assert.match(
    runsSrc,
    /\bextractVerifiedRocScore\b/,
    "src/runs.mjs must invoke extractVerifiedRocScore from src/roc-score-extractor.mjs",
  );
  assert.match(
    runsSrc,
    /roc-score-extractor\.mjs/,
    "src/runs.mjs must import src/roc-score-extractor.mjs",
  );
  assert.match(
    runsSrc,
    /["']verified_roc["']/,
    "src/runs.mjs must mint verified_roc receipts for manifest-verified Roc apps",
  );
});

// ===========================================================================
// 3. Finding #10 + Pass-1 E5: Multi-Metric / Elo / Splits UI Across 3 Surfaces
// ===========================================================================

test("R8-F10.1 [Backend Multi-Metric & Elo Baseline] league.mjs record_match updates Elo/W-L-D/KDA and submit_self_reported round-trips racing laps/bestLapMs/splitsMs", async (t) => {
  const { leagueResponse } = await requireModule("src/league.mjs", ["leagueResponse"]);
  const storage = createMockStorage();
  t.after(() => storage.close());

  const alice = makeActor(1);
  const rival = makeActor(2);
  const admit = () => true;

  // 1. Competitive match with Elo + W-L-D + KDA.
  const matchPost = await leagueResponse(
    makeLeaguePost(`${ORIGIN}/try/league/api?scope=asteroids&boardId=match:elo`, {
      op: "record_match",
      boardId: "match:elo",
      outcome: "win",
      kills: 5,
      deaths: 1,
      assists: 3,
      opponentElo: 1250,
      opponentId: rival.id,
    }),
    storage,
    alice,
    admit,
  );
  assert.equal(
    matchPost.status,
    200,
    `record_match failed with ${matchPost.status}: ${await matchPost.clone().text()}`,
  );
  const matchBody = await matchPost.json();
  assert.ok(matchBody.matchStats, "record_match response must include matchStats");
  assert.ok(
    Number.isFinite(matchBody.matchStats.elo) && matchBody.matchStats.elo > 1200,
    `Winning against opponentElo=1250 must raise Elo above 1200, got ${matchBody.matchStats.elo}`,
  );
  assert.equal(matchBody.matchStats.wins, 1);
  assert.equal(matchBody.matchStats.losses, 0);
  assert.equal(matchBody.matchStats.draws, 0);
  assert.equal(matchBody.matchStats.kills, 5);
  assert.equal(matchBody.matchStats.deaths, 1);
  assert.equal(matchBody.matchStats.assists, 3);
  assert.equal(matchBody.matchStats.kda, 8);

  // Verify persisted match standings via GET with includeSelfReported=1.
  const matchGet = await leagueResponse(
    new Request(`${ORIGIN}/try/league/api?scope=asteroids&boardId=match:elo&includeSelfReported=1`),
    storage,
    alice,
    admit,
  );
  assert.equal(matchGet.status, 200);
  const matchStandings = await matchGet.json();
  assert.equal(matchStandings.selfReportedRows.length, 1);
  const savedMatchRow = matchStandings.selfReportedRows[0];
  assert.ok(
    savedMatchRow.matchStats?.elo > 1200,
    `Persisted Elo must be > 1200, got ${savedMatchRow.matchStats?.elo}`,
  );
  assert.equal(savedMatchRow.matchStats?.wins, 1);
  assert.equal(savedMatchRow.matchStats?.kills, 5);
  assert.equal(savedMatchRow.matchStats?.deaths, 1);
  assert.equal(savedMatchRow.matchStats?.assists, 3);

  // 2. Racing metrics round-trip via submit_self_reported.
  const raceMetrics = {
    laps: 3,
    bestLapMs: 41250,
    splitsMs: [13500, 14100, 13650],
  };
  const racePost = await leagueResponse(
    makeLeaguePost(`${ORIGIN}/try/league/api?scope=maze-race&boardId=speedrun`, {
      op: "submit_self_reported",
      boardId: "speedrun",
      score: 41250,
      metric: "timeMs",
      sortDirection: "asc",
      metrics: raceMetrics,
    }),
    storage,
    alice,
    admit,
  );
  assert.equal(
    racePost.status,
    200,
    `submit_self_reported racing metrics failed with ${racePost.status}: ${await racePost.clone().text()}`,
  );

  const raceGet = await leagueResponse(
    new Request(`${ORIGIN}/try/league/api?scope=maze-race&boardId=speedrun&includeSelfReported=1`),
    storage,
    alice,
    admit,
  );
  assert.equal(raceGet.status, 200);
  const raceStandings = await raceGet.json();
  assert.equal(raceStandings.selfReportedRows.length, 1);
  const savedRaceMetrics = raceStandings.selfReportedRows[0].metrics;
  assert.equal(savedRaceMetrics?.laps, 3, "laps must round-trip cleanly");
  assert.equal(savedRaceMetrics?.bestLapMs, 41250, "bestLapMs must round-trip cleanly");
  assert.deepEqual(
    savedRaceMetrics?.splitsMs,
    [13500, 14100, 13650],
    "splitsMs array must round-trip cleanly",
  );
});

test("R8-F10.2 [/try/system/ Multi-Metric & Elo UI] system/index.html has all 7 metric inputs and system/system.mjs calls record_match and renders full multi-metric rows", async () => {
  const indexHtml = readRepoText("pkgs/id-explorer/system/index.html");
  const systemSrc = stripJsComments(readRepoText("pkgs/id-explorer/system/system.mjs"));

  const requiredIds = [
    "pb-outcome",
    "pb-draws",
    "pb-opponent-elo",
    "pb-opponent-id",
    "pb-laps",
    "pb-best-lap-ms",
    "pb-splits-ms",
  ];
  const missingIds = requiredIds.filter((id) => !hasHtmlElementId(indexHtml, id));
  assert.equal(
    missingIds.length,
    0,
    `system/index.html is missing required multi-metric/match inputs: [${missingIds.join(", ")}]`,
  );

  // system.mjs must send op: "record_match" for competitive matches.
  assert.match(
    systemSrc,
    /\bop\s*:\s*["']record_match["']/,
    'system/system.mjs must submit competitive matches using op: "record_match" so Elo updates from /try/system/',
  );

  // Inspect leaderboard row rendering inside refreshLeaderboardDrawer.
  const drawerIdx = systemSrc.indexOf("function refreshLeaderboardDrawer");
  assert.ok(drawerIdx !== -1, "system/system.mjs must define refreshLeaderboardDrawer");
  const drawerBlock = extractBraceBlock(systemSrc, drawerIdx);

  const requiredRowMetrics = [
    { name: "W-L-D (wins/losses)", re: /\bwins\b[\s\S]*\blosses\b|\bW-.*L/ },
    { name: "Elo", re: /\belo\b/i },
    { name: "laps", re: /\blaps\b/ },
    { name: "bestLapMs", re: /\bbestLapMs\b/ },
    { name: "splitsMs", re: /\bsplitsMs\b/ },
    { name: "level", re: /\blevel\b/ },
    { name: "completionPct", re: /\bcompletionPct\b/ },
  ];
  const missingRowMetrics = requiredRowMetrics
    .filter(({ re }) => !re.test(drawerBlock))
    .map(({ name }) => name);
  assert.equal(
    missingRowMetrics.length,
    0,
    `system/system.mjs refreshLeaderboardDrawer() must render all multi-metric fields in leaderboard rows; missing: [${missingRowMetrics.join(", ")}]`,
  );
});

test("R8-F10.3 [/try/super/ Cabinet Multi-Metric & Submit UI] super/cabinet.mjs renders secondary Elo/bestLapMs/splitsMs/completionPct and provides submit form for submit_self_reported & record_match", async () => {
  const cabinetSrc = stripJsComments(readRepoText("pkgs/id-explorer/super/cabinet.mjs"));

  // Scope secondary metric rendering check specifically to the detailParts formatter block.
  const detailIdx = cabinetSrc.indexOf("detailParts");
  assert.ok(detailIdx !== -1, "super/cabinet.mjs must format leaderboard row detailParts");
  const detailEndIdx = cabinetSrc.indexOf("drawer.append(item)", detailIdx);
  const detailSlice =
    detailEndIdx !== -1
      ? cabinetSrc.slice(detailIdx, detailEndIdx)
      : cabinetSrc.slice(detailIdx, detailIdx + 2500);

  const requiredRenderedFields = [
    { name: "secondary Elo", re: /\belo\b/i },
    { name: "bestLapMs", re: /\bbestLapMs\b/ },
    { name: "splitsMs", re: /\bsplitsMs\b/ },
    { name: "completionPct", re: /\bcompletionPct\b/ },
  ];
  const missingDisplay = requiredRenderedFields
    .filter(({ re }) => !re.test(detailSlice))
    .map(({ name }) => name);
  assert.equal(
    missingDisplay.length,
    0,
    `super/cabinet.mjs detailParts formatter must render secondary multi-metric fields; missing: [${missingDisplay.join(", ")}]`,
  );

  // Must expose a leaderboard submit form calling BOTH submit_self_reported AND record_match.
  assert.match(
    cabinetSrc,
    /["']submit_self_reported["']/,
    'super/cabinet.mjs must provide a cabinet leaderboard submit form calling op: "submit_self_reported"',
  );
  assert.match(
    cabinetSrc,
    /["']record_match["']/,
    'super/cabinet.mjs must provide a cabinet leaderboard submit form calling op: "record_match"',
  );
  assert.match(
    cabinetSrc,
    /\/try\/league\/api\?scope=/,
    "super/cabinet.mjs submit form must POST to /try/league/api?scope=...",
  );
});

test("R8-F10.4 [/try/store/ Launchpad Multi-Metric & Submit UI] store/store.mjs renders splitsMs in formatLeaderboardDetails and exposes submit inputs for laps, bestLapMs, splitsMs, opponentElo, opponentId, level", async () => {
  const storeSrc = stripJsComments(readRepoText("pkgs/id-explorer/store/store.mjs"));

  const fmtIdx = storeSrc.indexOf("function formatLeaderboardDetails");
  assert.ok(fmtIdx !== -1, "store/store.mjs must define formatLeaderboardDetails");
  const fmtBlock = extractBraceBlock(storeSrc, fmtIdx);
  assert.match(
    fmtBlock,
    /\bsplitsMs\b/,
    "store/store.mjs formatLeaderboardDetails() must render splitsMs",
  );

  const sectionIdx = storeSrc.indexOf("function renderLeaderboardSection");
  assert.ok(sectionIdx !== -1, "store/store.mjs must define renderLeaderboardSection");
  const sectionBlock = extractBraceBlock(storeSrc, sectionIdx);

  // Extract submit-form portion inside renderLeaderboardSection.
  const formIdx = sectionBlock.indexOf("lb-submit-form");
  assert.ok(formIdx !== -1, "renderLeaderboardSection must render lb-submit-form");
  const formSlice = sectionBlock.slice(formIdx);

  const requiredSubmitFields = [
    "laps",
    "bestLapMs",
    "splitsMs",
    "opponentElo",
    "opponentId",
    "level",
  ];
  const missingSubmitFields = requiredSubmitFields.filter(
    (field) => !new RegExp(`\\b${field}\\b`).test(formSlice),
  );
  assert.equal(
    missingSubmitFields.length,
    0,
    `store/store.mjs leaderboard submit form must expose & wire inputs for [${requiredSubmitFields.join(", ")}]; missing: [${missingSubmitFields.join(", ")}]`,
  );
});

// ===========================================================================
// 4. Finding #11 + Pass-1 E3: Option 3 Default-Unhide Exception & Safe Telemetry
// ===========================================================================

test("R8-F11.1 [Option 3 Default-Unhide Exception] league.mjs auto-unhides selfReportedRows ONLY for unconfigured new ROMs (segregated from rows[]), keeping native Roc & utility apps hidden by default yet inspectable everywhere", async (t) => {
  const { leagueResponse } = await requireModule("src/league.mjs", ["leagueResponse"]);
  const storage = createMockStorage();
  t.after(() => storage.close());

  const alice = makeActor(11);
  const admit = () => true;

  // --- Case A: Unconfigured new ROM (valid <systemId>/<slug>, no RAM-watch descriptor, no native verified_roc scorer) ---
  const unconfiguredRomScope = "nes/sha256-ffffffffffffffffffffffffffffffff";
  const postRom = await leagueResponse(
    makeLeaguePost(
      `${ORIGIN}/try/league/api?scope=${encodeURIComponent(unconfiguredRomScope)}`,
      {
        op: "submit_self_reported",
        boardId: "main",
        score: 4200,
      },
    ),
    storage,
    alice,
    admit,
  );
  assert.equal(
    postRom.status,
    200,
    `Submitting self-reported score to unconfigured ROM failed: ${postRom.status} ${await postRom.clone().text()}`,
  );

  // Query standings WITHOUT passing includeSelfReported or trust.
  const getRomDefault = await leagueResponse(
    new Request(`${ORIGIN}/try/league/api?scope=${encodeURIComponent(unconfiguredRomScope)}`),
    storage,
    alice,
    admit,
  );
  assert.equal(getRomDefault.status, 200);
  const romBody = await getRomDefault.json();

  assert.equal(
    romBody.defaultIncludeSelfReported,
    true,
    `Unconfigured ROM scope "${unconfiguredRomScope}" must return defaultIncludeSelfReported === true, got ${JSON.stringify(romBody.defaultIncludeSelfReported)}`,
  );
  assert.equal(
    romBody.rows.length,
    0,
    `Self-reported entries must remain strictly segregated from verified rows[] (expected rows.length === 0, got ${romBody.rows.length})`,
  );
  assert.equal(
    romBody.selfReportedRows.length,
    1,
    `Unconfigured ROM standings must auto-unhide selfReportedRows by default (expected 1 entry, got ${romBody.selfReportedRows.length})`,
  );
  assert.equal(romBody.selfReportedRows[0].score, 4200);

  // --- Case B: Native-scored Roc app (asteroids) stays hidden by default ---
  const postAsteroids = await leagueResponse(
    makeLeaguePost(`${ORIGIN}/try/league/api?scope=asteroids`, {
      op: "submit_self_reported",
      boardId: "main",
      score: 9001,
    }),
    storage,
    alice,
    admit,
  );
  assert.equal(postAsteroids.status, 200);

  const getAsteroidsDefault = await leagueResponse(
    new Request(`${ORIGIN}/try/league/api?scope=asteroids`),
    storage,
    alice,
    admit,
  );
  assert.equal(getAsteroidsDefault.status, 200);
  const astDefault = await getAsteroidsDefault.json();
  assert.equal(
    astDefault.defaultIncludeSelfReported,
    false,
    `Native-scored Roc app "asteroids" must return defaultIncludeSelfReported === false, got ${JSON.stringify(astDefault.defaultIncludeSelfReported)}`,
  );
  assert.equal(
    astDefault.selfReportedRows.length,
    0,
    "Native-scored Roc app must hide selfReportedRows by default",
  );

  const getAsteroidsExplicit = await leagueResponse(
    new Request(`${ORIGIN}/try/league/api?scope=asteroids&includeSelfReported=1`),
    storage,
    alice,
    admit,
  );
  assert.equal(getAsteroidsExplicit.status, 200);
  const astExplicit = await getAsteroidsExplicit.json();
  assert.equal(astExplicit.selfReportedRows.length, 1);
  assert.equal(astExplicit.selfReportedRows[0].score, 9001);

  // --- Case C: Non-scoring utility app (bill-split) hidden by default, inspectable on demand ---
  const postUtility = await leagueResponse(
    makeLeaguePost(`${ORIGIN}/try/league/api?scope=bill-split`, {
      op: "submit_self_reported",
      boardId: "main",
      score: 100,
    }),
    storage,
    alice,
    admit,
  );
  assert.equal(postUtility.status, 200);

  const getUtilityDefault = await leagueResponse(
    new Request(`${ORIGIN}/try/league/api?scope=bill-split`),
    storage,
    alice,
    admit,
  );
  assert.equal(getUtilityDefault.status, 200);
  const utilDefault = await getUtilityDefault.json();
  assert.equal(
    utilDefault.defaultIncludeSelfReported,
    false,
    `Non-scoring utility "bill-split" must return defaultIncludeSelfReported === false, got ${JSON.stringify(utilDefault.defaultIncludeSelfReported)}`,
  );
  assert.equal(utilDefault.selfReportedRows.length, 0);

  const getUtilityExplicit = await leagueResponse(
    new Request(`${ORIGIN}/try/league/api?scope=bill-split&includeSelfReported=1`),
    storage,
    alice,
    admit,
  );
  assert.equal(getUtilityExplicit.status, 200);
  const utilExplicit = await getUtilityExplicit.json();
  assert.equal(
    utilExplicit.selfReportedRows.length,
    1,
    "Explicit includeSelfReported=1 must allow looking up self-reported entries even on a non-scoring utility app",
  );
  assert.equal(utilExplicit.selfReportedRows[0].score, 100);
});

test("R8-F11.2 [Safe enableTelemetry & Zero-Impact Telemetry] system/system.mjs does not hardcode enableTelemetry: false, system/index.html has #toggle-vm-telemetry, and platforms/vm-telemetry.mjs is zero-impact", async () => {
  // 1. Opaque-box functional verification of platforms/vm-telemetry.mjs.
  const telemetry = await requireModule("platforms/vm-telemetry.mjs", [
    "TELEMETRY_SCHEMA",
    "parseTelemetryTraceLine",
    "extractTraceTelemetryEvents",
    "createTelemetryCollector",
  ]);
  assert.equal(telemetry.TELEMETRY_SCHEMA, "id.vm-telemetry/v1");

  const parsed = telemetry.parseTelemetryTraceLine("@IDTV1:score,0,1500,2,0,0,120");
  assert.deepEqual(parsed, {
    frame: 120,
    kind: "score",
    boardId: 0,
    value: 1500,
    aux1: 2,
    aux2: 0,
    flags: 0,
  });
  assert.equal(
    telemetry.parseTelemetryTraceLine("normal trace log without prefix"),
    null,
    "Non-prefixed trace lines must be ignored with zero impact",
  );
  const extracted = telemetry.extractTraceTelemetryEvents([
    "boot ok",
    "@IDTV1:level,0,3,0,0,0,45",
    "score=9999",
    "@IDTV1:finish,1,41250,3,0,0,600",
  ]);
  assert.equal(extracted.length, 2);
  assert.equal(extracted[0].kind, "level");
  assert.equal(extracted[1].kind, "finish");
  assert.equal(extracted[1].value, 41250);

  const collector = telemetry.createTelemetryCollector();
  assert.equal(collector.pushAbiCall(10, 0, 0, 500, 0, 0, 0, 0), true);
  assert.equal(collector.pushAbiCall(11, 99, 0, 500, 0, 0, 0, 0), false);
  assert.equal(collector.list().length, 1);

  // 2. Live zero-impact verification on WASM-4 cart that does NOT import env.id_telemetry_v1.
  const vmReplay = await requireModule("platforms/vm-replay.mjs", [
    "createRecordedAdapter",
  ]);
  const cartBytes = buildMinimalWasm4Cart({ scoreValue: 77, writeDisk: true });
  const runWasm4 = async (enableTelemetry) => {
    const raw = await createSystemAdapter("wasm4");
    const wrapped = vmReplay.createRecordedAdapter(raw, {
      systemId: "wasm4",
      cartridgeId: "wasm4/r8-zero-impact-check",
      enableTelemetry,
    });
    await wrapped.load(cartBytes, { title: "Zero Impact Check" });
    for (let i = 0; i < 4; i++) wrapped.runFrame(16.666);
    const frame = wrapped.getFrame();
    const ram = wrapped.readMemory(0x2000, 4);
    const fbBytes = frame?.rgba || frame?.pixels || frame?.buffer || frame;
    assert.ok(fbBytes && fbBytes.byteLength > 0, "Expected non-empty WASM-4 framebuffer");
    const fbHash = sha256Hex(fbBytes instanceof Uint8Array ? fbBytes : new Uint8Array(fbBytes));
    const ramHash = sha256Hex(ram);
    wrapped.eject?.();
    return { fbHash, ramHash };
  };
  const offRun = await runWasm4(false);
  const onRun = await runWasm4(true);
  assert.equal(
    onRun.fbHash,
    offRun.fbHash,
    "Enabling telemetry on a standard WASM-4 cart without env.id_telemetry_v1 import must have zero framebuffer impact",
  );
  assert.equal(
    onRun.ramHash,
    offRun.ramHash,
    "Enabling telemetry on a standard WASM-4 cart without env.id_telemetry_v1 import must have zero RAM impact",
  );

  // 3. UI & wiring assertions: #toggle-vm-telemetry exists and enableTelemetry: false is NOT hardcoded.
  const indexHtml = readRepoText("pkgs/id-explorer/system/index.html");
  const systemSrc = stripJsComments(readRepoText("pkgs/id-explorer/system/system.mjs"));

  assert.ok(
    hasCheckboxWithId(indexHtml, "toggle-vm-telemetry"),
    'system/index.html must include <input id="toggle-vm-telemetry" type="checkbox">',
  );

  const wrapIdx = systemSrc.indexOf("function wrapAdapterForCartridge");
  assert.ok(wrapIdx !== -1, "system/system.mjs must define wrapAdapterForCartridge");
  const wrapBlock = extractBraceBlock(systemSrc, wrapIdx);

  const createCallIdx = wrapBlock.indexOf("createRecordedAdapter(");
  assert.ok(
    createCallIdx !== -1,
    "system/system.mjs wrapAdapterForCartridge() must call createRecordedAdapter(...)",
  );
  const createCallArgs = extractParenBlock(wrapBlock, createCallIdx);

  assert.match(
    createCallArgs,
    /\benableTelemetry\b/,
    "system/system.mjs wrapAdapterForCartridge() must pass enableTelemetry into createRecordedAdapter(...)",
  );
  assert.doesNotMatch(
    createCallArgs,
    /\benableTelemetry\s*:\s*false\b/,
    "system/system.mjs createRecordedAdapter(...) call site must NOT hardcode enableTelemetry: false (uxn default-false policy belongs outside the hardcoded call literal)",
  );
  assert.match(
    systemSrc,
    /toggle-vm-telemetry/,
    "system/system.mjs must wire #toggle-vm-telemetry into the safe telemetry opt-in policy",
  );
});

test("R8-F11.3 [Option 3 Frontend Auto-Unhide] /try/system/, /try/store/, and /try/super/ consume defaultIncludeSelfReported from /try/league/api for unconfigured new ROMs", async () => {
  // 1. /try/system/ (system/system.mjs): refreshLeaderboardDrawer() must read defaultIncludeSelfReported
  //    from the /try/league/api standings payload to auto-unhide segregated selfReportedRows on initial load.
  const systemSrc = stripJsComments(readRepoText("pkgs/id-explorer/system/system.mjs"));
  const sysDrawerIdx = systemSrc.indexOf("function refreshLeaderboardDrawer");
  assert.ok(sysDrawerIdx !== -1, "system/system.mjs must define refreshLeaderboardDrawer");
  const sysDrawerBlock = extractBraceBlock(systemSrc, sysDrawerIdx);
  assert.match(
    sysDrawerBlock,
    /\bdefaultIncludeSelfReported\b/,
    "system/system.mjs refreshLeaderboardDrawer() must consume defaultIncludeSelfReported from /try/league/api standings response so unconfigured new ROMs auto-unhide their fallback board on initial load",
  );

  // 2. /try/store/ (store/store.mjs): renderLeaderboardSection() must read defaultIncludeSelfReported
  //    from the /try/league/api standings payload to auto-unhide segregated selfReportedRows on initial load.
  const storeSrc = stripJsComments(readRepoText("pkgs/id-explorer/store/store.mjs"));
  const storeSectionIdx = storeSrc.indexOf("function renderLeaderboardSection");
  assert.ok(storeSectionIdx !== -1, "store/store.mjs must define renderLeaderboardSection");
  const storeSectionBlock = extractBraceBlock(storeSrc, storeSectionIdx);
  assert.match(
    storeSectionBlock,
    /\bdefaultIncludeSelfReported\b/,
    "store/store.mjs renderLeaderboardSection() must consume defaultIncludeSelfReported from /try/league/api standings response so unconfigured new ROMs auto-unhide their fallback board on initial load",
  );

  // 3. /try/super/ (super/cabinet.mjs): must consume defaultIncludeSelfReported in source AND behaviorally in fetchCabinetScores().
  const cabinetSrc = stripJsComments(readRepoText("pkgs/id-explorer/super/cabinet.mjs"));
  assert.match(
    cabinetSrc,
    /\bdefaultIncludeSelfReported\b/,
    "super/cabinet.mjs must consume defaultIncludeSelfReported from /try/league/api standings response so unconfigured new ROMs auto-unhide their fallback board on initial load",
  );

  const { fetchCabinetScores } = await requireModule("super/cabinet.mjs", [
    "fetchCabinetScores",
  ]);
  const unconfiguredScope = "nes/sha256-ffffffffffffffffffffffffffffffff";
  const selfRow = {
    playerId: makeActor(77).id,
    displayName: "UnconfiguredRomPlayer",
    score: 4200,
    trust: "self_reported",
    verificationTier: "self_reported",
  };
  const makeMockFetch = (defaultIncludeSelfReported) => async (url) => {
    const urlStr = String(url);
    if (urlStr.includes("/try/league/api")) {
      return new Response(
        JSON.stringify({
          ok: true,
          scope: unconfiguredScope,
          boardId: "main",
          defaultIncludeSelfReported,
          selfReportedAvailable: true,
          rows: [],
          selfReportedRows: [selfRow],
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    }
    return new Response(JSON.stringify({ items: [] }), {
      status: 200,
      headers: { "content-type": "application/json" },
    });
  };

  const autoRes = await fetchCabinetScores(
    { id: unconfiguredScope },
    { fetchImpl: makeMockFetch(true) },
  );
  assert.equal(
    autoRes.online,
    true,
    "super/cabinet.mjs fetchCabinetScores() should succeed against mock /try/league/api",
  );
  const surfacedSelfRow = autoRes.scores.some(
    (r) => r.score === 4200 && r.verificationTier === "self_reported",
  );
  assert.ok(
    autoRes.defaultIncludeSelfReported === true || surfacedSelfRow,
    `super/cabinet.mjs fetchCabinetScores() must consume defaultIncludeSelfReported: true (propagate defaultIncludeSelfReported === true or surface segregated self_reported rows); got defaultIncludeSelfReported=${JSON.stringify(autoRes.defaultIncludeSelfReported)}, scores=${JSON.stringify(autoRes.scores)}`,
  );
  for (const r of autoRes.scores) {
    if (r.score === 4200) {
      assert.equal(
        r.verificationTier,
        "self_reported",
        "Auto-unhidden fallback row in Super cabinet must stay badged as self_reported (never verified)",
      );
    }
  }

  // Negative oracle: when defaultIncludeSelfReported is false, fetchCabinetScores must NOT auto-unhide selfReportedRows.
  const hiddenRes = await fetchCabinetScores(
    { id: unconfiguredScope },
    { fetchImpl: makeMockFetch(false) },
  );
  assert.equal(hiddenRes.online, true);
  assert.equal(
    hiddenRes.scores.length,
    0,
    "super/cabinet.mjs fetchCabinetScores() must keep self-reported rows hidden when defaultIncludeSelfReported is false",
  );
});
