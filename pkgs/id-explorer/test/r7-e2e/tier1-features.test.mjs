// Round 7 Opaque-Box E2E — Tier 1 Feature & Gap Verification (Areas 1, 2, 3, 6, 7, 8, 9, 11)
// Every test names its oracle per doc/agents/testing-doctrine.md.

import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import test from "node:test";

import {
  ALL_25_SYSTEMS,
  ID_EXPLORER_ROOT,
  POSITIVE_FIXTURES,
  REPO_ROOT,
  createSystemAdapter,
  loadFixtureBytes,
  readExplorerFile,
  readRepoFile,
  sha256Hex,
  stripJsComments,
} from "../r6-e2e/harness.mjs";
import { catalogDb } from "../catalog-db.mjs";
import {
  resetSemanticVectorCache,
  semanticSearchResponse,
  storeActor,
  storeCatalog,
  storeResponse,
} from "../../src/store.mjs";
import { buildIndex, search, suggest } from "../../store/search.mjs";
import {
  showSuperFirstLoadNotice,
  showWebNoticeToast,
} from "../../platforms/first-load-notice.mjs";
import { maybeShowFirstLoadNotice } from "../../system/system.mjs";
import { SuperWorld } from "../../super/world.mjs";
import { VM_CORE_SYSTEM_MAP } from "../../src/vm-score-verifier.mjs";

const ORIGIN = "https://id.test";
const OWNER = "owner@example.org";
const MEMBER = "creator@example.org";
const GUEST = { id: "u-" + "0".repeat(64), admin: false, guest: true };
const ASSETS = { fetch: () => new Response(null, { status: 404 }) };
const GITHUB_SHA_URL_RE =
  /^https:\/\/github\.com\/([^/]+)\/([^/]+)\/(?:tree|blob)\/([0-9a-f]{40})(?:\/(.*))?$/;

function makeMemoryStorage(initial = {}) {
  const map = new Map(Object.entries(initial));
  return {
    getItem(k) {
      return map.has(k) ? map.get(k) : null;
    },
    setItem(k, v) {
      map.set(String(k), String(v));
    },
    removeItem(k) {
      map.delete(String(k));
    },
  };
}

function makeMockDom() {
  const createEl = (tag) => {
    const attrs = new Map();
    const children = [];
    const listeners = new Map();
    const node = {
      tagName: tag.toUpperCase(),
      className: "",
      style: {},
      parentNode: null,
      ownerDocument: null,
      _text: "",
      setAttribute(k, v) {
        attrs.set(String(k), String(v));
      },
      getAttribute(k) {
        return attrs.get(String(k)) ?? null;
      },
      appendChild(child) {
        child.parentNode = node;
        children.push(child);
        return child;
      },
      removeChild(child) {
        const idx = children.indexOf(child);
        if (idx >= 0) {
          children.splice(idx, 1);
          child.parentNode = null;
        }
        return child;
      },
      remove() {
        if (node.parentNode) node.parentNode.removeChild(node);
      },
      addEventListener(type, fn) {
        if (!listeners.has(type)) listeners.set(type, new Set());
        listeners.get(type).add(fn);
      },
      removeEventListener(type, fn) {
        listeners.get(type)?.delete(fn);
      },
      get children() {
        return children;
      },
      get textContent() {
        return this._text + children.map((c) => c.textContent).join("");
      },
      set textContent(v) {
        this._text = String(v);
        children.length = 0;
      },
    };
    return node;
  };

  const doc = {
    createElement(tag) {
      const el = createEl(tag);
      el.ownerDocument = doc;
      return el;
    },
    createTextNode(text) {
      return { textContent: String(text), parentNode: null };
    },
  };
  const win = {
    addEventListener() {},
    removeEventListener() {},
    requestAnimationFrame() {
      return 1;
    },
    cancelAnimationFrame() {},
    navigator: { getGamepads: () => [] },
  };
  doc.defaultView = win;
  return { doc, win, container: doc.createElement("div") };
}

function findAll(root, pred, acc = []) {
  if (!root) return acc;
  if (pred(root)) acc.push(root);
  for (const child of root.children || []) {
    findAll(child, pred, acc);
  }
  return acc;
}

function callStore(db, actor, cmdOrQuery) {
  if (typeof cmdOrQuery === "string") {
    return storeResponse(new Request(ORIGIN + "/try/store/api" + cmdOrQuery), db, actor, ASSETS);
  }
  if (!cmdOrQuery) {
    return storeResponse(new Request(ORIGIN + "/try/store/api"), db, actor, ASSETS);
  }
  return storeResponse(
    new Request(ORIGIN + "/try/store/api", {
      method: "POST",
      headers: { origin: ORIGIN, "content-type": "application/json" },
      body: JSON.stringify(cmdOrQuery),
    }),
    db,
    actor,
    ASSETS,
  );
}

// ---------------------------------------------------------------------------
// Area 1: Workers AI binding + catalog stats/tags/categories/BM25/autocomplete
// ---------------------------------------------------------------------------

test("Area 1 (G1): wrangler.launchpad.jsonc enables Workers AI binding and Launchpad catalog exposes stats, tags, categories, BM25, autocomplete, and semantic search (oracle: ORIGINAL_REQUEST Area 1)", async (t) => {
  const rawJsonc = await readExplorerFile("wrangler.launchpad.jsonc");
  const stripped = stripJsComments(rawJsonc).replace(/,\s*([}\]])/g, "$1");
  const parsed = JSON.parse(stripped);
  assert.deepEqual(
    parsed.ai,
    { binding: "AI" },
    'wrangler.launchpad.jsonc must enable top-level "ai": { "binding": "AI" }',
  );

  const db = catalogDb();
  t.after(db.close);
  const res = await callStore(db, GUEST);
  assert.equal(res.status, 200);
  const body = await res.json();
  assert.ok(Array.isArray(body.listings) && body.listings.length >= 400, `Expected >= 400 listings, got ${body.listings?.length}`);

  // Categories / genres / tags present on listings
  const withGenreOrCategory = body.listings.filter(
    (item) => Boolean(item.primaryGenre || item.category || (Array.isArray(item.genres) && item.genres.length > 0)),
  );
  assert.equal(withGenreOrCategory.length, body.listings.length, "Every catalog listing must expose category/genre metadata");

  // Usage stats surface present on catalog payload
  const sampleListing = body.listings.find((item) => item.id === "chess") || body.listings[0];
  assert.ok(sampleListing, "Catalog must include listings");
  for (const key of ["users", "opens", "playHours", "replays"]) {
    assert.ok(
      typeof sampleListing[key] === "number",
      `Expected numeric ${key} on listing "${sampleListing.id}"`,
    );
  }

  // Unified BM25 search + dropdown autocomplete over live catalog listings
  const index = buildIndex(body.listings);
  const chessResults = search(index, "chess", { limit: 10 });
  assert.ok(chessResults.length > 0, "BM25 search for 'chess' must return results");
  assert.equal(chessResults[0].id, "chess", "BM25 search for 'chess' must rank chess first");

  const suggestions = suggest(index, "ast", { limit: 8 });
  const suggestedApps = Array.isArray(suggestions) ? suggestions : suggestions?.apps || [];
  assert.ok(suggestedApps.length > 0, "Autocomplete suggest('ast') must return app suggestions");
  assert.ok(
    suggestedApps.some((s) => String(s.id || s.label || "").toLowerCase().includes("asteroids")),
    "Autocomplete suggest('ast') must surface asteroids",
  );

  // Semantic search endpoint with AI binding returns ranked results (not 503)
  resetSemanticVectorCache();
  const mockAi = {
    async run(_model, input) {
      return {
        data: input.text.map((txt) => {
          const s = String(txt).toLowerCase();
          return [
            /chess|board|checkmate|king/.test(s) ? 1.0 : 0.05,
            /asteroid|space|ship|laser/.test(s) ? 1.0 : 0.05,
          ];
        }),
      };
    },
  };
  const semRes = await semanticSearchResponse(
    new Request(`${ORIGIN}/try/store/api/semantic?q=board%20checkmate&limit=5`),
    { AI: mockAi },
    { listings: body.listings.slice(0, 30), vectorCache: new Map() },
  );
  assert.equal(semRes.status, 200, "/try/store/api/semantic must return 200 when AI binding is configured");
  const semBody = await semRes.json();
  assert.ok(Array.isArray(semBody.results) && semBody.results.length > 0);
});

// ---------------------------------------------------------------------------
// Area 2: First-load attribution clickable license link + third-party copyright
// ---------------------------------------------------------------------------

test("Area 2 (G2A): first-load-notice.mjs renders clickable <a data-notice-link='license'> in both Super splash and web toast (oracle: PROJECT_R7 G2A contract)", () => {
  const storage = makeMemoryStorage();

  // 1. Super full-screen splash with explicit licenseUrl
  const dom1 = makeMockDom();
  const superHandle = showSuperFirstLoadNotice({
    container: dom1.container,
    document: dom1.doc,
    window: dom1.win,
    storage,
    title: "Super Cartridge",
    license: "MIT",
    licenseUrl: "https://example.org/repo/blob/0123456789abcdef0123456789abcdef01234567/LICENSE-MIT",
    author: "Third-Party Dev",
    copyright: "Copyright (c) 2025 Third-Party Dev",
    autoDismissMs: 0,
  });
  const superLicenseLinks = findAll(
    dom1.container,
    (el) => el.tagName === "A" && el.getAttribute?.("data-notice-link") === "license",
  );
  assert.equal(superLicenseLinks.length, 1, "Super splash must render one <a data-notice-link='license'>");
  assert.equal(
    superLicenseLinks[0].getAttribute("href"),
    "https://example.org/repo/blob/0123456789abcdef0123456789abcdef01234567/LICENSE-MIT",
  );
  assert.equal(superLicenseLinks[0].getAttribute("target"), "_blank");
  assert.equal(superLicenseLinks[0].getAttribute("rel"), "noopener noreferrer");
  superHandle.dismiss();

  // 2. Web banner toast with omitted licenseUrl -> derives valid https:// license link
  const dom2 = makeMockDom();
  const webHandle = showWebNoticeToast({
    container: dom2.container,
    document: dom2.doc,
    window: dom2.win,
    storage,
    title: "Web App",
    license: "MIT OR Apache-2.0",
    author: "developing.today LLC & contributors",
    copyright: "Copyright developing.today LLC & contributors to the project.",
    sourceUrl: `https://github.com/developing-today/code/tree/${"a".repeat(40)}/pkgs/id/apps/chess`,
    autoDismissMs: 0,
  });
  const webLicenseLinks = findAll(
    dom2.container,
    (el) => el.tagName === "A" && el.getAttribute?.("data-notice-link") === "license",
  );
  assert.equal(webLicenseLinks.length, 1, "Web toast must render one <a data-notice-link='license'>");
  assert.match(
    webLicenseLinks[0].getAttribute("href") || "",
    /^https:\/\//,
    "Derived license link href must be a valid https:// URL",
  );
  assert.equal(webLicenseLinks[0].getAttribute("target"), "_blank");
  webHandle.dismiss();
});

test("Area 2 (G2B): system/system.mjs maybeShowFirstLoadNotice uses third-party cartridge copyright instead of hardcoding developing.today (oracle: PROJECT_R7 G2B)", async () => {
  const dom = makeMockDom();
  const storage = makeMemoryStorage();
  const captured = [];

  const result = await maybeShowFirstLoadNotice({
    container: dom.container,
    storage,
    sys: {
      id: "nes",
      displayName: "NES",
      license: {
        spdx: "MIT OR Apache-2.0",
        upstreamUrl: `https://github.com/developing-today/code/tree/${"b".repeat(40)}/pkgs/id-explorer/platforms/adapters/nes.mjs`,
      },
    },
    cartEntry: {
      title: "Homebrew Quest",
      spdx: "MIT",
      author: "Pixel Forge Studio",
      copyright: "Copyright (c) 2025 Pixel Forge Studio",
      upstreamUrl: `https://github.com/pixelforge/homebrew-quest/tree/${"c".repeat(40)}`,
      vendorUrl: `https://github.com/developing-today-vendored/homebrew-quest/tree/${"c".repeat(40)}`,
    },
    loadNoticeModule: async () => ({
      isFirstLoadNoticeHidden: () => false,
      showWebNoticeToast(opts) {
        captured.push(opts);
        return showWebNoticeToast({ ...opts, document: dom.doc, window: dom.win, autoDismissMs: 0 });
      },
    }),
  });

  assert.equal(result.shown, true);
  assert.equal(captured.length, 1);
  assert.ok(
    String(captured[0].copyright || "").includes("Pixel Forge Studio"),
    `Expected third-party copyright to mention 'Pixel Forge Studio', got: ${captured[0].copyright}`,
  );
  assert.equal(
    String(captured[0].copyright || "").toLowerCase().includes("developing.today"),
    false,
    `Third-party cartridge notice must NOT hardcode developing.today copyright, got: ${captured[0].copyright}`,
  );
});

// ---------------------------------------------------------------------------
// Area 3: 100% of /try/store/api listings carry commit-SHA-pinned sourceUrl + license
// ---------------------------------------------------------------------------

test("Area 3 (G3): 100% of /try/store/api listings carry valid 40-hex commit-SHA-pinned sourceUrl pointing to real repo paths and non-empty license (oracle: ORIGINAL_REQUEST Area 3 & PROJECT_R7 G3)", async (t) => {
  const db = catalogDb();
  t.after(db.close);
  const res = await callStore(db, GUEST);
  assert.equal(res.status, 200);
  const { listings } = await res.json();
  assert.ok(listings.length >= 400, `Expected >= 400 listings, got ${listings.length}`);

  const failures = [];
  for (const item of listings) {
    if (typeof item.license !== "string" || item.license.trim().length === 0) {
      failures.push(`${item.id}: missing or empty license`);
    }
    if (typeof item.sourceUrl !== "string" || !GITHUB_SHA_URL_RE.test(item.sourceUrl)) {
      failures.push(`${item.id}: invalid or unpinned sourceUrl (${item.sourceUrl})`);
      continue;
    }
    const match = GITHUB_SHA_URL_RE.exec(item.sourceUrl);
    const [, org, repo, , relPath] = match;
    if (org === "developing-today" && repo === "code" && relPath) {
      const cleanRel = relPath.replace(/\/+$/, "");
      const absPath = resolve(REPO_ROOT, cleanRel);
      if (!existsSync(absPath)) {
        failures.push(`${item.id}: sourceUrl repo path does not exist on disk (${cleanRel})`);
      }
    }
  }

  assert.deepEqual(
    failures,
    [],
    `Found ${failures.length} listings failing Area 3 sourceUrl/license provenance:\n${failures.slice(0, 20).join("\n")}`,
  );
});

// ---------------------------------------------------------------------------
// Area 6: Zero inline <style> in system/index.html, selectors in system.css,
//         and writeMemory -> readMemory round-trip on all 25 VMs
// ---------------------------------------------------------------------------

test("Area 6 (G4): /try/system/index.html has zero inline <style> tags and key UI selectors exist in system/system.css (oracle: CSP style-src 'self')", async () => {
  const html = await readExplorerFile("system/index.html");
  assert.equal(
    /<style\b/i.test(html),
    false,
    "pkgs/id-explorer/system/index.html must contain zero inline <style> tags (blocked by CSP style-src 'self')",
  );
  assert.match(
    html,
    /<link\b[^>]*rel=["']stylesheet["'][^>]*href=["']\/try\/system\/system\.css["']/i,
    "system/index.html must load /try/system/system.css via <link rel='stylesheet'>",
  );

  const css = await readExplorerFile("system/system.css");
  const requiredSelectors = [
    ".sr-only",
    ".first-load-notice-mount",
    ".active-app-banner",
    ".cartridge-dropzone",
    ".cartridge-search-bar",
    ".cartridge-list",
    ".cart-badge",
  ];
  for (const sel of requiredSelectors) {
    assert.ok(css.includes(sel), `system/system.css must define selector "${sel}"`);
  }
});

test("Area 6 (G5): ALL 25 VMs expose writeMemory(offset, byte) with working writeMemory -> readMemory round-trip (oracle: PROJECT_R7 G5)", async () => {
  const failures = [];
  for (const sysId of ALL_25_SYSTEMS) {
    try {
      const extraOpts = {};
      if (VM_CORE_SYSTEM_MAP[sysId]) {
        const coreBuf = readFileSync(resolve(ID_EXPLORER_ROOT, "src", VM_CORE_SYSTEM_MAP[sysId]));
        extraOpts.coreWasmBytes = new Uint8Array(coreBuf.buffer, coreBuf.byteOffset, coreBuf.byteLength);
      }
      const adapter = await createSystemAdapter(sysId, { extraOpts });
      const rom = loadFixtureBytes(POSITIVE_FIXTURES[sysId]);
      await adapter.load(rom);

      if (typeof adapter.writeMemory !== "function") {
        failures.push(`${sysId}: missing writeMemory(offset, byte)`);
        continue;
      }
      if (typeof adapter.readMemory !== "function") {
        failures.push(`${sysId}: missing readMemory(offset, length)`);
        continue;
      }

      // Probe a writable RAM offset (0x200 for CHIP-8 family, 0xC000 WRAM for GB/GBC, 0 otherwise)
      const probeOffset =
        sysId === "chip8" || sysId === "superchip" || sysId === "xochip"
          ? 0x200
          : sysId === "gb" || sysId === "gbc"
            ? 0xc000
            : 0;
      const before = adapter.readMemory(probeOffset, 1);
      if (!before || before.length !== 1) {
        failures.push(`${sysId}: readMemory(${probeOffset}, 1) did not return 1 byte`);
        continue;
      }
      const origByte = before[0];
      const nextByte = (origByte ^ 0x5a) & 0xff;
      const writeRes = adapter.writeMemory(probeOffset, nextByte);
      const writeOk = writeRes === true || writeRes?.ok === true;
      if (!writeOk) {
        failures.push(`${sysId}: writeMemory(${probeOffset}, 0x${nextByte.toString(16)}) returned ${JSON.stringify(writeRes)}`);
        continue;
      }
      const after = adapter.readMemory(probeOffset, 1);
      if (!after || after[0] !== nextByte) {
        failures.push(
          `${sysId}: readMemory after writeMemory mismatch (expected 0x${nextByte.toString(16)}, got 0x${(after?.[0] ?? -1).toString(16)})`,
        );
        continue;
      }
      // Restore original byte
      adapter.writeMemory(probeOffset, origByte);
      const restored = adapter.readMemory(probeOffset, 1);
      if (!restored || restored[0] !== origByte) {
        failures.push(`${sysId}: failed to restore original byte at offset ${probeOffset}`);
      }
    } catch (err) {
      failures.push(`${sysId}: threw ${err?.message || err}`);
    }
  }

  assert.deepEqual(
    failures,
    [],
    `writeMemory round-trip failed on ${failures.length}/25 VMs:\n${failures.join("\n")}`,
  );
});

// ---------------------------------------------------------------------------
// Areas 7 & 8: Cold-boot cabinet preservation, Catalog <-> SuperWorld sync,
//              and /try/warehouse-sim/ 1x / 10x / 100x presets
// ---------------------------------------------------------------------------

test("Areas 7 & 8 (G7): fresh Catalog DO + user publish preserves all built-in repo cabinets in Warehouse (oracle: PROJECT_R7 G7)", async (t) => {
  const db = catalogDb();
  t.after(db.close);
  const member = await storeActor("issuer/sub", MEMBER, OWNER, MEMBER);

  const pubRes = await callStore(db, member, {
    op: "publish",
    listing: {
      kind: "app",
      namespace: member.id,
      name: "Cold Boot Cabinet App",
      description: "Verifies built-in repo cabinets do not vanish on first user publish.",
      platforms: ["Web"],
      version: "1.0.0",
      topology: "local",
      primaryGenre: "arcade",
    },
    filename: "cold-boot.html",
    base64: Buffer.from("<h1>Cold Boot</h1>").toString("base64"),
  });
  assert.equal(pubRes.status, 200);
  const pubBody = await pubRes.json();
  assert.ok(pubBody.id && pubBody.placement);

  const plRes = await callStore(db, GUEST, "?placements=1");
  assert.equal(plRes.status, 200);
  const plBody = await plRes.json();
  const ids = new Set(plBody.placements.map((p) => p.id));

  assert.ok(ids.has(pubBody.id), "Published user app must be present in Warehouse placements");
  assert.ok(
    plBody.placements.length >= 380,
    `Cold-boot publish must preserve all built-in repo cabinets (expected >= 380 placements, got ${plBody.placements.length})`,
  );
  for (const builtinId of ["asteroids", "bricks", "chess", "chip8"]) {
    assert.ok(ids.has(builtinId), `Built-in repo cabinet "${builtinId}" must remain placed after user publish`);
  }
});

test("Areas 7 & 8 (G6): Catalog DO <-> SuperWorld DO bidirectional sync & lazy hydration (oracle: PROJECT_R7 G6)", async (t) => {
  const sqlite = await import("node:sqlite").catch(() => null);
  if (!sqlite) return t.skip("Requires built-in node:sqlite");

  const catDb = catalogDb();
  t.after(catDb.close);
  const worldDb = new sqlite.DatabaseSync(":memory:");
  t.after(() => worldDb.close());

  const admin = await storeActor("issuer/admin", OWNER, OWNER);
  const member = await storeActor("issuer/member", MEMBER, OWNER, MEMBER);

  // Publish a cabinet in Catalog DO first
  const pubRes = await callStore(catDb, member, {
    op: "publish",
    listing: {
      kind: "app",
      namespace: member.id,
      name: "Synced Cabinet",
      description: "Tests lazy hydration and writeback between Catalog DO and SuperWorld DO.",
      platforms: ["Web"],
      version: "1.0.0",
      topology: "local",
      primaryGenre: "arcade",
    },
    filename: "synced.html",
    base64: Buffer.from("<h1>Synced</h1>").toString("base64"),
  });
  assert.equal(pubRes.status, 200);
  const { id: cabId } = await pubRes.json();

  // Wire a mock STORE DO stub backed by our in-memory Catalog DB (mirrors PublicLaunchpad.fetch)
  const storeStub = {
    async fetch(reqOrUrl, init) {
      const req = reqOrUrl instanceof Request ? reqOrUrl : new Request(reqOrUrl, init);
      const url = new URL(req.url);
      if (url.pathname === "/internal/warehouse/state" && req.method === "GET") {
        const catalog = storeCatalog(catDb);
        const placements = catDb.transactionSync(() => catalog.listPlacements().placements);
        const arcadeLayout = catalog.getArcadeLayout().slots;
        return Response.json({ ok: true, placements, arcadeLayout });
      }
      if (url.pathname === "/internal/warehouse/writeback" && req.method === "POST") {
        const body = await req.json();
        const catalog = storeCatalog(catDb);
        if (body?.kind === "arcade-layout") {
          const res = catDb.transactionSync(() =>
            catalog.applyExternalArcadeLayout(body.slots ?? null, String(body.actor || "super-world")),
          );
          return Response.json(res);
        }
        if (body?.kind === "placements") {
          const res = catDb.transactionSync(() =>
            catalog.applyExternalPlacements(body.placements ?? [], {
              history: body.history ?? [],
              replace: body.replace === true,
            }),
          );
          return Response.json(res);
        }
        return Response.json({ error: "Unknown writeback kind" }, { status: 400 });
      }
      // Forward to storeResponse with admin actor for /try/store/api
      const mappedUrl =
        url.pathname.startsWith("/try/store/api")
          ? req.url
          : `${ORIGIN}/try/store/api${url.search}`;
      const bodyText = req.method === "POST" ? await req.text() : undefined;
      const fwd = new Request(mappedUrl, {
        method: req.method,
        headers: { origin: ORIGIN, "content-type": "application/json" },
        ...(bodyText !== undefined ? { body: bodyText } : {}),
      });
      return storeResponse(fwd, catDb, admin, ASSETS);
    },
  };
  const env = {
    STORE: {
      idFromName: () => "catalog-id",
      get: () => storeStub,
    },
  };

  const sql = { exec: (query, ...args) => worldDb.prepare(query).all(...args) };
  const visitors = [];
  const pendingWaitUntil = [];
  const ctx = {
    storage: { sql, transactionSync: (fn) => fn() },
    getWebSockets: () => visitors,
    waitUntil: (p) => pendingWaitUntil.push(Promise.resolve(p)),
  };
  const world = new SuperWorld(ctx, env);

  // Create root-admin WebSocket
  let att = { player: { x: 0, y: 0, id: admin.id }, user: admin.id, tokens: 35, at: Date.now(), rootAdmin: true };
  const adminWs = {
    packets: [],
    readyState: 1,
    deserializeAttachment: () => structuredClone(att),
    serializeAttachment: (x) => {
      att = structuredClone(x);
    },
    send: (x) => adminWs.packets.push(JSON.parse(x)),
    close() {
      this.readyState = 3;
    },
  };
  visitors.push(adminWs);

  let reqId = 1;
  async function sendAdmin(payload) {
    const request = reqId++;
    await world.webSocketMessage(adminWs, JSON.stringify({ type: "admin", request, ...payload }));
    if (pendingWaitUntil.length > 0) {
      await Promise.all(pendingWaitUntil.splice(0));
    }
    return adminWs.packets.find((m) => m.type === "admin" && m.request === request);
  }

  // 1. Lazy hydration: SuperWorld starts empty, cabinet-list should hydrate from Catalog DO
  const listRes = await sendAdmin({ op: "cabinet-list" });
  assert.equal(listRes.ok, true);
  assert.ok(
    Array.isArray(listRes.placements) && listRes.placements.some((p) => p.id === cabId),
    "SuperWorld DO must lazily hydrate placements from Catalog DO when empty",
  );

  // 2. In-world pickup + drop persists back to Catalog DO
  const pickRes = await sendAdmin({ op: "cabinet-pickup", cabinetId: cabId });
  assert.equal(pickRes.ok, true);
  const targetX = 1850;
  const targetY = -1240;
  const dropRes = await sendAdmin({ op: "cabinet-drop", cabinetId: cabId, x: targetX, y: targetY });
  assert.equal(dropRes.ok, true);

  // Verify Catalog DO now reflects the in-world drop coordinates
  const catPlRes = await callStore(catDb, GUEST, "?placements=1");
  const catPlBody = await catPlRes.json();
  const updatedInCatalog = catPlBody.placements.find((p) => p.id === cabId);
  assert.ok(updatedInCatalog, "Cabinet must still exist in Catalog DO");
  assert.equal(updatedInCatalog.worldPos.x, targetX, "In-world drop worldPos.x must persist back to Catalog DO");
  assert.equal(updatedInCatalog.worldPos.y, targetY, "In-world drop worldPos.y must persist back to Catalog DO");

  // 3. Also verify src/public.ts wires /internal/cabinets/sync forwarding
  const publicSrc = await readExplorerFile("src/public.ts");
  assert.match(
    publicSrc,
    /\/internal\/cabinets\/sync/,
    "src/public.ts must forward Catalog cabinet mutations to SuperWorld /internal/cabinets/sync",
  );
  assert.match(
    publicSrc,
    /\/internal\/arcade-layout\/sync/,
    "src/public.ts must forward Catalog arcade-layout mutations to SuperWorld /internal/arcade-layout/sync",
  );
});

test("Area 8 (G8): /try/warehouse-sim/ exposes interactive 1x / 10x / 100x scale preset controls (oracle: ORIGINAL_REQUEST Area 8 & PROJECT_R7 G8)", async () => {
  const html = await readExplorerFile("warehouse-sim/index.html");
  const appSrc = await readExplorerFile("warehouse-sim/app.mjs");

  assert.match(html, /\b1x\b/i, "warehouse-sim/index.html must expose a 1x scale preset control");
  assert.match(html, /\b10x\b/i, "warehouse-sim/index.html must expose a 10x scale preset control");
  assert.match(html, /\b100x\b/i, "warehouse-sim/index.html must expose a 100x scale preset control");
  assert.match(
    appSrc,
    /10x|100x|scalePreset|applyScalePreset|preset/i,
    "warehouse-sim/app.mjs must wire interactive 1x/10x/100x scale preset handling",
  );
});

// ---------------------------------------------------------------------------
// Area 9: store/publish.mjs exposes optional buildProof & previousLicenseFiles
// ---------------------------------------------------------------------------

test("Area 9 (G9): store/publish.mjs exposes optional buildProof and previousLicenseFiles inputs (oracle: PROJECT_R7 G9)", async () => {
  const publishSrc = await readExplorerFile("store/publish.mjs");
  assert.ok(
    publishSrc.includes("buildProof"),
    "store/publish.mjs must expose optional buildProof input/payload wiring",
  );
  assert.ok(
    publishSrc.includes("previousLicenseFiles"),
    "store/publish.mjs must expose optional previousLicenseFiles input/payload wiring",
  );
});

// ---------------------------------------------------------------------------
// Area 11 / Polish: fleet-schedule-registry.md & wasm-size-budgets.txt
// ---------------------------------------------------------------------------

test("Area 11 / Polish (G11): doc/fleet-schedule-registry.md matches vendor-sync.yml (45 min / mirror-and-sync) and wasm-size-budgets.txt covers mirror-vault (oracle: PROJECT_R7 G11)", async () => {
  const workflowSrc = await readRepoFile(".github/workflows/vendor-sync.yml");
  assert.match(workflowSrc, /timeout-minutes:\s*45/, "vendor-sync.yml timeout-minutes expected to be 45");
  assert.match(workflowSrc, /mirror-and-sync/, "vendor-sync.yml scheduled mode expected to be mirror-and-sync");

  const registrySrc = await readRepoFile("doc/fleet-schedule-registry.md");
  const vendorRow = registrySrc
    .split("\n")
    .find((line) => line.includes("`vendor-sync.yml`"));
  assert.ok(vendorRow, "doc/fleet-schedule-registry.md must contain a row for vendor-sync.yml");
  assert.match(
    vendorRow,
    /45\s*min/i,
    `vendor-sync.yml row in doc/fleet-schedule-registry.md must document 45 min timeout; got:\n${vendorRow}`,
  );
  assert.match(
    vendorRow,
    /mirror-and-sync/i,
    `vendor-sync.yml row in doc/fleet-schedule-registry.md must document mirror-and-sync scheduled mode; got:\n${vendorRow}`,
  );

  const budgetsSrc = await readRepoFile("pkgs/id/examples/wasm-size-budgets.txt");
  assert.match(
    budgetsSrc,
    /^mirror-vault\s+\d+/m,
    "pkgs/id/examples/wasm-size-budgets.txt must contain a budget row for mirror-vault",
  );
});
