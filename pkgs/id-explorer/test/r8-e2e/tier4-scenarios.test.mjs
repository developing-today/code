// Round 8 Independent Opaque-Box E2E Suite — Tier 4: Real-World End-to-End Application Scenarios
// Covers all 4 user/operator journeys spanning Pass-1 A1–E6 and Master Findings #1–#19.
// Runs independently under plain `node --test` with zero skipped tests and zero network calls.

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, test } from "node:test";

import {
  ALL_25_SYSTEMS,
  ID_DIR,
  ID_EXPLORER_DIR,
  WT_ROOT,
  buildCorruptMzExe,
  buildMinimalGbaMode5Rom,
  buildMinimalNesRom,
  buildMinimalWasm4Cart,
  buildValidMzExe,
  catalogDb,
  createFakeAudioContext,
  createFakeDom,
  createMockD1Database,
  createMockR2Bucket,
  createMockStorage,
  createSystemAdapter,
  createTempDir,
  isCommitPinnedGitHubBlobUrl,
  isCommitPinnedGitHubTreeUrl,
  isCommitPinnedVendorUrl,
  readRepoJson,
  readRepoText,
  requireFile,
  requireModule,
  runPython,
  runRocTest,
  sha256Hex,
  stripJsComments,
} from "./harness.mjs";

// ---------------------------------------------------------------------------
// Local pure helpers (JSONC parsing & file/DOM utilities)
// ---------------------------------------------------------------------------

function parseJsonc(raw) {
  let out = "";
  let inString = false;
  let escaped = false;
  let i = 0;
  while (i < raw.length) {
    const ch = raw[i];
    const next = raw[i + 1];
    if (inString) {
      out += ch;
      if (escaped) {
        escaped = false;
      } else if (ch === "\\") {
        escaped = true;
      } else if (ch === '"') {
        inString = false;
      }
      i += 1;
      continue;
    }
    if (ch === '"') {
      inString = true;
      out += ch;
      i += 1;
      continue;
    }
    if (ch === "/" && next === "/") {
      i += 2;
      while (i < raw.length && raw[i] !== "\n") i += 1;
      continue;
    }
    if (ch === "/" && next === "*") {
      i += 2;
      while (i < raw.length && !(raw[i] === "*" && raw[i + 1] === "/")) i += 1;
      i += 2;
      continue;
    }
    out += ch;
    i += 1;
  }
  const withoutTrailingCommas = out.replace(/,\s*([}\]])/g, "$1");
  return JSON.parse(withoutTrailingCommas);
}

function createMemoryStorage() {
  const map = new Map();
  return {
    getItem(k) {
      return map.has(String(k)) ? map.get(String(k)) : null;
    },
    setItem(k, v) {
      map.set(String(k), String(v));
    },
    removeItem(k) {
      map.delete(String(k));
    },
  };
}

function extractBalancedBlock(source, openIdx, openChar, closeChar) {
  if (openIdx < 0 || source[openIdx] !== openChar) return null;
  let depth = 0;
  let quote = null;
  let escaped = false;
  for (let i = openIdx; i < source.length; i += 1) {
    const ch = source[i];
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
    if (ch === "'" || ch === '"' || ch === "`") {
      quote = ch;
      continue;
    }
    if (ch === openChar) {
      depth += 1;
    } else if (ch === closeChar) {
      depth -= 1;
      if (depth === 0) return source.slice(openIdx, i + 1);
    }
  }
  return null;
}

function extractBalancedCall(source, fnName) {
  const re = new RegExp(`\\b${fnName}\\s*\\(`, "g");
  let match;
  while ((match = re.exec(source)) !== null) {
    const before = source.slice(Math.max(0, match.index - 24), match.index);
    if (/\bfunction\s+$/.test(before)) continue;
    const parenIdx = source.indexOf("(", match.index);
    const block = extractBalancedBlock(source, parenIdx, "(", ")");
    if (block) return block;
  }
  return null;
}

function extractFunctionBody(source, fnName) {
  const re = new RegExp(`\\bfunction\\s+${fnName}\\s*\\(`);
  const match = re.exec(source);
  if (!match) return null;
  const parenIdx = source.indexOf("(", match.index);
  const params = extractBalancedBlock(source, parenIdx, "(", ")");
  if (!params) return null;
  const braceIdx = source.indexOf("{", parenIdx + params.length);
  if (braceIdx < 0) return null;
  return extractBalancedBlock(source, braceIdx, "{", "}");
}

function hasMetricPropertyRead(source, prop) {
  const dotOrBracketRe = new RegExp(`(?:\\?\\.|\\.)\\s*${prop}\\b|\\[\\s*["']${prop}["']\\s*\\]`);
  const destructureRe = new RegExp(
    `\\{\\s*(?:[A-Za-z_$][\\w$]*(?:\\s*:\\s*[A-Za-z_$][\\w$]*)?(?:\\s*=[^,}]+)?\\s*,\\s*)*${prop}\\b\\s*(?:[,}:]|=)`,
  );
  return dotOrBracketRe.test(source) || destructureRe.test(source);
}

function readAllAppRocSourcesSync(appId) {
  const appDir = resolve(ID_DIR, "apps", appId);
  if (!existsSync(appDir)) return "";
  const chunks = [];
  const walk = (dir) => {
    for (const ent of readdirSync(dir, { withFileTypes: true })) {
      const full = join(dir, ent.name);
      if (ent.isDirectory()) {
        if (ent.name === "target" || ent.name === "node_modules" || ent.name === ".git") continue;
        walk(full);
      } else if (ent.isFile() && ent.name.endsWith(".roc")) {
        chunks.push(readFileSync(full, "utf8"));
      }
    }
  };
  walk(appDir);
  return chunks.join("\n");
}

const EVENT_AUDIO_8_SYSTEMS = Object.freeze([
  "tic80",
  "pico8",
  "liko12",
  "pyxel",
  "lowres-nx",
  "vircon32",
  "zzt",
  "makecode-arcade",
]);

const RETRO_CONSOLE_9_SYSTEMS = Object.freeze([
  "nes",
  "gb",
  "gbc",
  "gba",
  "dos",
  "snes",
  "genesis",
  "psx",
  "n64",
]);

const PREVIOUSLY_MISSING_APP_RESULT_23_GAMES = Object.freeze([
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
]);

const PREVIOUSLY_ZERO_COVERAGE_12_VMS = Object.freeze([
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
]);

// ===========================================================================
// Scenario 1 — Launchpad Discovery, Search, Provenance & First-Load Attribution
// [Pass-1 A1–A5, B1–B4, D6; Findings #1, #3, #4, #12, #13]
// ===========================================================================

describe("Scenario 1 — Launchpad Discovery, Search, Provenance & First-Load Attribution Journey", () => {
  test("1.1 Launchpad catalog exposes >=418 visible listings with taxonomy/usage stats, 100% commit-SHA-pinned sourceUrl & licenseUrl, and clickable first-load toast (oracle: Pass-1 A1-A2, B1-B2, B4; Finding #13)", async (t) => {
    const { discoverCatalog, storeResponse } = await requireModule("src/store.mjs", [
      "discoverCatalog",
      "storeResponse",
    ]);
    const { showWebNoticeToast, isFirstLoadNoticeHidden, setFirstLoadNoticeHidden } = await requireModule(
      "platforms/first-load-notice.mjs",
      ["showWebNoticeToast", "isFirstLoadNoticeHidden", "setFirstLoadNoticeHidden"],
    );

    const discovered = discoverCatalog({ includeFixtures: false });
    const discoveredApps = Array.isArray(discovered) ? discovered : discovered?.apps ?? [];
    assert.ok(discoveredApps.length >= 418, `Expected >= 418 visible discovered apps, got ${discoveredApps.length}`);

    // Live Store API catalog response carries taxonomy, provenance, and usage stats
    const db = catalogDb();
    t.after(() => db.close());
    const guest = { id: "u-" + "0".repeat(64), admin: false, guest: true };
    const assets = { fetch: () => new Response(null, { status: 404 }) };
    const apiRes = await storeResponse(
      new Request("https://id.test/try/store/api"),
      db,
      guest,
      assets,
    );
    assert.equal(apiRes.status, 200, "GET /try/store/api must return HTTP 200");
    const apiBody = await apiRes.json();
    const listings = (apiBody.listings ?? []).filter((x) => !x.hidden);
    assert.ok(listings.length >= 418, `Store API expected >= 418 visible listings, got ${listings.length}`);

    // Rich taxonomy across visible listings
    const categories = new Set();
    const tags = new Set();
    const genres = new Set();
    for (const item of listings) {
      if (typeof item.category === "string" && item.category.trim()) categories.add(item.category.trim());
      if (Array.isArray(item.tags)) {
        for (const tag of item.tags) {
          if (typeof tag === "string" && tag.trim()) tags.add(tag.trim());
        }
      }
      if (Array.isArray(item.genres)) {
        for (const g of item.genres) {
          if (typeof g === "string" && g.trim()) genres.add(g.trim());
        }
      }
      if (typeof item.primaryGenre === "string" && item.primaryGenre.trim()) {
        genres.add(item.primaryGenre.trim());
      }
    }
    assert.ok(categories.size >= 5, `Expected >= 5 distinct categories, got ${categories.size}`);
    assert.ok(tags.size >= 50, `Expected >= 50 distinct tags, got ${tags.size}`);
    assert.ok(genres.size >= 20, `Expected >= 20 distinct genres, got ${genres.size}`);

    const sample = listings.find((x) => x.id === "asteroids") ?? listings[0];
    assert.equal(typeof sample.users, "number", "Listing must expose numeric unique users count");
    assert.equal(typeof sample.opens, "number", "Listing must expose numeric total opens count");
    assert.equal(typeof sample.playHours, "number", "Listing must expose numeric hours of play");
    assert.equal(typeof sample.replays, "number", "Listing must expose numeric saved replays count");

    // 100% commit-SHA-pinned sourceUrl on repo-owned listings (never branch/tag)
    const repoOwned = listings.filter((x) => x.namespace === "id");
    assert.ok(repoOwned.length >= 400, `Expected >= 400 repo-owned listings, got ${repoOwned.length}`);
    const unpinnedSource = repoOwned.filter(
      (x) => !isCommitPinnedGitHubTreeUrl(x.sourceUrl) && !isCommitPinnedGitHubBlobUrl(x.sourceUrl),
    );
    assert.equal(
      unpinnedSource.length,
      0,
      `Found ${unpinnedSource.length}/${repoOwned.length} repo listings without commit-SHA-pinned sourceUrl (sample: ${unpinnedSource
        .slice(0, 5)
        .map((x) => `${x.id}=${x.sourceUrl}`)
        .join(", ")})`,
    );

    // 100% commit-SHA-pinned licenseUrl on every visible listing (Finding #13 / Pass-1 B2)
    const unpinnedLicense = listings.filter((x) => !isCommitPinnedGitHubBlobUrl(x.licenseUrl));
    assert.equal(
      unpinnedLicense.length,
      0,
      `Found ${unpinnedLicense.length}/${listings.length} listings missing commit-SHA-pinned licenseUrl (sample: ${unpinnedLicense
        .slice(0, 5)
        .map((x) => `${x.id}=${x.licenseUrl}`)
        .join(", ")})`,
    );

    // First-load web attribution toast renders clickable licenseUrl link & honors hide setting
    const dom = createFakeDom();
    t.after(() => dom.restore());
    const storage = createMemoryStorage();
    const chosen = listings.find((x) => x.id === "asteroids") ?? listings[0];
    const toastHandle = showWebNoticeToast({
      container: dom.document.body,
      title: chosen.title || chosen.id,
      license: chosen.license,
      licenseUrl: chosen.licenseUrl,
      author: chosen.author,
      copyright: chosen.copyright,
      sourceUrl: chosen.sourceUrl,
      storage,
      autoDismissMs: -1,
    });
    t.after(() => toastHandle.dismiss?.());
    assert.ok(
      toastHandle && toastHandle.dismissed === false && toastHandle.element != null,
      "First-load web notice toast must mount when not hidden",
    );
    const links = dom.document.body.querySelectorAll("a");
    assert.ok(
      links.some((a) => a.getAttribute("href") === chosen.licenseUrl),
      `First-load notice toast must render clickable <a> linking to commit-pinned licenseUrl (${chosen.licenseUrl})`,
    );
    toastHandle.dismiss?.();
    setFirstLoadNoticeHidden(true, storage);
    assert.equal(isFirstLoadNoticeHidden(storage), true);
    const suppressed = showWebNoticeToast({
      container: dom.document.body,
      title: chosen.title || chosen.id,
      license: chosen.license,
      licenseUrl: chosen.licenseUrl,
      storage,
      autoDismissMs: -1,
    });
    t.after(() => suppressed.dismiss?.());
    assert.equal(
      suppressed?.dismissed,
      true,
      "First-load notice must report dismissed: true when user enabled hide preference",
    );
    assert.equal(
      suppressed?.element,
      null,
      "First-load notice must return element: null when user enabled hide preference",
    );
  });

  test("1.2 Unified BM25 + autocomplete search, Workers AI + Atlas PM_SEARCH_DOOR_SVC bindings, and clean missile-command compile (oracle: Pass-1 A3-A5; Findings #1, #3)", async (t) => {
    const { storeResponse } = await requireModule("src/store.mjs", ["storeResponse"]);
    const { buildIndex, search, suggest, isSafeResultUrl } = await requireModule("store/search.mjs", [
      "buildIndex",
      "search",
      "suggest",
      "isSafeResultUrl",
    ]);

    const db = catalogDb();
    t.after(() => db.close());
    const guest = { id: "u-" + "0".repeat(64), admin: false, guest: true };
    const assets = { fetch: () => new Response(null, { status: 404 }) };
    const apiRes = await storeResponse(new Request("https://id.test/try/store/api"), db, guest, assets);
    const listings = ((await apiRes.json()).listings ?? []).filter((x) => !x.hidden);
    const index = buildIndex(listings);

    // Unified BM25 search scans app details and returns ranked results
    const searchRes = search(index, "asteroid", { limit: 10 });
    const hits = Array.isArray(searchRes) ? searchRes : searchRes?.results ?? searchRes?.hits ?? [];
    assert.ok(hits.length > 0, "BM25 unified search for 'asteroid' must return matches");
    assert.ok(
      hits.some((h) => (h.id ?? h.listing?.id) === "asteroids"),
      "BM25 search for 'asteroid' must rank 'asteroids'",
    );
    for (const hit of hits) {
      const launch = hit.launch ?? hit.url ?? hit.listing?.launch;
      if (launch) {
        assert.equal(isSafeResultUrl(launch), true, `Search result launch URL must be safe: ${launch}`);
      }
    }

    // Autocomplete dropdown suggestions
    const sugRes = suggest(index, "ast", { limit: 8 });
    const suggestions = Array.isArray(sugRes)
      ? sugRes
      : sugRes?.apps ?? sugRes?.suggestions ?? sugRes?.items ?? [];
    assert.ok(suggestions.length > 0, "Autocomplete suggest('ast') must return dropdown candidates");
    assert.ok(
      suggestions.some((s) => (s.id ?? s.listing?.id) === "asteroids"),
      "Autocomplete suggest('ast') must suggest 'asteroids'",
    );

    // wrangler.launchpad.jsonc has BOTH Workers AI (AI) AND Atlas service binding (PM_SEARCH_DOOR_SVC)
    const wranglerRaw = readRepoText("pkgs/id-explorer/wrangler.launchpad.jsonc");
    const wrangler = parseJsonc(wranglerRaw);
    assert.equal(wrangler?.ai?.binding, "AI", "wrangler.launchpad.jsonc must bind Workers AI as 'AI'");
    assert.ok(
      Array.isArray(wrangler?.services),
      "wrangler.launchpad.jsonc must declare top-level 'services' array for Atlas PM_SEARCH_DOOR_SVC",
    );
    const atlasSvc = wrangler.services.find((s) => s?.binding === "PM_SEARCH_DOOR_SVC");
    assert.ok(atlasSvc, "wrangler.launchpad.jsonc must configure PM_SEARCH_DOOR_SVC service binding");
    assert.equal(atlasSvc.service, "pm-search-door", "PM_SEARCH_DOOR_SVC must target service 'pm-search-door'");
    assert.equal(
      atlasSvc.entrypoint,
      "LaunchpadSearch",
      "PM_SEARCH_DOOR_SVC must target entrypoint 'LaunchpadSearch'",
    );

    // missile-command compiles cleanly with zero local shadowing of top-level `falling` (Finding #1)
    const mcSource = readRepoText("pkgs/id/apps/missile-command/game/Game.roc");
    const squareBlockMatch = /square\s*=\s*\|[\s\S]*?\n\}/.exec(mcSource);
    assert.ok(squareBlockMatch, "Expected square function in missile-command/game/Game.roc");
    assert.ok(
      !/^\s*falling\s*=/m.test(squareBlockMatch[0]),
      "missile-command/game/Game.roc `square` must not shadow top-level `falling` binding (breaks CI nightly roc)",
    );
    const rocResult = runRocTest("missile-command");
    assert.equal(
      rocResult.status,
      0,
      `roc test missile-command failed:\n${rocResult.stdout}\n${rocResult.stderr}`,
    );
  });

  test("1.3 Deploy provenance pipeline builds deploy.pack, persists all nodes to GRAPH D1 + GRAPH_BLOBS R2, and wires /try/provenance/deploy (oracle: Pass-1 D6; Finding #4)", async (t) => {
    const scriptPath = requireFile("pkgs/id-explorer/scripts/build-deploy-provenance.mjs");
    const { ingestProvenanceGraph, PROVENANCE_SCHEMAS } = await requireModule("src/provenance-graph.mjs", [
      "ingestProvenanceGraph",
      "PROVENANCE_SCHEMAS",
    ]);
    const { unpack } = await requireModule("graph/pack.mjs", ["unpack"]);

    const tmpDir = createTempDir("r8-e2e-deploy-prov-");
    t.after(() => rmSync(tmpDir, { recursive: true, force: true }));
    const outPack = join(tmpDir, "deploy.pack");
    const outJson = join(tmpDir, "deploy.json");
    const commitSha = "19fb77cc32ffff53e292d35e0d2389910a15a9d8";
    const dtRepoUrl = "https://git.security.cab/developing-today/code.git";

    execFileSync(
      process.execPath,
      [
        scriptPath,
        "--commit",
        commitSha,
        "--dt-repo-url",
        dtRepoUrl,
        "--out-pack",
        outPack,
        "--out-json",
        outJson,
      ],
      { cwd: ID_EXPLORER_DIR, encoding: "utf8" },
    );

    assert.ok(existsSync(outPack), "build-deploy-provenance.mjs must write deploy.pack");
    assert.ok(existsSync(outJson), "build-deploy-provenance.mjs must write deploy.json");

    const packBytes = new Uint8Array(readFileSync(outPack));
    const summary = JSON.parse(readFileSync(outJson, "utf8"));
    const unpacked = unpack(packBytes);
    assert.ok(unpacked.objects instanceof Map && unpacked.objects.size >= 8, "deploy.pack must unpack provenance objects");

    // Verify all required provenance node schemas exist in the packed graph
    const labels = new Set([...unpacked.objects.values()].map((obj) => obj?.label).filter(Boolean));
    for (const requiredSchema of [
      PROVENANCE_SCHEMAS.REPO,
      PROVENANCE_SCHEMAS.GITHUB_REPO,
      PROVENANCE_SCHEMAS.DT_REPO,
      PROVENANCE_SCHEMAS.GIT_COMMIT,
      PROVENANCE_SCHEMAS.DEPLOY_RECORD,
      PROVENANCE_SCHEMAS.SPDX_LICENSE,
      PROVENANCE_SCHEMAS.LICENSE_FILE,
    ]) {
      assert.ok(labels.has(requiredSchema), `deploy.pack missing required provenance schema node: ${requiredSchema}`);
    }

    // Verify content-addressed LicenseFile blobs match actual repo LICENSE-MIT, LICENSE-APACHE-2.0, NOTICE
    const packedBlobContents = [...unpacked.blobs.values()].map((b) => Buffer.from(b).toString("utf8"));
    for (const licPath of ["LICENSE-MIT", "LICENSE-APACHE-2.0", "NOTICE"]) {
      const expectedText = readRepoText(licPath);
      assert.ok(
        packedBlobContents.includes(expectedText),
        `deploy.pack missing exact content-addressed blob for ${licPath}`,
      );
    }

    // Persist into mock D1 (GRAPH) + mock R2 (GRAPH_BLOBS)
    const d1 = createMockD1Database();
    t.after(() => d1.close());
    const r2 = createMockR2Bucket();
    const ingested = await ingestProvenanceGraph(d1, r2, packBytes, {
      actor: "id:deploy",
      room: "deploy-provenance",
      createPackRoot: true,
    });
    assert.equal(ingested.persisted, true, "ingestProvenanceGraph must persist deploy.pack to D1 + R2");
    assert.ok(r2.store.size > 0, "GRAPH_BLOBS R2 bucket must store provenance blobs");

    const idSummary = summary.ids ?? summary;
    for (const key of ["repoId", "githubRepoId", "dtRepoId", "commitId", "deployId"]) {
      const id = idSummary[key];
      assert.ok(typeof id === "string" && id.length > 0, `deploy.json missing ids.${key}`);
      const row = await d1.prepare("SELECT id FROM objects WHERE id = ?").bind(id).first();
      assert.ok(row && row.id === id, `D1 GRAPH objects table missing persisted ${key} (${id})`);
    }

    // Verify Worker route `/try/provenance/deploy` & CI workflow integration
    const publicSrc = stripJsComments(readRepoText("pkgs/id-explorer/src/public.ts"));
    assert.ok(
      publicSrc.includes("/try/provenance/deploy"),
      "src/public.ts must expose /try/provenance/deploy endpoint",
    );
    assert.ok(
      publicSrc.includes("ingestProvenanceGraph"),
      "src/public.ts must persist deploy provenance via ingestProvenanceGraph",
    );
    const workflowSrc = readRepoText(".github/workflows/id-explorer-deploy.yml");
    assert.ok(
      workflowSrc.includes("build-deploy-provenance.mjs"),
      "id-explorer-deploy.yml must invoke scripts/build-deploy-provenance.mjs",
    );
    assert.ok(
      workflowSrc.includes("/try/provenance/deploy"),
      "id-explorer-deploy.yml must verify live /try/provenance/deploy persistence",
    );
  });
});

// ===========================================================================
// Scenario 2 — Full Emulator Session (`/try/system/`) Across All 25 VMs
// [Pass-1 B1–B3, C1–C7, E1–E5; Findings #5, #7, #8, #10, #11, #13, #18, #19A]
// ===========================================================================

describe("Scenario 2 — Full Emulator Session (/try/system/) Across All 25 VMs", () => {
  test("2.1 System registry covers 25/25 VMs with commit-SHA-pinned upstreamUrl/vendorUrl/licenseUrl and zero 'muted-metadata' audio drift (oracle: Pass-1 B4, C4; Findings #12, #13, #19A)", async () => {
    const { defaultRegistry } = await requireModule("platforms/system-registry.mjs", ["defaultRegistry"]);
    const systems = defaultRegistry.list();
    assert.equal(systems.length, 25, `Expected 25 VMs in defaultRegistry, got ${systems.length}`);

    const byId = new Map(systems.map((s) => [s.systemId, s]));
    for (const sysId of ALL_25_SYSTEMS) {
      const desc = byId.get(sysId);
      assert.ok(desc, `Missing VM system descriptor in defaultRegistry: ${sysId}`);
      const lic = desc.license ?? {};

      assert.ok(
        isCommitPinnedGitHubTreeUrl(lic.upstreamUrl, lic.revision),
        `VM "${sysId}" license.upstreamUrl must be commit-SHA-pinned matching revision (${lic.revision}), got: ${lic.upstreamUrl}`,
      );
      assert.ok(
        isCommitPinnedVendorUrl(lic.vendorUrl, lic.revision),
        `VM "${sysId}" license.vendorUrl must be commit-SHA-pinned in developing-today-vendored, got: ${lic.vendorUrl}`,
      );
      assert.ok(
        isCommitPinnedGitHubBlobUrl(lic.licenseUrl, lic.revision),
        `VM "${sysId}" license.licenseUrl must be commit-SHA-pinned blob URL, got: ${lic.licenseUrl}`,
      );
      assert.notEqual(
        desc.capabilities?.audio,
        "muted-metadata",
        `VM "${sysId}" still carries stale capabilities.audio === "muted-metadata"`,
      );
    }

    for (const sysId of EVENT_AUDIO_8_SYSTEMS) {
      assert.equal(
        byId.get(sysId)?.capabilities?.audio,
        "tone",
        `Event-audio VM "${sysId}" must report capabilities.audio === "tone"`,
      );
    }
  });

  test("2.2 Upgraded retro consoles (NES MMC1/MMC3/AxROM, DOS MZ .EXE, GBA Mode 5), wasm4 interpreter workerd parity, debug/control/audio & system UI controls (oracle: Pass-1 C3, C6-C7, E1-E3, E5; Findings #5, #7, #8, #10, #11)", async (t) => {
    // 1. NES upgraded Mappers 1 (MMC1), 4 (MMC3), 7 (AxROM) + fail-closed Mapper 99
    for (const mapper of [1, 4, 7]) {
      const nes = await createSystemAdapter("nes");
      const res = await nes.load(buildMinimalNesRom(mapper));
      assert.equal(
        res?.ok,
        true,
        `NES adapter must load upgraded Mapper ${mapper} ROM (got ${JSON.stringify(res)})`,
      );
      nes.runFrame();
      nes.runFrame();
      const frame = nes.getFrame();
      assert.equal(frame.width, 256);
      assert.equal(frame.height, 240);
      assert.equal(frame.rgba.byteLength, 256 * 240 * 4);
      const pcm = nes.getAudioPcm?.();
      assert.ok(pcm && pcm.samples instanceof Int16Array, `NES Mapper ${mapper} must expose PCM audio`);
    }
    const nesReject = await createSystemAdapter("nes");
    const badMapperRes = await nesReject.load(buildMinimalNesRom(99));
    assert.equal(badMapperRes?.ok, false, "NES adapter must still reject unsupported Mapper 99 fail-closed");

    // 2. DOS upgraded MZ .EXE + fail-closed corrupt MZ .EXE
    const dos = await createSystemAdapter("dos");
    const mzRes = await dos.load(buildValidMzExe({ message: "R8OK" }));
    assert.equal(
      mzRes?.ok,
      true,
      `DOS adapter must load valid MZ .EXE binary (got ${JSON.stringify(mzRes)})`,
    );
    for (let f = 0; f < 4; f += 1) dos.runFrame();
    const dosFrame = dos.getFrame();
    assert.equal(dosFrame.width, 320);
    assert.equal(dosFrame.height, 200);
    let nonBlackPixels = 0;
    for (let p = 0; p < dosFrame.rgba.length; p += 4) {
      if (dosFrame.rgba[p] > 0 || dosFrame.rgba[p + 1] > 0 || dosFrame.rgba[p + 2] > 0) {
        nonBlackPixels += 1;
      }
    }
    assert.ok(nonBlackPixels > 0, "DOS MZ .EXE printing in Mode 03h must render visible text pixels");
    const dosBad = await createSystemAdapter("dos");
    const corruptRes = await dosBad.load(buildCorruptMzExe());
    assert.equal(corruptRes?.ok, false, "DOS adapter must reject corrupt/truncated MZ .EXE fail-closed");

    // 3. GBA upgraded Mode 5 (160x128 BGR555 direct bitmap)
    const gba = await createSystemAdapter("gba");
    const gbaRes = await gba.load(buildMinimalGbaMode5Rom({ colorBgr555: 0x001f }));
    assert.equal(gbaRes?.ok, true, "GBA adapter must load Mode 5 ROM");
    gba.runFrame();
    gba.runFrame();
    const gbaFrame = gba.getFrame();
    assert.equal(gbaFrame.width, 240);
    assert.equal(gbaFrame.height, 160);
    // Pixel (0, 0) written with pure red BGR555 = 0x001F -> RGBA ~(248..255, 0, 0, 255)
    assert.ok(
      gbaFrame.rgba[0] >= 240 && gbaFrame.rgba[1] <= 16 && gbaFrame.rgba[2] <= 16 && gbaFrame.rgba[3] === 255,
      `GBA Mode 5 pixel (0,0) expected pure red RGBA, got [${gbaFrame.rgba[0]}, ${gbaFrame.rgba[1]}, ${gbaFrame.rgba[2]}, ${gbaFrame.rgba[3]}]`,
    );

    // 4. wasm4 via wasm-interpreter.mjs (workerd parity) + pause/inspect/poke + controller + debugger + audio
    await requireModule("platforms/wasm-interpreter.mjs", ["instantiateWasmInterpreted"]);
    const wasm4Mod = await requireModule("platforms/adapters/wasm4.mjs", ["createAdapter"]);
    const cartBytes = buildMinimalWasm4Cart({ scoreValue: 777, writeDisk: true });

    const nativeW4 = wasm4Mod.createAdapter();
    t.after(() => nativeW4.eject?.());
    const interpW4 = wasm4Mod.createAdapter({ forceInterpreter: true });
    t.after(() => interpW4.eject?.());
    assert.equal((await nativeW4.load(cartBytes)).ok, true);
    assert.equal((await interpW4.load(cartBytes)).ok, true);
    for (let f = 0; f < 3; f += 1) {
      nativeW4.runFrame();
      interpW4.runFrame();
    }
    const nativeFbSha = sha256Hex(nativeW4.getFrame().rgba);
    const interpFbSha = sha256Hex(interpW4.getFrame().rgba);
    assert.equal(
      interpFbSha,
      nativeFbSha,
      "wasm4 interpreted (workerd) framebuffer SHA-256 must match native WebAssembly.Instance bit-for-bit",
    );

    // Pause, inspect RAM at 0x2000 (scoreValue 777), poke RAM byte-by-byte, and verify readback
    interpW4.pause?.();
    const memBefore = interpW4.readMemory(0x2000, 4);
    const dvBefore = new DataView(memBefore.buffer, memBefore.byteOffset, memBefore.byteLength);
    assert.equal(dvBefore.getInt32(0, true), 777, "Interpreted wasm4 RAM at 0x2000 must equal cart scoreValue 777");
    const pokeBytes = new Uint8Array(4);
    new DataView(pokeBytes.buffer).setInt32(0, 1337, true);
    for (let i = 0; i < pokeBytes.length; i += 1) {
      assert.equal(
        interpW4.writeMemory(0x2000 + i, pokeBytes[i]),
        true,
        `writeMemory(0x${(0x2000 + i).toString(16)}, byte) must succeed while paused`,
      );
    }
    const memAfter = interpW4.readMemory(0x2000, 4);
    const dvAfter = new DataView(memAfter.buffer, memAfter.byteOffset, memAfter.byteLength);
    assert.equal(dvAfter.getInt32(0, true), 1337, "Poked memory value must read back identically");

    // Controller + Debugger + WebAudio integration
    const dom = createFakeDom();
    t.after(() => dom.restore());
    const { createControllerPad } = await requireModule("system/controller-pad.mjs", ["createControllerPad"]);
    const { createDebuggerController } = await requireModule("system/debugger-panel.mjs", [
      "createDebuggerController",
    ]);
    const { createVmAudioController } = await requireModule("system/vm-audio.mjs", ["createVmAudioController"]);
    const { defaultRegistry } = await requireModule("platforms/system-registry.mjs", ["defaultRegistry"]);

    const padMount = dom.document.createElement("div");
    dom.document.body.appendChild(padMount);
    const pad = createControllerPad({
      mount: padMount,
      systemDescriptor: defaultRegistry.get("wasm4"),
      onKeyDown() {},
      onKeyUp() {},
      onTextCommand() {},
    });
    t.after(() => pad.destroy());
    assert.ok(padMount.querySelectorAll("button").length > 0, "Built-in controller pad must render interactive buttons");

    const dbg = createDebuggerController({ throttleMs: 0 });
    dbg.setOpen(true);
    const vm = dbg.getViewModel(interpW4, { running: false, systemName: "WASM-4", stepMode: "frame" });
    assert.ok(vm && typeof vm === "object", "Debugger controller must produce a live view model");

    const { AudioContextClass } = createFakeAudioContext({ sampleRate: 44100, initialState: "running" });
    const vmAudio = createVmAudioController({ AudioContextClass });
    t.after(() => vmAudio.destroy());
    await vmAudio.unlock();
    assert.equal(vmAudio.getState().muted, false);

    // 5. Verify system/index.html & system/system.mjs include auto-submit, telemetry, and multi-metric Elo/splits UI
    const sysHtml = readRepoText("pkgs/id-explorer/system/index.html");
    const sysJs = stripJsComments(readRepoText("pkgs/id-explorer/system/system.mjs"));

    assert.ok(
      /id=["']toggle-auto-submit-replay["']/.test(sysHtml),
      "system/index.html must include #toggle-auto-submit-replay checkbox (Finding #8)",
    );
    assert.ok(
      /id=["']toggle-vm-telemetry["']/.test(sysHtml),
      "system/index.html must include #toggle-vm-telemetry checkbox (Finding #11)",
    );
    const recordedAdapterCall = extractBalancedCall(sysJs, "createRecordedAdapter");
    assert.ok(recordedAdapterCall, "system/system.mjs must invoke createRecordedAdapter(...)");
    assert.ok(
      !/enableTelemetry\s*:\s*false\b/.test(recordedAdapterCall),
      "system/system.mjs createRecordedAdapter(...) call must not hardcode enableTelemetry: false (Finding #11)",
    );
    for (const inputId of ["pb-outcome", "pb-opponent-elo", "pb-laps", "pb-best-lap-ms", "pb-splits-ms"]) {
      assert.ok(
        new RegExp(`id=["']${inputId}["']`).test(sysHtml),
        `system/index.html missing multi-metric/Elo/splits input #${inputId} (Finding #10)`,
      );
    }
    assert.ok(
      /op\s*:\s*["']record_match["']/.test(sysJs),
      "system/system.mjs must call op: 'record_match' so Elo updates from /try/system/ (Finding #10)",
    );
  });

  test("2.3 In-page cartridge switch re-fires first-load notice cleanly via triggerFirstLoadNoticeForCurrentLoad and replaces prior toast (oracle: Pass-1 B3; Finding #13)", async (t) => {
    const sysMod = await requireModule("system/system.mjs", ["maybeShowFirstLoadNotice"]);
    const noticeMod = await requireModule("platforms/first-load-notice.mjs", [
      "showWebNoticeToast",
      "setFirstLoadNoticeHidden",
      "isFirstLoadNoticeHidden",
    ]);

    // Part 1: Exercise the documented exported maybeShowFirstLoadNotice({ container, sys, cartEntry,
    // storage, loadNoticeModule }) on a fake DOM with autoDismissMs: -1 (zero leaked 3.5s timers).
    const dom = createFakeDom();
    t.after(() => dom.restore());
    const container = dom.document.createElement("div");
    container.id = "first-load-notice-mount";
    dom.document.body.appendChild(container);
    const storage = createMemoryStorage();

    const trackedHandles = [];
    const wrappedNoticeMod = {
      ...noticeMod,
      showWebNoticeToast(opts) {
        const handle = noticeMod.showWebNoticeToast({
          ...opts,
          document: dom.document,
          autoDismissMs: -1,
        });
        trackedHandles.push(handle);
        t.after(() => handle?.dismiss?.());
        return handle;
      },
    };

    const activeToasts = () =>
      (container.children ?? []).filter(
        (el) => el?.getAttribute?.("data-first-load-notice") === "web-toast",
      );
    const activeLicenseLinks = () =>
      container
        .querySelectorAll("a")
        .filter((a) => a.getAttribute("data-notice-link") === "license")
        .map((a) => a.getAttribute("href"));

    const licA = "https://github.com/JohnEarnest/chip8Archive/blob/761e3ffc63f43e6a849e80714122feff2afca208/Readme.md";
    const licB = "https://github.com/aduros/wasm4/blob/912008e790966f6302c95e352f465b602c5c6fd5/LICENSE.txt";
    const licC = "https://github.com/developing-today/code/blob/19fb77cc32ffff53e292d35e0d2389910a15a9d8/LICENSE-MIT";
    const sysDesc = {
      systemId: "wasm4",
      displayName: "WASM-4",
      license: {
        spdx: "ISC",
        upstreamUrl: "https://github.com/aduros/wasm4/tree/912008e790966f6302c95e352f465b602c5c6fd5",
        licenseUrl: licB,
      },
    };
    const commonOpts = {
      container,
      sys: sysDesc,
      storage,
      loadNoticeModule: async () => wrappedNoticeMod,
    };

    const cartA = {
      cartridgeId: "chip8/alpha",
      title: "Cartridge Alpha",
      spdx: "CC0-1.0",
      sha256: "a".repeat(64),
      licenseUrl: licA,
    };
    const cartB = {
      cartridgeId: "wasm4/beta",
      title: "Cartridge Beta",
      spdx: "ISC",
      sha256: "b".repeat(64),
      licenseUrl: licB,
    };
    const cartC = {
      cartridgeId: "wasm4/gamma",
      title: "Cartridge Gamma",
      spdx: "MIT",
      sha256: "c".repeat(64),
      licenseUrl: licC,
    };

    // Cart A load renders Cart A's clickable commit-pinned licenseUrl link (<a data-notice-link="license">)
    const resA = await sysMod.maybeShowFirstLoadNotice({ ...commonOpts, cartEntry: cartA });
    assert.equal(resA?.shown, true, "First cartridge load via maybeShowFirstLoadNotice must display toast");
    assert.equal(trackedHandles.length, 1, "First cartridge load must create one notice handle");
    assert.ok(
      trackedHandles[0].dismissed === false && trackedHandles[0].element != null,
      "First cartridge toast handle must be active and mounted",
    );
    assert.equal(activeToasts().length, 1, "Exactly 1 toast must be mounted after loading Cartridge A");
    assert.ok(
      activeLicenseLinks().includes(licA),
      "Cartridge A toast must render clickable commit-pinned <a data-notice-link='license'> link",
    );
    assert.ok(isCommitPinnedGitHubBlobUrl(licA));

    // Switching to Cart B (dismissing prior Cart A handle) replaces toast cleanly without stacking
    trackedHandles[0].dismiss();
    assert.equal(trackedHandles[0].dismissed, true, "Prior Cartridge A toast handle must be dismissed on switch");
    const resB = await sysMod.maybeShowFirstLoadNotice({ ...commonOpts, cartEntry: cartB });
    assert.equal(resB?.shown, true, "Switching to Cartridge B via maybeShowFirstLoadNotice must display replacement toast");
    assert.equal(trackedHandles.length, 2, "Switching to Cartridge B must create replacement notice handle");
    const handleB = trackedHandles[trackedHandles.length - 1];
    assert.ok(
      handleB && handleB.dismissed === false && handleB.element != null,
      "Replacement Cartridge B toast handle must be active and mounted",
    );
    assert.equal(activeToasts().length, 1, "Replacement toast must not stack atop Cartridge A toast");
    const linksAfterB = activeLicenseLinks();
    assert.ok(
      linksAfterB.includes(licB),
      "Replacement toast must render Cartridge B clickable commit-pinned <a data-notice-link='license'> link",
    );
    assert.ok(!linksAfterB.includes(licA), "Prior Cartridge A toast link must be removed on switch");

    handleB.dismiss();
    assert.equal(handleB.dismissed, true, "Cartridge B toast handle must report dismissed === true after dismiss()");
    assert.equal(activeToasts().length, 0, "Dismissing Cartridge B toast must clear container cleanly");

    // Enabling hide preference must suppress Cart C notice (dismissed === true && element === null)
    noticeMod.setFirstLoadNoticeHidden(true, storage);
    assert.equal(noticeMod.isFirstLoadNoticeHidden(storage), true, "setFirstLoadNoticeHidden(true) must persist");
    const resC = await sysMod.maybeShowFirstLoadNotice({ ...commonOpts, cartEntry: cartC });
    assert.equal(resC?.shown, false, "Hide preference must suppress maybeShowFirstLoadNotice for Cartridge C");
    assert.equal(activeToasts().length, 0, "Suppressed Cartridge C must not mount any toast");
    const suppressedHandleC = noticeMod.showWebNoticeToast({
      container,
      title: cartC.title,
      license: cartC.spdx,
      licenseUrl: cartC.licenseUrl,
      storage,
      document: dom.document,
      autoDismissMs: -1,
    });
    assert.equal(suppressedHandleC.dismissed, true, "Hidden preference must return dismissed === true for Cartridge C");
    assert.equal(suppressedHandleC.element, null, "Hidden preference must return element === null for Cartridge C");
    assert.equal(activeToasts().length, 0, "Hidden preference must keep 0 active toasts");

    // Part 2: Verify system/system.mjs exports triggerFirstLoadNoticeForCurrentLoad and wires it
    // cleanly across in-page switch paths with maybeShowFirstLoadNotice, prior-handle dismissal, and dedupe.
    assert.equal(
      typeof sysMod.triggerFirstLoadNoticeForCurrentLoad,
      "function",
      "system/system.mjs must export triggerFirstLoadNoticeForCurrentLoad as a function (Contract #7)",
    );

    const sysJs = stripJsComments(readRepoText("pkgs/id-explorer/system/system.mjs"));
    let trigBody = extractFunctionBody(sysJs, "triggerFirstLoadNoticeForCurrentLoad");
    if (!trigBody) {
      const arrowMatch = /\btriggerFirstLoadNoticeForCurrentLoad\s*=\s*(?:async\s*)?\([^)]*\)\s*=>\s*\{/.exec(sysJs);
      if (arrowMatch) {
        const braceIdx = sysJs.indexOf("{", arrowMatch.index + arrowMatch[0].length - 1);
        trigBody = extractBalancedBlock(sysJs, braceIdx, "{", "}");
      }
    }
    const maybeBody = extractFunctionBody(sysJs, "maybeShowFirstLoadNotice") ?? "";
    assert.ok(
      trigBody && trigBody.length > 0,
      "system/system.mjs must define a non-empty triggerFirstLoadNoticeForCurrentLoad function body",
    );
    assert.match(
      trigBody,
      /\bmaybeShowFirstLoadNotice\s*\(/,
      "triggerFirstLoadNoticeForCurrentLoad must invoke maybeShowFirstLoadNotice",
    );
    assert.match(
      `${trigBody}\n${maybeBody}`,
      /\.dismiss\s*(?:\?\.)?\s*\(/,
      "triggerFirstLoadNoticeForCurrentLoad / maybeShowFirstLoadNotice must dismiss any prior active notice handle before showing a new one",
    );
    assert.match(
      trigBody,
      /\bif\s*\([^)]*(?:===|!==|\.has\()/,
      "triggerFirstLoadNoticeForCurrentLoad must implement consecutive-load deduplication",
    );

    const nonDeclCalls = sysJs
      .replace(/\bfunction\s+triggerFirstLoadNoticeForCurrentLoad\s*\(/g, "")
      .match(/\btriggerFirstLoadNoticeForCurrentLoad\s*\(/g);
    assert.ok(
      (nonDeclCalls?.length ?? 0) >= 4,
      `Expected triggerFirstLoadNoticeForCurrentLoad to be invoked across >=4 in-page switch/load paths (loadChip8Cart, loadCart, loadLocalFile, loadRocApp, activateSystem/popstate), found ${nonDeclCalls?.length ?? 0}`,
    );
  });

  test("2.4 bench-vms.mjs covers all 25/25 VMs including all 9 retro console Zig cores (oracle: Pass-1 C2; Finding #18)", async () => {
    const benchMod = await requireModule("platforms/scripts/bench-vms.mjs", ["SUPPORTED_SYSTEMS"]);
    const supported = new Set(benchMod.SUPPORTED_SYSTEMS);
    assert.equal(
      supported.size,
      25,
      `bench-vms.mjs SUPPORTED_SYSTEMS must cover 25/25 VMs, got ${supported.size}`,
    );
    for (const sysId of ALL_25_SYSTEMS) {
      assert.ok(supported.has(sysId), `bench-vms.mjs SUPPORTED_SYSTEMS missing VM "${sysId}"`);
    }
    for (const retroId of RETRO_CONSOLE_9_SYSTEMS) {
      assert.ok(supported.has(retroId), `bench-vms.mjs missing retro console core "${retroId}"`);
    }
  });
});

// ===========================================================================
// Scenario 3 — Super Warehouse & Giant-Map Simulator (`/try/super/` & `/try/warehouse-sim/`)
// [Pass-1 B2, D1–D4, E5; Findings #6, #10, #13, #15, #16, #17, #19B]
// ===========================================================================

describe("Scenario 3 — Super Warehouse & Giant-Map Simulator (/try/super/ & /try/warehouse-sim/)", () => {
  test("3.1 Super Warehouse allows 'cartridge-machine' VM host cabinets (wasm-4), deduplicates chip-8 vs chip8, zero registry dupes, and propagates licenseUrl into skippable splash (oracle: Pass-1 B2, D1-D2; Findings #13, #19B)", async (t) => {
    const { discoverCatalog } = await requireModule("src/store.mjs", ["discoverCatalog"]);
    const { catalog } = await requireModule("super/play.mjs", ["catalog"]);
    const { CABINET_REGISTRY } = await requireModule("super/cabinet-registry.mjs", ["CABINET_REGISTRY"]);
    const { showSuperFirstLoadNotice } = await requireModule("platforms/first-load-notice.mjs", [
      "showSuperFirstLoadNotice",
    ]);

    // Zero duplicate IDs in CABINET_REGISTRY
    assert.equal(
      new Set(CABINET_REGISTRY).size,
      CABINET_REGISTRY.length,
      "CABINET_REGISTRY must contain zero duplicate entries",
    );

    const discovered = discoverCatalog({ includeFixtures: false });
    const liveListings = Array.isArray(discovered) ? discovered : discovered?.apps ?? discovered?.listings ?? [];
    const sampleLicenseUrl =
      "https://github.com/aduros/wasm4/blob/912008e790966f6302c95e352f465b602c5c6fd5/LICENSE.txt";
    const listingsWithVmHost = [
      ...liveListings,
      {
        id: "r8-vm-host-wasm4-check",
        namespace: "id",
        title: "WASM-4 VM Host Check",
        kind: "cartridge-machine",
        launch: "/try/system/?system=wasm4",
        license: "ISC",
        licenseUrl: sampleLicenseUrl,
      },
    ];

    const whCatalog = catalog(listingsWithVmHost);
    const whIds = whCatalog.map((c) => c.id);
    assert.equal(new Set(whIds).size, whIds.length, "Super Warehouse catalog must contain zero duplicate cabinet IDs");
    assert.ok(whIds.includes("chip8"), "Canonical 'chip8' cabinet must exist in Super Warehouse");
    assert.ok(!whIds.includes("chip-8"), "Duplicate alias 'chip-8' must remain deduplicated against 'chip8'");

    // 'cartridge-machine' VM host cabinets must be admitted (Finding #19B)
    assert.ok(
      whIds.includes("r8-vm-host-wasm4-check"),
      "super/play.mjs catalog() must admit 'cartridge-machine' VM host cabinets (Finding #19B)",
    );
    if (liveListings.some((x) => x.id === "wasm-4")) {
      assert.ok(whIds.includes("wasm-4"), "Live 'wasm-4' cartridge-machine VM host cabinet must appear in Super Warehouse");
    }

    // licenseUrl must be preserved through super/play.mjs -> super/main.mjs mountCabinetNotice (Finding #13)
    const hostCabinet = whCatalog.find((c) => c.id === "r8-vm-host-wasm4-check");
    assert.equal(
      hostCabinet?.licenseUrl,
      sampleLicenseUrl,
      "super/play.mjs catalog() must preserve commit-pinned licenseUrl on cabinet entries",
    );

    const superMainSrc = stripJsComments(readRepoText("pkgs/id-explorer/super/main.mjs"));
    const mountNoticeBody = extractFunctionBody(superMainSrc, "mountCabinetNotice");
    assert.ok(mountNoticeBody, "super/main.mjs must define mountCabinetNotice(game)");
    assert.ok(
      /\blicenseUrl\b/.test(mountNoticeBody),
      "super/main.mjs mountCabinetNotice must propagate game.licenseUrl into showSuperFirstLoadNotice (Finding #13)",
    );

    // Real Super full-screen splash renders clickable licenseUrl link and skips on any key press
    const dom = createFakeDom();
    t.after(() => dom.restore());
    const storage = createMemoryStorage();
    const splash = showSuperFirstLoadNotice({
      container: dom.document.body,
      document: dom.document,
      window: dom.window,
      title: hostCabinet.title,
      license: "ISC",
      licenseUrl: sampleLicenseUrl,
      author: "aduros",
      copyright: "Copyright WASM-4 contributors",
      autoDismissMs: -1,
      storage,
    });
    t.after(() => splash.dismiss?.());
    assert.ok(
      splash && splash.dismissed === false && splash.element != null,
      "Super cabinet first-load splash must display",
    );
    const splashLinks = dom.document.body.querySelectorAll("a").map((a) => a.getAttribute("href"));
    assert.ok(
      splashLinks.includes(sampleLicenseUrl),
      "Super cabinet splash must expose a clickable license link matching licenseUrl",
    );
    dom.window.dispatchEvent({ type: "keydown", key: "Enter" });
    assert.equal(
      splash.dismissed,
      true,
      "Pressing Enter must immediately mark the Super cabinet splash dismissed",
    );
    assert.equal(
      dom.document.body.querySelectorAll("a").some((a) => a.getAttribute("href") === sampleLicenseUrl),
      false,
      "Pressing any key must immediately skip/dismiss the Super cabinet splash",
    );
  });

  test("3.2 Admin website cabinet move (Catalog DO) syncs to SuperWorld DO with bidirectional super_cabinet_history parity + in-world pickup/drop/sync preserving physical coordinates (oracle: Pass-1 D1-D3; Findings #6, #16)", async (t) => {
    const { storeActor, storeCatalog, storeResponse } = await requireModule("src/store.mjs", [
      "storeActor",
      "storeCatalog",
      "storeResponse",
    ]);
    const { SuperWorld } = await requireModule("super/world.mjs", ["SuperWorld"]);
    const { WAREHOUSE_W, WAREHOUSE_H } = await requireModule("super/warehouse-placement.mjs", [
      "WAREHOUSE_W",
      "WAREHOUSE_H",
    ]);

    const catDb = catalogDb();
    t.after(() => catDb.close());
    const worldStorage = createMockStorage();
    t.after(() => worldStorage.close());

    const ownerEmail = "owner@example.org";
    const admin = await storeActor("issuer/admin", ownerEmail, ownerEmail);
    const assets = { fetch: () => new Response(null, { status: 404 }) };

    // Publish a new web app so it auto-creates a cabinet with history seq 1
    const pubRes = await storeResponse(
      new Request("https://id.test/try/store/api", {
        method: "POST",
        headers: { origin: "https://id.test", "content-type": "application/json" },
        body: JSON.stringify({
          op: "publish",
          listing: {
            kind: "app",
            namespace: admin.id,
            name: "Warehouse Sync Runner",
            description: "R8 E2E cabinet history sync test",
            platforms: ["Web"],
            version: "1.0.0",
            topology: "local",
            primaryGenre: "arcade",
          },
          filename: "runner.html",
          base64: Buffer.from("<h1>Runner</h1>").toString("base64"),
        }),
      }),
      catDb,
      admin,
      assets,
    );
    assert.equal(pubRes.status, 200);
    const pubBody = await pubRes.json();
    const cabId = pubBody.id;
    assert.ok(cabId && pubBody.placement, "Publishing must create cabinet placement");

    // Admin moves cabinet on website (Catalog DO)
    const websiteWorldPos = { x: 2 * WAREHOUSE_W + 250, y: -1 * WAREHOUSE_H - 180 };
    const moveRes = await storeResponse(
      new Request("https://id.test/try/store/api", {
        method: "POST",
        headers: { origin: "https://id.test", "content-type": "application/json" },
        body: JSON.stringify({
          op: "cabinet_move",
          id: cabId,
          worldPos: websiteWorldPos,
          reason: "admin-move",
        }),
      }),
      catDb,
      admin,
      assets,
    );
    assert.equal(moveRes.status, 200);
    const moveBody = await moveRes.json();
    assert.equal(moveBody.ok, true);

    const cat = storeCatalog(catDb);
    const allPlacements = cat.listPlacements().placements;
    const catHistRes = await storeResponse(
      new Request(`https://id.test/try/store/api?cabinet_history=${encodeURIComponent(cabId)}`),
      catDb,
      admin,
      assets,
    );
    const catHistory = (await catHistRes.json()).history ?? [];
    assert.ok(
      catHistory.some((h) => h.reason === "admin-move"),
      "Catalog history must record website admin move",
    );

    // Sync placements + history to SuperWorld DO `/internal/cabinets/sync`
    const visitors = [];
    const worldCtx = {
      storage: worldStorage,
      getWebSockets: () => visitors,
      acceptWebSocket() {},
      waitUntil(p) {
        void p;
      },
    };
    const world = new SuperWorld(worldCtx, {
      SUPER_ADMIN_EMAILS: ownerEmail,
    });

    const syncReqBody = JSON.stringify({
      placements: allPlacements.filter((p) => p.id === cabId),
      history: catHistory,
      replace: false,
    });
    const syncRes1 = await world.fetch(
      new Request("https://super.internal/internal/cabinets/sync", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: syncReqBody,
      }),
    );
    assert.equal(syncRes1.status, 200);

    // Bidirectional parity: SuperWorld `super_cabinet_history` MUST mirror website-originated moves (Finding #16)
    const syncedHistRows1 = worldStorage.sql
      .exec("SELECT * FROM super_cabinet_history WHERE cabinet_id = ? ORDER BY cabinet_seq ASC", cabId)
      .toArray();
    assert.ok(
      syncedHistRows1.some((r) => r.reason === "admin-move"),
      "SuperWorld super_cabinet_history must persist website-originated moves synced via /internal/cabinets/sync (Finding #16)",
    );

    // Re-syncing identical history must be idempotent (zero duplicate rows)
    const syncRes2 = await world.fetch(
      new Request("https://super.internal/internal/cabinets/sync", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: syncReqBody,
      }),
    );
    assert.equal(syncRes2.status, 200);
    const syncedHistRows2 = worldStorage.sql
      .exec("SELECT * FROM super_cabinet_history WHERE cabinet_id = ?", cabId)
      .toArray();
    assert.equal(
      syncedHistRows2.length,
      syncedHistRows1.length,
      "Re-syncing identical cabinet history to SuperWorld must be idempotent",
    );

    // Verify src/public.ts wires history forwarding + >1 MiB PUT sync (Findings #6 & #16)
    const publicSrc = stripJsComments(readRepoText("pkgs/id-explorer/src/public.ts"));
    assert.ok(
      /\/internal\/cabinets\/sync[\s\S]{0,400}history/.test(publicSrc),
      "src/public.ts must forward history rows in /internal/cabinets/sync payload (Finding #16)",
    );
    assert.ok(
      /request\.method\s*===\s*["']PUT["']/.test(publicSrc),
      "src/public.ts must trigger SuperWorld cabinet sync on >1 MiB R2 PUT uploads (Finding #6)",
    );

    // In-world admin pickup -> off-slot drop -> sync-registration preserves exact physical worldPos
    let attachment = {
      player: { id: admin.id, x: 0, y: 0 },
      user: admin.id,
      tokens: 35,
      at: Date.now(),
      rootAdmin: true,
    };
    const adminWs = {
      readyState: 1,
      packets: [],
      deserializeAttachment: () => structuredClone(attachment),
      serializeAttachment: (x) => {
        attachment = structuredClone(x);
      },
      send: (s) => adminWs.packets.push(JSON.parse(s)),
      close() {
        this.readyState = 3;
      },
    };
    visitors.push(adminWs);

    let reqSeq = 1;
    const sendAdmin = async (payload) => {
      const request = reqSeq++;
      await world.webSocketMessage(adminWs, JSON.stringify({ type: "admin", request, ...payload }));
      return adminWs.packets.find((m) => m.type === "admin" && m.request === request);
    };

    const pickRes = await sendAdmin({ op: "cabinet-pickup", cabinetId: cabId });
    assert.equal(pickRes?.ok, true, "Admin must be able to pick up cabinet in-world");

    const dropX = 3 * WAREHOUSE_W + 333.5;
    const dropY = -2 * WAREHOUSE_H - 222.25;
    const dropRes = await sendAdmin({ op: "cabinet-drop", cabinetId: cabId, x: dropX, y: dropY });
    assert.equal(dropRes?.ok, true, "Admin must be able to drop cabinet off-slot in-world");
    assert.equal(dropRes.placement.worldPos.x, dropX);
    assert.equal(dropRes.placement.worldPos.y, dropY);

    const regRes = await sendAdmin({ op: "cabinet-sync-registration", cabinetId: cabId });
    assert.equal(regRes?.ok, true, "Admin sync-registration must succeed");
    assert.equal(regRes.placement.worldPos.x, dropX, "sync-registration must preserve worldPos.x bit-for-bit");
    assert.equal(regRes.placement.worldPos.y, dropY, "sync-registration must preserve worldPos.y bit-for-bit");
    assert.equal(regRes.placement.slot.x, 3, "sync-registration must assign closest valid slot in station x=3");
    assert.equal(regRes.placement.slot.y, 2, "sync-registration must assign closest valid slot in station y=2");
  });

  test("3.3 Super cabinet leaderboard drawer supports secondary Elo, bestLapMs, splitsMs, completionPct, and inline submit UI (submit_self_reported & record_match) (oracle: Pass-1 E5; Finding #10)", async () => {
    const cabinetSrc = stripJsComments(readRepoText("pkgs/id-explorer/super/cabinet.mjs"));

    assert.ok(
      hasMetricPropertyRead(cabinetSrc, "elo"),
      "super/cabinet.mjs must read and render secondary Elo metric (Finding #10)",
    );
    assert.ok(
      hasMetricPropertyRead(cabinetSrc, "bestLapMs"),
      "super/cabinet.mjs must read and render bestLapMs metric (Finding #10)",
    );
    assert.ok(
      hasMetricPropertyRead(cabinetSrc, "splitsMs"),
      "super/cabinet.mjs must read and render splitsMs metric (Finding #10)",
    );
    assert.ok(
      hasMetricPropertyRead(cabinetSrc, "completionPct"),
      "super/cabinet.mjs must read and render completionPct metric (Finding #10)",
    );
    assert.ok(
      /submit_self_reported/.test(cabinetSrc),
      "super/cabinet.mjs leaderboard drawer must include inline submit UI calling submit_self_reported (Finding #10)",
    );
    assert.ok(
      /record_match/.test(cabinetSrc),
      "super/cabinet.mjs leaderboard drawer must include inline submit UI calling record_match (Finding #10)",
    );
  });

  test("3.4 Warehouse simulator runs exact createIncrementalPlacementSession across 450+ mixed cabinets (placeNextCabinetFast deleted) and computes/renders contestedZones (oracle: Pass-1 D2, D4; Findings #15, #17)", async () => {
    const placementMod = await requireModule("super/warehouse-placement.mjs", [
      "createPlacementState",
      "placeNextCabinet",
      "createIncrementalPlacementSession",
      "computeContestedZones",
      "computeClusterOverlay",
    ]);

    const {
      createPlacementState,
      placeNextCabinet,
      createIncrementalPlacementSession,
      computeContestedZones,
      computeClusterOverlay,
    } = placementMod;

    // Build 460 mixed cabinets crossing past the old 400-cabinet divergence cliff
    const vmCycle = ["nes", "snes", "gb", "gba", "wasm4", "pico8", "tic80", "dos"];
    const mixedCabs = [];
    for (let i = 0; i < 460; i += 1) {
      const isCart = i % 3 !== 0;
      mixedCabs.push({
        id: `sim-cab-${String(i).padStart(4, "0")}`,
        title: `Sim Cabinet ${i}`,
        kind: isCart ? "cartridge" : i % 6 === 0 ? "custom-wasm" : "roc",
        vmFamily: isCart ? vmCycle[i % vmCycle.length] : null,
        origin: i % 4 === 0 ? "web" : "repo",
      });
    }

    const opts = { seed: "r8-tier4-exact-460", timestamp: "2026-12-31T00:00:00.000Z" };
    const session = createIncrementalPlacementSession(createPlacementState(), opts);

    // Exact mathematical parity check against placeNextCabinet on first 30 cabinets
    let refState = createPlacementState();
    const seenSlots = new Set();
    for (let i = 0; i < mixedCabs.length; i += 1) {
      const cab = mixedCabs[i];
      const incRes = session.placeNext(cab, opts);
      const pl = incRes?.placement ?? incRes;
      assert.ok(pl && pl.slot && pl.worldPos, `Incremental placement #${i} must return slot & worldPos`);
      const slotKey = `${pl.slot.x},${pl.slot.y}:${pl.slot.slotIndex}`;
      assert.ok(!seenSlots.has(slotKey), `Duplicate slot collision at cabinet #${i}: ${slotKey}`);
      seenSlots.add(slotKey);

      if (i < 30) {
        const refRes = placeNextCabinet(refState, cab, opts);
        refState = refRes.state;
        assert.deepEqual(
          pl.slot,
          refRes.placement.slot,
          `Incremental session slot diverged from exact placeNextCabinet at cabinet #${i}`,
        );
        assert.deepEqual(
          pl.worldPos,
          refRes.placement.worldPos,
          `Incremental session worldPos diverged from exact placeNextCabinet at cabinet #${i}`,
        );
      }
    }
    assert.equal(seenSlots.size, 460, "All 460 mixed cabinets must receive unique exact placements");

    // Verify contestedZones model on the 460-cabinet mixed layout
    const finalState = session.getState ? session.getState() : session.state;
    const overlay = computeClusterOverlay(finalState, opts);
    assert.ok(
      Array.isArray(overlay.contestedZones),
      "computeClusterOverlay must return contestedZones array (Finding #15)",
    );
    const directContested = computeContestedZones(finalState, overlay.clusters, opts);
    assert.ok(Array.isArray(directContested), "computeContestedZones must return an array");
    assert.ok(
      overlay.contestedZones.length > 0,
      "Expected non-empty contestedZones on a 460-cabinet multi-VM/Roc mixed layout",
    );

    // Verify placeNextCabinetFast is deleted from warehouse-sim/app.mjs and contested UI exists in index.html
    const simAppSrc = stripJsComments(readRepoText("pkgs/id-explorer/warehouse-sim/app.mjs"));
    assert.ok(
      !/placeNextCabinetFast/.test(simAppSrc),
      "warehouse-sim/app.mjs must delete heuristic placeNextCabinetFast (Finding #17)",
    );
    assert.ok(
      /createIncrementalPlacementSession/.test(simAppSrc),
      "warehouse-sim/app.mjs must use exact createIncrementalPlacementSession (Finding #17)",
    );

    const simHtml = readRepoText("pkgs/id-explorer/warehouse-sim/index.html");
    assert.ok(
      /id=["']layer-contested-zones["']/.test(simHtml),
      "warehouse-sim/index.html must include #layer-contested-zones toggle (Finding #15)",
    );
    assert.ok(
      /id=["']stat-contested["']/.test(simHtml),
      "warehouse-sim/index.html must include #stat-contested HUD counter (Finding #15)",
    );
  });
});

// ===========================================================================
// Scenario 4 — End-to-End Vendor, Catalog, Roc Arcade & Verification Pipeline Integrity
// [Pass-1 B5, B6, E1, E4, E6; Findings #8, #9, #12, #14, #19C]
// ===========================================================================

describe("Scenario 4 — End-to-End Vendor, Catalog, Roc Arcade & Verification Pipeline Integrity", () => {
  test("4.1 vendor_sources.json & vendor_lock.json cover 25/25 kind=vm + >=200 kind=cartridge, 100% mirrored, zero copyleft/TOWN.ZZT, and pass check_licenses.py & vendor_sync.py --check (oracle: Pass-1 B5-B6; Findings #12, #14)", () => {
    const sourcesDoc = readRepoJson("pkgs/id/scripts/vendor_sources.json");
    const lockDoc = readRepoJson("pkgs/id/scripts/vendor_lock.json");
    const sources = sourcesDoc.sources ?? [];
    const lockEntries = Object.values(lockDoc.sources ?? {});

    const vmSources = sources.filter((s) => s.kind === "vm");
    const cartSources = sources.filter((s) => s.kind === "cartridge");
    assert.ok(cartSources.length >= 200, `Expected >= 200 kind='cartridge' vendor sources, got ${cartSources.length}`);

    // All 25/25 VMs covered by kind="vm" entries (Finding #12 / Pass-1 B6)
    const vmCoveredSystems = new Set();
    for (const s of vmSources) {
      if (typeof s.systemId === "string" && s.systemId) vmCoveredSystems.add(s.systemId);
      if (Array.isArray(s.systemIds)) {
        for (const sid of s.systemIds) {
          if (typeof sid === "string" && sid) vmCoveredSystems.add(sid);
        }
      }
    }
    const missingVmSystems = ALL_25_SYSTEMS.filter((sysId) => !vmCoveredSystems.has(sysId));
    assert.equal(
      missingVmSystems.length,
      0,
      `vendor_sources.json missing kind="vm" repos for ${missingVmSystems.length}/25 VMs: [${missingVmSystems.join(", ")}]`,
    );

    // 100% mirrored, zero strong copyleft/NC across all entries, and strict copyleftFamily === "none" (no MPL-2.0) on all kind="vm" entries
    const strongCopyleftOrNcRe = /(?:^|[\s(])(?:A?GPL|LGPL|SSPL|BUSL|CommonsClause|CC-BY-NC)|-NC\b/i;
    const mplRe = /(?:^|[\s(])MPL-2\.0\b/i;
    for (const entry of lockEntries) {
      assert.equal(entry.mirrored, true, `Vendor source "${entry.id}" must have mirrored: true in vendor_lock.json`);
      const spdx = String(entry.declaredSpdx ?? "");
      assert.ok(
        !strongCopyleftOrNcRe.test(spdx),
        `Vendor source "${entry.id}" has disallowed strong-copyleft/NC SPDX: ${entry.declaredSpdx}`,
      );
      if (entry.kind === "vm") {
        assert.equal(
          entry.copyleftFamily,
          "none",
          `VM vendor source "${entry.id}" must have copyleftFamily === "none", got ${entry.copyleftFamily}`,
        );
        assert.ok(
          !mplRe.test(spdx),
          `VM vendor source "${entry.id}" must not use MPL-2.0: ${entry.declaredSpdx}`,
        );
      } else {
        assert.ok(
          entry.copyleftFamily === "none" || entry.copyleftFamily === "weak-mpl2",
          `Cartridge vendor source "${entry.id}" must have copyleftFamily "none" or approved "weak-mpl2", got ${entry.copyleftFamily}`,
        );
      }
      assert.ok(
        isCommitPinnedGitHubTreeUrl(entry.upstreamUrl, entry.upstreamRevision),
        `Vendor source "${entry.id}" upstreamUrl must be commit-SHA-pinned: ${entry.upstreamUrl}`,
      );
      assert.ok(
        isCommitPinnedVendorUrl(entry.vendorUrl, entry.vendorRevision),
        `Vendor source "${entry.id}" vendorUrl must be commit-SHA-pinned: ${entry.vendorUrl}`,
      );
      for (const cart of entry.cartridges ?? []) {
        const p = String(cart.path ?? "").toUpperCase();
        assert.ok(
          !p.endsWith("TOWN.ZZT") && !p.endsWith("MONSTER.SZT"),
          `Disallowed Epic MegaGames freeware binary found in vendor_lock.json (${entry.id}): ${cart.path}`,
        );
      }
    }

    // Run official check_licenses.py and vendor_sync.py --check
    const licCheck = runPython(resolve(ID_DIR, "scripts/check_licenses.py"), ["--check"]);
    assert.equal(licCheck.status, 0, `check_licenses.py --check failed:\n${licCheck.stdout}\n${licCheck.stderr}`);

    const syncCheck = runPython(resolve(ID_DIR, "scripts/vendor_sync.py"), ["--check"]);
    assert.equal(syncCheck.status, 0, `vendor_sync.py --check failed:\n${syncCheck.stdout}\n${syncCheck.stderr}`);
  });

  test("4.2 vendored-cartridges.json has 100% unique IDs, 100% commit-pinned licenseUrl, and >10 cartridges for EVERY ONE of the 25 VMs (zzt, microw8, glulx >= 15) (oracle: Pass-1 B2, E6; Findings #13, #14)", () => {
    const vc = readRepoJson("pkgs/id-explorer/src/vendored-cartridges.json");
    const cartridges = vc.cartridges ?? [];
    assert.ok(cartridges.length >= 1393, `Expected >= 1,393 vendored cartridges, got ${cartridges.length}`);

    // 100% globally unique cartridgeId & zero exact-byte duplicates per system
    const seenIds = new Set();
    const seenSysSha = new Set();
    const countsBySystem = new Map(ALL_25_SYSTEMS.map((s) => [s, 0]));
    const missingLicenseUrl = [];

    for (const cart of cartridges) {
      assert.ok(!seenIds.has(cart.cartridgeId), `Duplicate cartridgeId in vendored-cartridges.json: ${cart.cartridgeId}`);
      seenIds.add(cart.cartridgeId);

      const sysSha = `${cart.systemId}:${cart.sha256}`;
      assert.ok(!seenSysSha.has(sysSha), `Duplicate exact-byte cartridge in vendored-cartridges.json: ${sysSha}`);
      seenSysSha.add(sysSha);

      const pathUpper = String(cart.path ?? cart.cartridgeId ?? "").toUpperCase();
      assert.ok(
        !pathUpper.includes("TOWN.ZZT") && !pathUpper.includes("MONSTER.SZT"),
        `Disallowed Epic freeware ZZT world found in vendored-cartridges.json: ${cart.cartridgeId}`,
      );

      countsBySystem.set(cart.systemId, (countsBySystem.get(cart.systemId) ?? 0) + 1);
      if (!isCommitPinnedGitHubBlobUrl(cart.licenseUrl, cart.upstreamRevision)) {
        missingLicenseUrl.push(`${cart.cartridgeId}=${cart.licenseUrl}`);
      }
    }

    assert.equal(
      missingLicenseUrl.length,
      0,
      `Found ${missingLicenseUrl.length}/${cartridges.length} vendored cartridges missing commit-SHA-pinned licenseUrl (sample: ${missingLicenseUrl
        .slice(0, 5)
        .join(", ")})`,
    );

    // Every single one of the 25 VMs has > 10 cartridges, and zzt/microw8/glulx >= 15
    for (const sysId of ALL_25_SYSTEMS) {
      const count = countsBySystem.get(sysId) ?? 0;
      assert.ok(
        count > 10,
        `VM "${sysId}" has only ${count} vendored cartridges (must be > 10 across all 25 VMs; Finding #14)`,
      );
    }
    for (const liftedVm of ["zzt", "microw8", "glulx"]) {
      const count = countsBySystem.get(liftedVm) ?? 0;
      assert.ok(
        count >= 15,
        `Low-count VM "${liftedVm}" must be lifted to >= 15 commercial-safe cartridges, got ${count} (Finding #14)`,
      );
    }
  });

  test("4.3 RAM-watch coverage provides >=300 BUILTIN_WATCH_DESCRIPTORS covering vendored cartridges across previously-0% VMs (oracle: Pass-1 E1; Finding #8)", async () => {
    const { BUILTIN_WATCH_DESCRIPTORS } = await requireModule("platforms/ram-watch/index.mjs", [
      "BUILTIN_WATCH_DESCRIPTORS",
    ]);
    const { findWatchDescriptor } = await requireModule("platforms/vm-watch.mjs", ["findWatchDescriptor"]);

    assert.ok(
      BUILTIN_WATCH_DESCRIPTORS.length >= 300,
      `Expected >= 300 BUILTIN_WATCH_DESCRIPTORS, got ${BUILTIN_WATCH_DESCRIPTORS.length} (Finding #8)`,
    );

    const vc = readRepoJson("pkgs/id-explorer/src/vendored-cartridges.json");
    const cartridges = vc.cartridges ?? [];
    let matchedCount = 0;
    const matchedBySystem = new Map();

    for (const cart of cartridges) {
      const desc = findWatchDescriptor({
        systemId: cart.systemId,
        cartridgeSha256: cart.sha256,
        cartridgeId: cart.cartridgeId,
      });
      if (desc) {
        matchedCount += 1;
        matchedBySystem.set(cart.systemId, (matchedBySystem.get(cart.systemId) ?? 0) + 1);
      }
    }

    assert.ok(
      matchedCount >= 300,
      `Expected >= 300 vendored cartridges matched by findWatchDescriptor, got ${matchedCount}/${cartridges.length} (Finding #8)`,
    );

    const newlyCoveredPrevZero = PREVIOUSLY_ZERO_COVERAGE_12_VMS.filter((s) => (matchedBySystem.get(s) ?? 0) > 0);
    assert.ok(
      newlyCoveredPrevZero.length >= 6,
      `Expected >= 6 of the 12 previously-0% VMs to have RAM-watch vendored coverage, got ${newlyCoveredPrevZero.length} ([${newlyCoveredPrevZero.join(", ")}])`,
    );
  });

  test("4.4 Packaged Roc games emit app_result, roc-validators-manifest >=243 scoring apps, #28437 crosswalk=1413, #28451 hardware targets=148, and zero-drift CENSUS.json/INDEX.md/STATUS.md (oracle: Pass-1 E4, E6; Findings #9, #14, #19C)", () => {
    // Actual on-disk packaged Roc apps (`pkgs/id/apps/*/app.toml`)
    const appsRoot = resolve(ID_DIR, "apps");
    const onDiskApps = readdirSync(appsRoot, { withFileTypes: true })
      .filter((d) => d.isDirectory() && existsSync(join(appsRoot, d.name, "app.toml")))
      .map((d) => d.name)
      .sort();
    const onDiskAppCount = onDiskApps.length;
    assert.ok(onDiskAppCount >= 387, `Expected >= 387 on-disk apps in pkgs/id/apps/, got ${onDiskAppCount}`);

    // 1. All 236+ packaged Roc games (including all 23 previously missing games + Wave 15) emit `app_result`
    const packagedRaw = readRepoJson("pkgs/id-explorer/src/packaged.json");
    const packagedApps = Array.isArray(packagedRaw) ? packagedRaw : packagedRaw.apps ?? [];
    const packagedGames = packagedApps.filter(
      (a) => a && typeof a === "object" && a.category === "game" && onDiskApps.includes(a.id),
    );
    assert.ok(packagedGames.length >= 236, `Expected >= 236 packaged Roc games, got ${packagedGames.length}`);

    const appResultRe = /\bapp_result\b|RunEnvelope\.encode_run_records|AppResult\./;
    const missingAppResult = [];
    for (const game of packagedGames) {
      const rocSources = readAllAppRocSourcesSync(game.id);
      if (!rocSources || !appResultRe.test(rocSources)) {
        missingAppResult.push(game.id);
      }
    }
    assert.equal(
      missingAppResult.length,
      0,
      `Found ${missingAppResult.length}/${packagedGames.length} packaged Roc games missing app_result (Finding #9): [${missingAppResult
        .slice(0, 12)
        .join(", ")}]`,
    );
    for (const prevMissing of PREVIOUSLY_MISSING_APP_RESULT_23_GAMES) {
      assert.ok(
        appResultRe.test(readAllAppRocSourcesSync(prevMissing)),
        `Previously missing game "${prevMissing}" must emit app_result`,
      );
    }

    // 2. roc-validators-manifest.json covers >= 243 scoring apps
    const manifest = readRepoJson("pkgs/id-explorer/src/roc-validators-manifest.json");
    const manifestEntries = Array.isArray(manifest)
      ? manifest
      : Array.isArray(manifest.entries)
        ? manifest.entries
        : Array.isArray(manifest.apps)
          ? manifest.apps
          : Object.values(manifest.entries ?? manifest.apps ?? manifest.validators ?? {});
    const scoringEntries = manifestEntries.filter(
      (e) => e && e.scoring !== false && e.hasAppResult !== false && e.has_app_result !== false,
    );
    assert.ok(
      scoringEntries.length >= 243,
      `roc-validators-manifest.json must cover >= 243 scoring apps, got ${scoringEntries.length} (Finding #9)`,
    );

    // 3. doc/roc-arcade-program/catalog-crosswalk.json accounts for all 1,413 #28437 entries
    const crosswalk = readRepoJson("doc/roc-arcade-program/catalog-crosswalk.json");
    const cwEntries = Array.isArray(crosswalk)
      ? crosswalk
      : [
          ...(Array.isArray(crosswalk.entries)
            ? crosswalk.entries
            : Array.isArray(crosswalk.items)
              ? crosswalk.items
              : []),
          ...(Array.isArray(crosswalk.tags) ? crosswalk.tags : []),
        ];
    const cwTotalRaw =
      crosswalk?.summary?.totalEntries ??
      crosswalk?.summary?.total_entries ??
      crosswalk?.summary?.total ??
      crosswalk?.totalEntries ??
      crosswalk?.total_entries ??
      cwEntries.length;
    const cwTotal = Number(cwTotalRaw);
    assert.equal(
      cwTotal,
      1413,
      `doc/roc-arcade-program/catalog-crosswalk.json must account for all 1,413 #28437 entries, got ${cwTotal} (Finding #14)`,
    );
    if (cwEntries.length > 0) {
      assert.equal(cwEntries.length, 1413, `crosswalk entries array must have 1,413 items, got ${cwEntries.length}`);
    }

    // 4. doc/roc-arcade-program/platforms/HARDWARE_TARGETS.md accounts for all 148 #28451 hardware targets
    const hwText = readRepoText("doc/roc-arcade-program/platforms/HARDWARE_TARGETS.md");
    const hwTableRows = hwText
      .split("\n")
      .map((line) => line.trim())
      .filter(
        (line) =>
          /^\|(?:\s*(?:\*\*)?`?(?:#?\d+|[A-Za-z0-9]))/.test(line) &&
          !/^\|\s*:?-{2,}/.test(line) &&
          !/^\|\s*(?:#|No\.?|Target|ID|Platform|Name|System|Entry)\s*\|/i.test(line),
      );
    assert.ok(
      hwTableRows.length >= 148,
      `HARDWARE_TARGETS.md must document all 148 #28451 hardware targets as table rows (found ${hwTableRows.length})`,
    );

    // 5. Zero drift across CENSUS.json, games/INDEX.md, and STATUS.md vs onDiskAppCount
    const census = readRepoJson("doc/roc-arcade-program/CENSUS.json");
    assert.equal(
      census?.summary?.apps_total,
      onDiskAppCount,
      `CENSUS.json summary.apps_total (${census?.summary?.apps_total}) drifted from on-disk apps (${onDiskAppCount}) (Finding #19C)`,
    );
    assert.equal(
      census?.apps?.length,
      onDiskAppCount,
      `CENSUS.json apps.length (${census?.apps?.length}) drifted from on-disk apps (${onDiskAppCount})`,
    );
    assert.equal(
      census?.summary?.thin_apps?.length ?? -1,
      0,
      `CENSUS.json must report 0 thin_apps, got ${census?.summary?.thin_apps?.length}`,
    );

    const indexMd = readRepoText("doc/roc-arcade-program/games/INDEX.md");
    const indexedSlugs = new Set(
      [...indexMd.matchAll(/^\|\s*`([a-z0-9-]+)`\s*\|/gm)].map((m) => m[1]),
    );
    const missingFromIndex = onDiskApps.filter((slug) => !indexedSlugs.has(slug));
    assert.equal(
      missingFromIndex.length,
      0,
      `games/INDEX.md missing ${missingFromIndex.length} on-disk apps (Finding #19C): [${missingFromIndex
        .slice(0, 10)
        .join(", ")}]`,
    );

    const statusMd = readRepoText("doc/roc-arcade-program/STATUS.md");
    const manifestRowMatch = /\|\s*`pkgs\/id\/apps\/`\s*manifests\s*\|[^|]+\|\s*\*\*(\d+)\*\*/.exec(statusMd);
    assert.ok(manifestRowMatch, "STATUS.md must include verified `pkgs/id/apps/` manifests metric row");
    assert.equal(
      Number(manifestRowMatch[1]),
      onDiskAppCount,
      `STATUS.md manifest count (${manifestRowMatch[1]}) drifted from on-disk apps (${onDiskAppCount})`,
    );
  });
});
