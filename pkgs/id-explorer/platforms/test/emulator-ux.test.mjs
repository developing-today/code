import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  FIRST_LOAD_NOTICE_STORAGE_KEY,
  buildLocalCartridgeEntry,
  extractLaunchQueryParams,
  extractPublishedCartridgesFromStore,
  fetchCartridgeBytes,
  loadLocalCartridgeWithAdapter,
  maybeShowFirstLoadNotice,
  mergeAndFilterCartridges,
  resolveSaveLookupIdentity,
  sanitizeLocalFilenameToSlug,
  syncFirstLoadNoticePreference,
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
