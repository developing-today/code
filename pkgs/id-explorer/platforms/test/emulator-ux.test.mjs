import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  FIRST_LOAD_NOTICE_STORAGE_KEY,
  buildLocalCartridgeEntry,
  canLoadCartridgeEntry,
  createRocAppAdapter,
  deriveCommitPinnedRawUrl,
  extractLaunchQueryParams,
  extractPublishedCartridgesFromStore,
  fetchCartridgeBytes,
  fetchRocAppsCatalog,
  filterUnifiedCatalog,
  loadLocalCartridgeWithAdapter,
  maybeShowFirstLoadNotice,
  mergeAndFilterCartridges,
  normalizeRocAppEntry,
  normalizeVendoredCartridgeEntry,
  paginateCatalogItems,
  parseSplitsMsInput,
  resolveSaveLookupIdentity,
  resolveVendoredRawUrl,
  resolveVmTelemetryEnabled,
  sanitizeLocalFilenameToSlug,
  selectReplayRomUploadStrategy,
  stepSingleFrame,
  syncFirstLoadNoticePreference,
  triggerFirstLoadNoticeForCurrentLoad,
  verifyPinnedEntrySha256,
} from "../../system/system.mjs";
import { parseConsoleRoute } from "../console-switcher.mjs";
import { defaultRegistry } from "../system-registry.mjs";
import { sha256Hex } from "../sha256.mjs";
import { createMemorySaveStore } from "../save-envelope.mjs";
import { createAdapter as createWasm4Adapter } from "../adapters/wasm4.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const platformsDir = path.resolve(here, "..");
const indexHtmlPath = path.resolve(here, "../../system/index.html");

test("F14 local cartridge upload loads real WASM-4 ROMs without manifest pin and isolates saves by SHA-256 (oracle: M3 F14 local upload & save isolation)", async () => {
  const sys = defaultRegistry.get("wasm4");
  const beaconBytes = new Uint8Array(
    fs.readFileSync(path.join(platformsDir, "fixtures/wasm4/beacon.wasm")),
  );
  const counterBytes = new Uint8Array(
    fs.readFileSync(path.join(platformsDir, "fixtures/wasm4/counter-save.wasm")),
  );
  const store = createMemorySaveStore();

  const adapterA = createWasm4Adapter();
  const resA = await loadLocalCartridgeWithAdapter({
    adapter: adapterA,
    bytes: beaconBytes,
    filename: "my-local-beacon.wasm",
    sys,
  });
  assert.equal(resA.ok, true);
  assert.equal(resA.entry.isLocal, true);
  assert.equal(resA.entry.spdx, "local-upload");
  assert.equal(resA.entry.slug, "my-local-beacon");
  assert.equal(resA.digest, sha256Hex(beaconBytes));
  assert.equal(resA.entry.sha256, resA.digest);
  adapterA.runFrame();
  const snapA = adapterA.snapshot();
  assert.equal(snapA.ok, true);
  assert.equal(store.put(snapA.envelope).ok, true);

  const adapterB = createWasm4Adapter();
  const resB = await loadLocalCartridgeWithAdapter({
    adapter: adapterB,
    bytes: counterBytes,
    filename: "C:\\Games\\Counter Save!.wasm",
    sys,
  });
  assert.equal(resB.ok, true);
  assert.equal(resB.entry.slug, "counter-save");
  assert.equal(resB.digest, sha256Hex(counterBytes));
  assert.notEqual(resA.digest, resB.digest);
  adapterB.runFrame();
  const snapB = adapterB.snapshot();
  assert.equal(snapB.ok, true);
  assert.equal(store.put(snapB.envelope).ok, true);

  const lookupA = resolveSaveLookupIdentity({
    adapter: adapterA,
    activeSystem: sys,
    activeCartDigest: resA.digest,
    activeCartEntry: resA.entry,
  });
  const lookupB = resolveSaveLookupIdentity({
    adapter: adapterB,
    activeSystem: sys,
    activeCartDigest: resB.digest,
    activeCartEntry: resB.entry,
  });
  assert.equal(lookupA.sha256, resA.digest);
  assert.equal(lookupB.sha256, resB.digest);
  assert.notEqual(lookupA.sha256, lookupB.sha256);

  const storedA = store.get(lookupA.systemId, lookupA.profileId, lookupA.sha256);
  const storedB = store.get(lookupB.systemId, lookupB.profileId, lookupB.sha256);
  assert.ok(storedA);
  assert.ok(storedB);
  assert.equal(storedA.sha256, resA.digest);
  assert.equal(storedB.sha256, resB.digest);
});

test("F14 local cartridge upload fails closed on empty, oversized, and invalid bytes while preserving manifest-pin enforcement (oracle: M3 F14 fail-closed validation)", async () => {
  const sys = defaultRegistry.get("wasm4");

  assert.equal(sanitizeLocalFilenameToSlug("path/to/My Game (v2).wasm"), "my-game-v2");
  assert.equal(sanitizeLocalFilenameToSlug("..."), "local-cart");
  assert.equal(sanitizeLocalFilenameToSlug(""), "local-cart");

  // Empty file rejected before adapter
  const emptyRes = buildLocalCartridgeEntry(new Uint8Array(0), "empty.wasm", sys);
  assert.equal(emptyRes.ok, false);
  assert.equal(emptyRes.code, "empty_file");

  // Oversized file rejected before adapter.validate/load
  let validateCalled = false;
  let loadCalled = false;
  const spyAdapter = {
    validate() {
      validateCalled = true;
      return { ok: true };
    },
    load() {
      loadCalled = true;
      return { ok: true };
    },
  };
  const oversizeRes = await loadLocalCartridgeWithAdapter({
    adapter: spyAdapter,
    bytes: new Uint8Array(1024),
    filename: "huge.wasm",
    sys: { systemId: "wasm4", profileId: "wasm4", displayName: "WASM-4", limits: { maxCartridgeBytes: 128 } },
  });
  assert.equal(oversizeRes.ok, false);
  assert.equal(oversizeRes.code, "rom_too_large");
  assert.equal(validateCalled, false);
  assert.equal(loadCalled, false);

  // Invalid bytes rejected by real adapter.validate() before load()
  const realAdapter = createWasm4Adapter();
  const invalidRes = await loadLocalCartridgeWithAdapter({
    adapter: realAdapter,
    bytes: new Uint8Array([0xde, 0xad, 0xbe, 0xef]),
    filename: "corrupt.wasm",
    sys,
  });
  assert.equal(invalidRes.ok, false);

  // Bundled/manifest paths STILL enforce pinned SHA-256
  const unpinnedManifest = verifyPinnedEntrySha256(
    { cartridgeId: "wasm4/beacon", sha256: null },
    "a".repeat(64),
    null,
  );
  assert.equal(unpinnedManifest.ok, false);
});

test("F15 extractPublishedCartridgesFromStore & mergeAndFilterCartridges support live search and Go to App links (oracle: M3 F15 published cartridge picker)", () => {
  const storePayload = {
    listings: [
      { id: "roc-app-1", kind: "app", title: "Not A Cartridge", systemId: "wasm4" },
      {
        id: "cart-wasm4-starfield",
        kind: "cartridge",
        systemId: "wasm4",
        profileId: "wasm4",
        slug: "starfield",
        cartridgeId: "wasm4/starfield",
        title: "Starfield Demo",
        author: "Alice Dev",
        description: "Retro parallax starfield",
        spdx: "MIT",
        cartridgeSha256: "b".repeat(64),
        romUrl: "/try/store/roms/starfield.wasm",
      },
      {
        id: "cart-wasm4-beacon",
        kind: "cartridge",
        systemId: "wasm4",
        slug: "beacon",
        cartridgeId: "wasm4/beacon",
        title: "Beacon (Published)",
        author: "developing.today",
        spdx: "MIT",
      },
      {
        id: "cart-nes-other",
        kind: "cartridge",
        systemId: "nes",
        slug: "other",
        title: "NES Only Cart",
      },
    ],
  };

  const published = extractPublishedCartridgesFromStore(storePayload, "wasm4");
  assert.equal(published.length, 2);
  assert.equal(published[0].appId, "cart-wasm4-starfield");
  assert.equal(published[0].appUrl, "/try/store/?id=cart-wasm4-starfield");
  assert.equal(published[0].isPublished, true);

  const builtIn = [
    {
      slug: "beacon",
      cartridgeId: "wasm4/beacon",
      title: "Beacon",
      spdx: "MIT",
      sha256: "a".repeat(64),
      url: "/try/platforms/fixtures/wasm4/beacon.wasm",
    },
    {
      slug: "counter-save",
      cartridgeId: "wasm4/counter-save",
      title: "Counter Save",
      spdx: "MIT",
      sha256: "c".repeat(64),
      url: "/try/platforms/fixtures/wasm4/counter-save.wasm",
    },
  ];

  // Deduplicates wasm4/beacon while keeping published appId/appUrl AND bundled url/sha256
  const all = mergeAndFilterCartridges({ builtIn, published, query: "" });
  assert.equal(all.length, 3);
  const beacon = all.find((c) => c.cartridgeId === "wasm4/beacon");
  assert.equal(beacon.isPublished, true);
  assert.equal(beacon.appId, "cart-wasm4-beacon");
  assert.equal(beacon.appUrl, "/try/store/?id=cart-wasm4-beacon");
  assert.equal(beacon.url, "/try/platforms/fixtures/wasm4/beacon.wasm");
  assert.equal(beacon.sha256, "a".repeat(64));

  // Search by author, title, slug, appId
  assert.equal(mergeAndFilterCartridges({ builtIn, published, query: "alice" }).length, 1);
  assert.equal(mergeAndFilterCartridges({ builtIn, published, query: "PARALLAX" }).length, 1);
  assert.equal(mergeAndFilterCartridges({ builtIn, published, query: "counter" }).length, 1);
  assert.equal(mergeAndFilterCartridges({ builtIn, published, query: "nonexistent-xyz" }).length, 0);
});

test("F15 extractLaunchQueryParams strips ?cart=&appId= before strict parseConsoleRoute (oracle: M3 F15 Launchpad deep-link compatibility)", () => {
  const res = extractLaunchQueryParams(
    "?cart=starfield&appId=cart-wasm4-starfield&return=super&cabinet=1&sha256=abcdef123456",
  );
  assert.equal(res.cartSlug, "starfield");
  assert.equal(res.appId, "cart-wasm4-starfield");
  assert.equal(res.framingParams.get("return"), "super");
  assert.equal(res.framingParams.get("cabinet"), "1");
  assert.equal(res.cleanSearch, "?sha256=abcdef123456");

  // Clean search passes strict console-switcher.mjs route parser!
  const parsed = parseConsoleRoute("/try/system/wasm4/", res.cleanSearch);
  assert.equal(parsed.ok, true);
  assert.equal(parsed.value.systemId, "wasm4");
  assert.equal(parsed.value.sha256Prefix, "abcdef123456");

  // Hostile/invalid cart & appId values are rejected & stripped
  const hostile = extractLaunchQueryParams("?cart=../evil&appId=<script>alert(1)</script>");
  assert.equal(hostile.cartSlug, null);
  assert.equal(hostile.appId, null);
  assert.equal(hostile.cleanSearch, "");
});

test("F12-system maybeShowFirstLoadNotice and syncFirstLoadNoticePreference handle missing M2 module and user preference cleanly (oracle: M3 F12-system defensive contract)", async () => {
  const sys = defaultRegistry.get("wasm4");

  // 1. Module absent -> fails soft without throwing
  const missing = await maybeShowFirstLoadNotice({
    container: {},
    sys,
    loadNoticeModule: async () => {
      throw new Error("ERR_MODULE_NOT_FOUND");
    },
  });
  assert.deepEqual(missing, { shown: false, reason: "module_unavailable" });

  // 2. Hidden by user -> does not invoke showWebNoticeToast
  let toastCalls = 0;
  const hiddenRes = await maybeShowFirstLoadNotice({
    container: {},
    sys,
    loadNoticeModule: async () => ({
      isFirstLoadNoticeHidden: () => true,
      showWebNoticeToast: () => {
        toastCalls += 1;
      },
    }),
  });
  assert.deepEqual(hiddenRes, { shown: false, reason: "hidden_by_user" });
  assert.equal(toastCalls, 0);

  // 3. Visible -> invokes showWebNoticeToast with expected metadata
  let receivedOpts = null;
  const shownRes = await maybeShowFirstLoadNotice({
    container: { id: "mount" },
    sys,
    cartEntry: {
      title: "Starfield Demo",
      spdx: "MIT",
      author: "Alice Dev",
      upstreamUrl: "https://github.com/example/starfield/tree/" + "1".repeat(40),
      vendorUrl: "https://github.com/developing-today-vendored/starfield/tree/" + "2".repeat(40),
    },
    onOpenNotices: () => {},
    loadNoticeModule: async () => ({
      isFirstLoadNoticeHidden: () => false,
      showWebNoticeToast: (opts) => {
        receivedOpts = opts;
      },
    }),
  });
  assert.deepEqual(shownRes, { shown: true, reason: null });
  assert.equal(receivedOpts.title, "Starfield Demo");
  assert.equal(receivedOpts.license, "MIT");
  assert.equal(receivedOpts.author, "Alice Dev");
  assert.match(receivedOpts.sourceUrl, /[0-9a-f]{40}$/);
  assert.match(receivedOpts.vendorUrl, /[0-9a-f]{40}$/);

  // 4. Fallback storage toggle works even when M2 module is absent
  const mem = new Map();
  const storage = {
    getItem: (k) => (mem.has(k) ? mem.get(k) : null),
    setItem: (k, v) => mem.set(k, String(v)),
    removeItem: (k) => mem.delete(k),
  };
  let changeHandler = null;
  const checkbox = {
    checked: true,
    addEventListener(ev, fn) {
      if (ev === "change") changeHandler = fn;
    },
  };
  const pref = await syncFirstLoadNoticePreference({
    checkbox,
    storage,
    loadNoticeModule: async () => {
      throw new Error("absent");
    },
  });
  assert.equal(pref.hidden, false);
  assert.equal(checkbox.checked, true);
  checkbox.checked = false;
  changeHandler();
  assert.equal(mem.get(FIRST_LOAD_NOTICE_STORAGE_KEY), "1");
  checkbox.checked = true;
  changeHandler();
  assert.equal(mem.has(FIRST_LOAD_NOTICE_STORAGE_KEY), false);
});

test("system/index.html declares all F12/F14/F15/F16 UI hooks without CSP violations (oracle: M3 system/index.html structure)", () => {
  const html = fs.readFileSync(indexHtmlPath, "utf8");
  for (const id of [
    "first-load-notice-mount",
    "active-app-banner",
    "active-app-link",
    "btn-toggle-debugger",
    "cartridge-dropzone",
    "cartridge-file-input",
    "cartridge-search",
    "cartridge-count",
    "debugger-mount",
    "toggle-first-load-notice",
  ]) {
    assert.ok(html.includes(`id="${id}"`), `expected id="${id}" in system/index.html`);
  }
  assert.doesNotMatch(html, /href="data:/i);
});

test("F15+F17 extractPublishedCartridgesFromStore matches exact src/store.mjs shape (cartridgeSlug, launch, cartridgeSha256) and deduplicates cleanly (oracle: M3 store->system contract)", () => {
  const uuid = "550e8400-e29b-41d4-a716-446655440000";
  const sha = "d".repeat(64);
  const launchUrl = `/try/system/chip8/?cart=space-invaders&appId=${uuid}`;
  const storePayload = {
    listings: [
      {
        id: uuid,
        kind: "cartridge",
        name: "Space Invaders",
        systemId: "chip8",
        profileId: "chip8",
        cartridgeSlug: "space-invaders",
        launch: launchUrl,
        spdx: "CC0-1.0",
        cartridgeSha256: sha,
        author: "Archive Author",
      },
    ],
  };

  const published = extractPublishedCartridgesFromStore(storePayload, "chip8");
  assert.equal(published.length, 1);
  const entry = published[0];
  assert.equal(entry.slug, "space-invaders");
  assert.equal(entry.cartridgeId, "chip8/space-invaders");
  assert.equal(entry.sha256, sha);
  assert.equal(entry.appId, uuid);
  assert.equal(entry.source, "published");
  assert.equal(entry.isPublished, true);
  assert.equal(entry.url, null);

  // Round-trip with extractLaunchQueryParams
  const query = launchUrl.slice(launchUrl.indexOf("?"));
  const parsed = extractLaunchQueryParams(query);
  assert.equal(parsed.cartSlug, entry.slug);
  assert.equal(parsed.appId, entry.appId);

  // Deduplication with built-in chip8/space-invaders in mergeAndFilterCartridges
  const builtIn = [
    {
      slug: "space-invaders",
      cartridgeId: "chip8/space-invaders",
      systemId: "chip8",
      title: "Space Invaders",
      spdx: "CC0-1.0",
      sha256: sha,
      url: "/try/platforms/fixtures/chip8/roms/space-invaders.ch8",
    },
  ];
  const merged = mergeAndFilterCartridges({ builtIn, published, query: "" });
  assert.equal(merged.length, 1);
  assert.equal(merged[0].slug, "space-invaders");
  assert.equal(merged[0].appId, uuid);
  assert.equal(merged[0].appUrl, `/try/store/?id=${encodeURIComponent(uuid)}`);
  assert.equal(merged[0].url, "/try/platforms/fixtures/chip8/roms/space-invaders.ch8");
  assert.equal(merged[0].sha256, sha);
});

test("F15+F17 fetchCartridgeBytes downloads published cartridges via POST /try/store/api and static fixtures via GET (oracle: M3 published cartridge download)", async () => {
  const uuid = "550e8400-e29b-41d4-a716-446655440000";
  const expectedBytes = new Uint8Array([0x00, 0xe0, 0x60, 0x01, 0x12, 0x00]);
  const calls = [];

  const mockFetch = async (url, init) => {
    calls.push({ url, init });
    return {
      ok: true,
      status: 200,
      async arrayBuffer() {
        return expectedBytes.buffer.slice(0);
      },
    };
  };

  // 1. Published cartridge without static url -> POST /try/store/api { op: "download", id }
  const publishedBytes = await fetchCartridgeBytes(
    {
      slug: "space-invaders",
      cartridgeId: "chip8/space-invaders",
      source: "published",
      isPublished: true,
      appId: uuid,
      url: null,
    },
    mockFetch,
  );
  assert.deepEqual(publishedBytes, expectedBytes);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].url, "/try/store/api");
  assert.equal(calls[0].init.method, "POST");
  assert.equal(calls[0].init.headers["content-type"], "application/json");
  assert.deepEqual(JSON.parse(calls[0].init.body), { op: "download", id: uuid });

  // 2. Static/built-in fixture -> GET entry.url
  const staticBytes = await fetchCartridgeBytes(
    {
      slug: "beacon",
      cartridgeId: "wasm4/beacon",
      url: "/try/platforms/fixtures/wasm4/beacon.wasm",
    },
    mockFetch,
  );
  assert.deepEqual(staticBytes, expectedBytes);
  assert.equal(calls.length, 2);
  assert.equal(calls[1].url, "/try/platforms/fixtures/wasm4/beacon.wasm");
  assert.equal(calls[1].init, undefined);

  // 3. HTTP error rejects cleanly with status
  await assert.rejects(
    () =>
      fetchCartridgeBytes(
        { source: "published", appId: uuid, url: null },
        async () => ({ ok: false, status: 404, async arrayBuffer() { return new ArrayBuffer(0); } }),
      ),
    (err) => err instanceof Error && err.status === 404,
  );

  // 4. Missing both url and published appId fails closed without invoking fetch
  let called = false;
  await assert.rejects(
    () =>
      fetchCartridgeBytes(
        { cartridgeId: "wasm4/missing", url: null },
        async () => {
          called = true;
          return { ok: true, status: 200, async arrayBuffer() { return new ArrayBuffer(0); } };
        },
      ),
    /no ROM path configured/,
  );
  assert.equal(called, false);
});

test("R6 F1 deriveCommitPinnedRawUrl & normalizeVendoredCartridgeEntry make all 1,381+ vendored cartridges loadable with strict 40-hex commit pinning (oracle: R6 F1 vendored cartridge loadability)", () => {
  const sha40 = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";
  assert.equal(
    deriveCommitPinnedRawUrl(`https://github.com/developing-today-vendored/gb-demo/blob/${sha40}/roms/game.gb`),
    `https://raw.githubusercontent.com/developing-today-vendored/gb-demo/${sha40}/roms/game.gb`,
  );
  // Rejects branch/tag refs, short SHAs, http:, credentials, and path traversal
  assert.equal(deriveCommitPinnedRawUrl("https://github.com/org/repo/blob/main/game.gb"), null);
  assert.equal(deriveCommitPinnedRawUrl("https://github.com/org/repo/blob/v1.0.0/game.gb"), null);
  assert.equal(deriveCommitPinnedRawUrl("https://github.com/org/repo/blob/deadbeef/game.gb"), null);
  assert.equal(deriveCommitPinnedRawUrl(`http://github.com/org/repo/blob/${sha40}/game.gb`), null);
  assert.equal(deriveCommitPinnedRawUrl(`https://user:pass@github.com/org/repo/blob/${sha40}/game.gb`), null);
  assert.equal(deriveCommitPinnedRawUrl(`https://github.com/org/repo/blob/${sha40}/../secret.gb`), null);

  // Verify against the REAL vendored-cartridges.json corpus (all 1,381+ entries)
  const vendoredPath = path.resolve(here, "../../src/vendored-cartridges.json");
  const vendoredDoc = JSON.parse(fs.readFileSync(vendoredPath, "utf8"));
  const list = Array.isArray(vendoredDoc.cartridges) ? vendoredDoc.cartridges : vendoredDoc;
  assert.ok(list.length >= 1000, `expected >= 1000 vendored cartridges, got ${list.length}`);

  let loadableCount = 0;
  for (const raw of list) {
    const norm = normalizeVendoredCartridgeEntry(raw, null);
    assert.ok(norm, `failed to normalize ${raw?.cartridgeId}`);
    assert.ok(norm.rawUrl && norm.rawUrl.startsWith("https://raw.githubusercontent.com/"), `missing rawUrl for ${norm.cartridgeId}`);
    assert.ok(norm.proxyUrl && norm.proxyUrl.startsWith("/try/system/rom?id="), `missing proxyUrl for ${norm.cartridgeId}`);
    if (canLoadCartridgeEntry(norm, norm.systemId)) loadableCount += 1;
  }
  assert.equal(loadableCount, list.length, "100% of vendored cartridges must be loadable");

  // Mirrored prefers vendorUrl; unmirrored prefers upstreamUrl
  const sha40b = "1111111111222222222233333333334444444444";
  assert.match(
    resolveVendoredRawUrl({
      mirrored: true,
      vendorUrl: `https://github.com/developing-today-vendored/x/blob/${sha40}/a.nes`,
      upstreamUrl: `https://github.com/upstream/x/blob/${sha40b}/a.nes`,
    }),
    /developing-today-vendored/,
  );
  assert.match(
    resolveVendoredRawUrl({
      mirrored: false,
      vendorUrl: `https://github.com/developing-today-vendored/x/blob/${sha40}/a.nes`,
      upstreamUrl: `https://github.com/upstream/x/blob/${sha40b}/a.nes`,
    }),
    /\/upstream\//,
  );
});

test("R6 F1 fetchCartridgeBytes uses /try/system/rom proxy with rawUrl fallback and enforces strict SHA-256 verification (oracle: R6 F1 fail-closed ROM integrity)", async () => {
  const romBytes = new Uint8Array([0x4e, 0x45, 0x53, 0x1a, 0x01, 0x00, 0x00, 0x00]);
  const expectedSha = sha256Hex(romBytes);
  const sha40 = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";
  const entry = normalizeVendoredCartridgeEntry({
    cartridgeId: "nes/demo-rom",
    systemId: "nes",
    title: "Demo NES",
    sha256: expectedSha,
    mirrored: true,
    vendorUrl: `https://github.com/developing-today-vendored/nes-demo/blob/${sha40}/demo.nes`,
  });

  // 1. Proxy fails (502) -> falls back to commit-pinned rawUrl and verifies SHA-256
  const requested = [];
  const bytes = await fetchCartridgeBytes(entry, async (url) => {
    requested.push(url);
    if (url.startsWith("/try/system/rom")) {
      return { ok: false, status: 502, async arrayBuffer() { return new ArrayBuffer(0); } };
    }
    return { ok: true, status: 200, async arrayBuffer() { return romBytes.buffer.slice(0); } };
  });
  assert.deepEqual(bytes, romBytes);
  assert.equal(requested.length, 2);
  assert.equal(requested[0], "/try/system/rom?id=nes%2Fdemo-rom");
  assert.equal(requested[1], entry.rawUrl);

  // 2. Tampered bytes from upstream -> ALWAYS rejected with sha256_mismatch!
  const tampered = new Uint8Array([0xde, 0xad, 0xbe, 0xef]);
  await assert.rejects(
    () =>
      fetchCartridgeBytes(entry, async () => ({
        ok: true,
        status: 200,
        async arrayBuffer() { return tampered.buffer.slice(0); },
      })),
    (err) => err?.code === "sha256_mismatch",
  );
});

test("R6 F1 Roc apps catalog, ?app= query param, cross-system search, and pagination remove the 60-item cap (oracle: R6 F1 unified catalog & Roc runner)", async () => {
  // 1. ?app=<id> query param parsed and stripped cleanly
  const q = extractLaunchQueryParams("?app=rally&return=super");
  assert.equal(q.rocAppId, "rally");
  assert.equal(q.cleanSearch, "");
  assert.equal(q.framingParams.get("return"), "super");

  // 2. fetchRocAppsCatalog merges /try/player/catalog.json + /try/store/api
  const rocApps = await fetchRocAppsCatalog(async (url) => {
    if (url === "/try/player/catalog.json") {
      return {
        ok: true,
        async json() {
          return [
            { id: "rally", name: "Rally", category: "game", wasmSha256: "a".repeat(64) },
            { id: "local-svc", service: true },
          ];
        },
      };
    }
    return {
      ok: true,
      async json() {
        return { listings: [{ id: "rally", author: "DT Team", tags: ["racing", "arcade"] }] };
      },
    };
  });
  assert.equal(rocApps.length, 1);
  assert.equal(rocApps[0].isRocApp, true);
  assert.equal(rocApps[0].playerUrl, "/try/player/?app=rally");
  assert.equal(rocApps[0].wasmUrl, "/try/player/apps/rally-web.wasm");
  assert.deepEqual(rocApps[0].tags, ["racing", "arcade"]);
  assert.equal(canLoadCartridgeEntry(rocApps[0]), true);

  // 3. Embedded createRocAppAdapter supports pause, step, debugState, readMemory, writeMemory
  const fakeMem = new Uint8Array(64);
  fakeMem[0] = 0x55;
  const mockWebWasmApp = {
    async instantiate() {
      return {
        model: 42,
        ex: { memory: { buffer: fakeMem.buffer } },
        abiVersion: () => 1,
        sendHostEvent: () => {},
        update: () => {},
        layout: () => JSON.stringify({ kind: "text", version: 1, lines: ["Hello Roc"] }),
        view: () => "Hello Roc",
        snapshot: () => "snap1",
        restore: () => {},
        reset: () => {},
      };
    },
  };
  const rocAdapter = createRocAppAdapter({ appEntry: rocApps[0], WebWasmAppClass: mockWebWasmApp });
  const fakeWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
  assert.equal((await rocAdapter.load(fakeWasm)).ok, true);
  assert.equal(rocAdapter.getTextOutput(), "Hello Roc");
  rocAdapter.pause();
  assert.equal(rocAdapter.runFrame().paused, true);
  assert.equal(rocAdapter.step().ok, true);
  assert.equal(rocAdapter.readMemory(0, 1)[0], 0x55);
  assert.equal(rocAdapter.writeMemory(0, 0x99).ok, true);
  assert.equal(rocAdapter.readMemory(0, 1)[0], 0x99);
  assert.equal(rocAdapter.getDebugState().memorySize, 64);

  // 4. Unified cross-system filtering & pagination (no hard 60-item cap)
  const manyCarts = Array.from({ length: 145 }, (_, i) => ({
    cartridgeId: `gb/game-${i}`,
    systemId: "gb",
    slug: `game-${i}`,
    title: `GB Game ${i}`,
    isVendored: true,
  }));
  const allScope = filterUnifiedCatalog({
    scope: "all",
    vendoredAll: manyCarts,
    rocApps,
    query: "",
  });
  assert.equal(allScope.length, 146);
  const crossSearch = filterUnifiedCatalog({
    scope: "all",
    vendoredAll: manyCarts,
    rocApps,
    query: "rally",
  });
  assert.equal(crossSearch.length, 1);
  assert.equal(crossSearch[0].appId, "rally");

  const page1 = paginateCatalogItems(allScope, 60);
  assert.equal(page1.shown, 60);
  assert.equal(page1.remaining, 86);
  assert.equal(page1.hasMore, true);
  const page3 = paginateCatalogItems(allScope, 180);
  assert.equal(page3.shown, 146);
  assert.equal(page3.hasMore, false);

  // 5. Verify new UI hooks in index.html and controller-pad.mjs staging in build-starter.sh
  const html = fs.readFileSync(indexHtmlPath, "utf8");
  for (const id of [
    "vm-controller-pad",
    "btn-step-instr",
    "btn-toggle-controller",
    "catalog-scope-bar",
    "btn-load-more-catalog",
  ]) {
    assert.ok(html.includes(`id="${id}"`), `expected id="${id}" in system/index.html`);
  }
  const buildSh = fs.readFileSync(path.resolve(here, "../../build-starter.sh"), "utf8");
  assert.ok(buildSh.includes("controller-pad.mjs"), "build-starter.sh must stage controller-pad.mjs");
});

test("R6 M1 iter2 security & robustness regressions: raw .., %252e%252e, %5c, query/fragment/port smuggling, NaN writeMemory, and dbg.flags.paused stepSingleFrame (oracle: M1 Challenger 1 & 2 iter1 defects)", async () => {
  const sha = "0123456789abcdef0123456789abcdef01234567";
  const maliciousUrls = [
    // C1-D1: raw .. before new URL() normalization
    `https://github.com/org/repo/blob/${sha}/sub/../foo.rom`,
    `https://raw.githubusercontent.com/org/repo/${sha}/a/b/../../foo.rom`,
    `https://github.com/org/repo/blob/${sha}/sub\\..\\foo.rom`,
    // C1-D2: double-encoded traversal and encoded backslash
    `https://github.com/org/repo/blob/${sha}/%252e%252e/foo.rom`,
    `https://github.com/org/repo/blob/${sha}/a%5cb.rom`,
    `https://raw.githubusercontent.com/org/repo/${sha}/%252e%252e/foo.rom`,
    `https://raw.githubusercontent.com/org/repo/${sha}/a%5cb.rom`,
    // C1-D3: query smuggling, fragment smuggling, custom port
    `https://github.com/org/repo/blob/${sha}/foo.rom?token=evil`,
    `https://github.com/org/repo/blob/${sha}/foo.rom#evil`,
    `https://github.com:8443/org/repo/blob/${sha}/foo.rom`,
    `https://raw.githubusercontent.com/org/repo/${sha}/foo.rom?token=evil`,
    `https://raw.githubusercontent.com/org/repo/${sha}/foo.rom#evil`,
    `https://raw.githubusercontent.com:8443/org/repo/${sha}/foo.rom`,
  ];

  for (const url of maliciousUrls) {
    assert.equal(deriveCommitPinnedRawUrl(url), null, `system.mjs must reject ${url}`);
  }

  // Verify 100% of real vendored-cartridges.json entries still pass deriveCommitPinnedRawUrl
  const vendoredJson = JSON.parse(
    fs.readFileSync(path.resolve(here, "../../src/vendored-cartridges.json"), "utf8"),
  );
  const cartridges = Array.isArray(vendoredJson?.cartridges) ? vendoredJson.cartridges : vendoredJson;
  assert.ok(cartridges.length >= 1300, `expected >=1300 real cartridges, got ${cartridges.length}`);
  for (const entry of cartridges) {
    const resolved = resolveVendoredRawUrl(entry);
    assert.ok(
      resolved && resolved.startsWith("https://raw.githubusercontent.com/"),
      `expected valid commit-pinned rawUrl for ${entry.cartridgeId}, got ${resolved}`,
    );
  }

  // C1-D4: createRocAppAdapter.writeMemory rejects NaN / non-finite offset & byte
  const fakeMem = new Uint8Array(32);
  const mockWebWasmApp = {
    async instantiate() {
      return {
        model: 1,
        ex: { memory: { buffer: fakeMem.buffer } },
        abiVersion: () => 1,
        sendHostEvent: () => {},
        update: () => {},
        layout: () => JSON.stringify({ kind: "text", version: 1, lines: ["ok"] }),
        view: () => "ok",
        snapshot: () => "s",
        restore: () => {},
        reset: () => {},
      };
    },
  };
  const rocAdapter = createRocAppAdapter({
    appEntry: { appId: "demo", title: "Demo" },
    WebWasmAppClass: mockWebWasmApp,
  });
  await rocAdapter.load(new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]));
  assert.equal(rocAdapter.writeMemory(NaN, 0x11).ok, false);
  assert.equal(rocAdapter.writeMemory(Infinity, 0x11).ok, false);
  assert.equal(rocAdapter.writeMemory(-Infinity, 0x11).ok, false);
  assert.equal(rocAdapter.writeMemory(0, NaN).ok, false);
  assert.equal(rocAdapter.writeMemory(0, Infinity).ok, false);
  assert.equal(rocAdapter.writeMemory(0, 0x42).ok, true);
  assert.equal(rocAdapter.readMemory(0, 1)[0], 0x42);

  // C2 minor observation: stepSingleFrame detects dbg.flags.paused === true without redundant runFrame()
  let runFrameCalls = 0;
  let paused = true;
  const gbLikeAdapter = {
    getDebugState() {
      return { flags: { paused } };
    },
    resume() {
      paused = false;
    },
    pause() {
      paused = true;
    },
    runFrame() {
      runFrameCalls += 1;
      if (paused) return { ok: true, paused: true };
      return { ok: true, frame: runFrameCalls };
    },
  };
  const stepRes = stepSingleFrame(gbLikeAdapter);
  assert.equal(stepRes.ok, true);
  assert.equal(runFrameCalls, 1, "stepSingleFrame must not call runFrame() twice when dbg.flags.paused is true");
  assert.equal(paused, true, "adapter must remain paused after stepSingleFrame");
});

test("R7 G4: /try/system/index.html has no inline <style> blocks and system.css defines all moved UI/debugger selectors (oracle: CSP style-src 'self')", () => {
  const indexHtml = fs.readFileSync(indexHtmlPath, "utf8");
  const systemCssPath = path.resolve(here, "../../system/system.css");
  const systemCss = fs.readFileSync(systemCssPath, "utf8");

  assert.equal(
    /<style[\s>]/i.test(indexHtml),
    false,
    "system/index.html must not contain any inline <style> blocks blocked by CSP style-src 'self'",
  );

  const requiredSelectors = [
    ".sr-only",
    ".active-app-banner",
    ".cartridge-dropzone",
    ".cartridge-list",
    ".debugger-drawer",
    ".dbg-hex-view",
    ".notice-pref-row",
  ];
  for (const sel of requiredSelectors) {
    assert.ok(
      systemCss.includes(sel),
      `system/system.css must define selector ${sel} moved from index.html`,
    );
  }
});

test("R7 G2B: maybeShowFirstLoadNotice derives third-party cartridge copyright and passes licenseUrl (oracle: Area 2 attribution)", async () => {
  const calls = [];
  const mockNoticeModule = {
    isFirstLoadNoticeHidden: () => false,
    showWebNoticeToast: (opts) => {
      calls.push(opts);
    },
  };

  // Explicit copyright & licenseUrl on third-party cartridge
  const res1 = await maybeShowFirstLoadNotice({
    container: {},
    sys: { displayName: "NES", license: { spdx: "MIT", upstreamUrl: "https://example.com/sys" } },
    cartEntry: {
      title: "Homebrew Hero",
      spdx: "BSD-3-Clause",
      author: "Jane Homebrew",
      copyright: "Copyright 2026 Jane Homebrew",
      licenseUrl: "https://github.com/example/hero/blob/0123456789abcdef0123456789abcdef01234567/LICENSE",
      upstreamUrl: "https://github.com/example/hero",
      vendorUrl: "https://github.com/developing-today-vendored/hero",
    },
    loadNoticeModule: async () => mockNoticeModule,
  });
  assert.equal(res1.shown, true);
  assert.equal(calls[0].copyright, "Copyright 2026 Jane Homebrew");
  assert.equal(
    calls[0].licenseUrl,
    "https://github.com/example/hero/blob/0123456789abcdef0123456789abcdef01234567/LICENSE",
  );

  // Author-only third-party cartridge derives copyright from author instead of hardcoding developing.today
  const res2 = await maybeShowFirstLoadNotice({
    container: {},
    sys: { displayName: "CHIP-8", license: { spdx: "CC0-1.0" } },
    cartEntry: {
      title: "Octojam Demo",
      spdx: "CC0-1.0",
      author: "John Earnest",
    },
    loadNoticeModule: async () => mockNoticeModule,
  });
  assert.equal(res2.shown, true);
  assert.equal(calls[1].copyright, "Copyright John Earnest");
  assert.equal(calls[1].licenseUrl, null);

  // First-party fallback when cartEntry has neither copyright nor author
  const res3 = await maybeShowFirstLoadNotice({
    container: {},
    sys: { displayName: "WASM-4" },
    cartEntry: null,
    loadNoticeModule: async () => mockNoticeModule,
  });
  assert.equal(res3.shown, true);
  assert.equal(calls[2].copyright, "Copyright developing.today LLC & contributors to the project.");
});

test("R8 M5 F11: resolveVmTelemetryEnabled defaults true on zero-impact VMs, false on uxn/others, and honors explicit opt-in/opt-out (oracle: Finding #11 safe enableTelemetry policy)", () => {
  const zeroImpactSystems = [
    "wasm4",
    "microw8",
    "pico8",
    "tic80",
    "liko12",
    "pyxel",
    "lowres-nx",
    "makecode-arcade",
  ];
  for (const sysId of zeroImpactSystems) {
    assert.equal(
      resolveVmTelemetryEnabled({ systemId: sysId }, null, { checked: false, dataset: {} }),
      true,
      `zero-impact system ${sysId} must default enableTelemetry=true before user override`,
    );
    assert.equal(
      resolveVmTelemetryEnabled({ systemId: sysId }, null, { checked: false, dataset: { userModified: "1" } }),
      false,
      `explicit user uncheck must disable telemetry on ${sysId}`,
    );
    assert.equal(
      resolveVmTelemetryEnabled({ systemId: sysId }, { enableTelemetry: false }, null),
      false,
      `manifest enableTelemetry:false must disable telemetry on ${sysId}`,
    );
  }

  // Uxn stays opt-in by default so port 0xF0 is never intercepted silently.
  assert.equal(resolveVmTelemetryEnabled({ systemId: "uxn" }, null, { checked: false, dataset: {} }), false);
  assert.equal(resolveVmTelemetryEnabled({ systemId: "uxn" }, { enableTelemetry: true }, null), true);
  assert.equal(resolveVmTelemetryEnabled({ systemId: "uxn" }, null, { checked: true, dataset: {} }), true);
  assert.equal(
    resolveVmTelemetryEnabled({ systemId: "uxn" }, null, { checked: true, dataset: { userModified: "1" } }),
    true,
  );

  // Non-zero-impact retro consoles default false unless explicitly opted in.
  for (const sysId of ["nes", "gb", "gba", "zzt", "chip8"]) {
    assert.equal(resolveVmTelemetryEnabled({ systemId: sysId }, null, { checked: false, dataset: {} }), false);
    assert.equal(resolveVmTelemetryEnabled({ systemId: sysId }, { enableTelemetry: true }, null), true);
    assert.equal(resolveVmTelemetryEnabled({ systemId: sysId }, null, { checked: true, dataset: {} }), true);
  }
});

test("R8 M5 F8+F10: selectReplayRomUploadStrategy and parseSplitsMsInput enforce 4 MiB / 16 MiB boundaries and positive split parsing (oracle: Findings #8 & #10)", () => {
  const FOUR_MIB = 4 * 1024 * 1024;
  const SIXTEEN_MIB = 16 * 1024 * 1024;

  assert.equal(selectReplayRomUploadStrategy({ isVendored: true, romByteLength: 1024 }), "server_resolved");
  assert.equal(selectReplayRomUploadStrategy({ isVendored: true, romByteLength: 5_000_000 }), "server_resolved");
  assert.equal(selectReplayRomUploadStrategy({ isPublished: true, romByteLength: 1024 }), "inline_base64");
  assert.equal(selectReplayRomUploadStrategy({ isPublished: true, romByteLength: FOUR_MIB }), "inline_base64");
  assert.equal(selectReplayRomUploadStrategy({ isPublished: true, romByteLength: 5_000_000 }), "binary_put");
  assert.equal(selectReplayRomUploadStrategy({ isPublished: true, romByteLength: SIXTEEN_MIB }), "binary_put");
  assert.equal(selectReplayRomUploadStrategy({ isPublished: true, romByteLength: SIXTEEN_MIB + 1 }), "too_large");
  assert.equal(selectReplayRomUploadStrategy({ romByteLength: 0 }), "none");
  assert.equal(selectReplayRomUploadStrategy({ romByteLength: 1024 }), "inline_base64");
  assert.equal(selectReplayRomUploadStrategy({ romByteLength: FOUR_MIB }), "inline_base64");
  assert.equal(selectReplayRomUploadStrategy({ romByteLength: FOUR_MIB + 1 }), "binary_put");
  assert.equal(selectReplayRomUploadStrategy({ romByteLength: SIXTEEN_MIB }), "binary_put");
  assert.equal(selectReplayRomUploadStrategy({ romByteLength: SIXTEEN_MIB + 1 }), "too_large");

  assert.deepEqual(parseSplitsMsInput("13500, 14100, 13650"), [13500, 14100, 13650]);
  assert.deepEqual(parseSplitsMsInput("12000 11500.5"), [12000, 11500.5]);
  assert.deepEqual(parseSplitsMsInput("1000, -5, 0, abc, 2500"), [1000, 2500]);
  assert.equal(parseSplitsMsInput(""), undefined);
  assert.equal(parseSplitsMsInput("  , -1, NaN "), undefined);
});

test("R8 M5 F13: normalizers preserve commit-pinned licenseUrl/licenseFile and maybeShowFirstLoadNotice dismisses prior active handle (oracle: Finding #13 Part 3)", async () => {
  const sha = "e".repeat(40);
  const licUrl = `https://github.com/example/game/blob/${sha}/LICENSE`;
  const srcUrl = `https://github.com/example/game/tree/${sha}/src`;
  const venUrl = `https://github.com/developing-today-vendored/game/tree/${sha}/src`;

  const normVend = normalizeVendoredCartridgeEntry(
    {
      cartridgeId: "nes/test-cart",
      systemId: "nes",
      slug: "test-cart",
      title: "Test Cart",
      licenseFile: "LICENSE",
      licenseUrl: licUrl,
      upstreamUrl: srcUrl,
      vendorUrl: venUrl,
    },
    "nes",
  );
  assert.equal(normVend.licenseUrl, licUrl);
  assert.equal(normVend.licenseFile, "LICENSE");

  // Rejects unpinned branch URL for licenseUrl
  const normBad = normalizeVendoredCartridgeEntry(
    {
      cartridgeId: "nes/bad-lic",
      systemId: "nes",
      licenseUrl: "https://github.com/example/game/blob/main/LICENSE",
    },
    "nes",
  );
  assert.equal(normBad.licenseUrl, null);

  const pub = extractPublishedCartridgesFromStore(
    {
      listings: [
        {
          id: "cart-1",
          kind: "cartridge",
          systemId: "wasm4",
          slug: "demo",
          licenseUrl: licUrl,
          licenseFile: "LICENSE-MIT",
        },
      ],
    },
    "wasm4",
  );
  assert.equal(pub.length, 1);
  assert.equal(pub[0].licenseUrl, licUrl);
  assert.equal(pub[0].licenseFile, "LICENSE-MIT");

  const roc = normalizeRocAppEntry(
    { id: "rally", title: "Rally" },
    { licenseUrl: licUrl, sourceUrl: srcUrl, copyright: "Copyright Test" },
  );
  assert.equal(roc.licenseUrl, licUrl);
  assert.equal(roc.sourceUrl, srcUrl);
  assert.equal(roc.copyright, "Copyright Test");

  assert.equal(typeof triggerFirstLoadNoticeForCurrentLoad, "function");

  // Consecutive maybeShowFirstLoadNotice calls dismiss prior handle and pass vendorUrl/sourceUrl/licenseUrl
  const handles = [];
  const optsReceived = [];
  const mockMod = {
    isFirstLoadNoticeHidden: () => false,
    showWebNoticeToast(opts) {
      optsReceived.push(opts);
      const h = {
        dismissed: false,
        dismiss() {
          this.dismissed = true;
        },
      };
      handles.push(h);
      return h;
    },
  };
  const r1 = await maybeShowFirstLoadNotice({
    container: {},
    sys: { displayName: "WASM-4", license: { spdx: "ISC", vendorUrl: venUrl, upstreamUrl: srcUrl, licenseUrl: licUrl } },
    cartEntry: null,
    loadNoticeModule: async () => mockMod,
  });
  assert.deepEqual(r1, { shown: true, reason: null });
  assert.equal(handles[0].dismissed, false);
  assert.equal(optsReceived[0].vendorUrl, venUrl);
  assert.equal(optsReceived[0].sourceUrl, srcUrl);
  assert.equal(optsReceived[0].licenseUrl, licUrl);

  const r2 = await maybeShowFirstLoadNotice({
    container: {},
    sys: { displayName: "NES" },
    cartEntry: { title: "Game 2", spdx: "MIT", sourceUrl: srcUrl, licenseUrl: licUrl },
    loadNoticeModule: async () => mockMod,
  });
  assert.deepEqual(r2, { shown: true, reason: null });
  assert.equal(handles[0].dismissed, true, "prior active toast handle must be dismissed before mounting replacement");
  assert.equal(handles[1].dismissed, false);
  assert.equal(optsReceived[1].sourceUrl, srcUrl);
});



