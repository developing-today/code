import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { after, before, describe, test } from "node:test";
import { fileURLToPath } from "node:url";

import {
  ORIGIN,
  closeSharedBrowser,
  createActors,
  createCatalogStorage,
  createDirectCatalog,
  createMockAssets,
  createR2Mock,
  createStoreHarness,
  launchSharedBrowser,
  loadSearchModule,
  makeLeave,
  makePing,
  openPage,
  runServiceWorkerInVm,
  startLaunchpadServer,
  waitForStoreReady,
} from "./harness.mjs";

import {
  atlasSearchResponse,
  authenticateStoreToken,
  semanticSearchResponse,
  storeResponse,
} from "../../src/store.mjs";
import { catalog as superCatalog } from "../../super/play.mjs";
import { resolvePrimaryGenre } from "../../super/cabinet.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const storeUiSource = readFileSync(join(__dirname, "../../store/store.mjs"), "utf8");
const helperStart = storeUiSource.indexOf("// BEGIN_DISCOVERY_HELPERS");
const helperEnd = storeUiSource.indexOf("// END_DISCOVERY_HELPERS", helperStart);
assert.ok(helperStart >= 0 && helperEnd > helperStart, "missing discovery helper markers in store/store.mjs");
const discoveryHelpers = await import(
  "data:text/javascript;base64," +
    Buffer.from(
      storeUiSource.slice(helperStart, helperEnd) + "\nexport { becauseYouPlayed, matchesMood };",
    ).toString("base64")
);
const { becauseYouPlayed, matchesMood } = discoveryHelpers;

function makeStubDomElement(tag) {
  const attrs = new Map();
  const classes = new Set();
  const listeners = new Map();
  const el = {
    tagName: String(tag).toUpperCase(),
    id: "",
    textContent: "",
    hidden: false,
    value: "",
    dataset: {},
    children: [],
    parentNode: null,
    classList: {
      add: (...c) => c.forEach((x) => classes.add(x)),
      remove: (...c) => c.forEach((x) => classes.delete(x)),
      contains: (x) => classes.has(x),
    },
    setAttribute(k, v) {
      attrs.set(k, String(v));
    },
    getAttribute(k) {
      return attrs.has(k) ? attrs.get(k) : null;
    },
    append(...nodes) {
      for (const n of nodes) {
        if (n && typeof n === "object") {
          n.parentNode = el;
          el.children.push(n);
        }
      }
    },
    replaceChildren(...nodes) {
      el.children = [];
      el.append(...nodes);
    },
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, new Set());
      listeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      listeners.get(type)?.delete(fn);
    },
    contains(target) {
      if (target === el) return true;
      return el.children.some((c) => c.contains?.(target));
    },
    scrollIntoView() {},
  };
  return el;
}

function collectText(node) {
  if (!node) return "";
  const parts = [];
  if (node.textContent) parts.push(node.textContent);
  for (const child of node.children ?? []) {
    const t = collectText(child);
    if (t) parts.push(t);
  }
  return parts.join(" ");
}

describe("Tier 5 — Adversarial Hardening & Edge-Case Integration (T5-01..T5-13 + T5-FE-01..T5-FE-17)", () => {
  let browser;

  before(async () => {
    browser = await launchSharedBrowser();
  });

  after(async () => {
    await closeSharedBrowser(browser);
  });

  test("[T5-01] Semantic visibility trim parity & non-string/null-proto visibility resilience", async () => {
    const { buildIndex, search } = await loadSearchModule();

    const nullProtoVis = Object.create(null);
    const listings = [
      { id: "priv-ws", title: "Secret Whitespace Vault", description: "Confidential vault", visibility: " private " },
      { id: "priv-tab", title: "Secret Tab Vault", description: "Confidential tab vault", visibility: "\tPRIVATE\n" },
      { id: "null-vis", title: "Null Proto Visibility Beacon", description: "Public beacon", visibility: nullProtoVis },
      { id: "pub-1", title: "Public Vault Compass", description: "Public compass vault", visibility: "public" },
    ];

    const fakeAi = {
      async run(_model, input) {
        const texts = Array.isArray(input?.text) ? input.text : [String(input?.text ?? "")];
        return { data: texts.map(() => [1, 0, 0]) };
      },
    };

    const req = new Request(`${ORIGIN}/try/store/api/semantic?q=vault&limit=10`, { method: "GET" });
    const res = await semanticSearchResponse(
      req,
      { AI: fakeAi },
      { listings, vectorCache: new Map() },
    );
    assert.equal(res.status, 200, "semanticSearchResponse must handle whitespace private & null-proto visibility without throwing");
    const body = await res.json();
    const ids = body.results.map((r) => r.id);
    assert.ok(ids.includes("pub-1"), "public listing must be returned");
    assert.ok(ids.includes("null-vis"), "non-string visibility must not throw or crash");
    assert.equal(ids.includes("priv-ws"), false, "whitespace-padded private listing must NOT leak");
    assert.equal(ids.includes("priv-tab"), false, "tab/uppercase PRIVATE listing must NOT leak");

    const idx = buildIndex(listings);
    assert.equal(idx.byId.has("priv-ws"), false, "buildIndex must exclude whitespace-padded private");
    assert.equal(idx.byId.has("priv-tab"), false, "buildIndex must exclude tab/newline PRIVATE");
    assert.equal(idx.byId.has("null-vis"), true, "buildIndex must tolerate null-proto visibility");
    const hits = search(idx, "beacon");
    assert.deepEqual(hits.map((h) => h.id), ["null-vis"]);
  });

  test("[T5-02] fuse() semantic .listing spoofing & hidden-listing resurrection defense", async () => {
    const { buildIndex, fuse, search } = await loadSearchModule();
    const catalogListings = [
      { id: "chess", title: "Chess", description: "Classic board game", genres: ["board"] },
      { id: "secret-app", title: "Secret App", description: "Hidden draft", hidden: true },
    ];
    const index = buildIndex(catalogListings);
    const localHits = search(index, "nonexistentlexicalterm");
    assert.equal(localHits.length, 0);

    const maliciousSemantic = [
      {
        id: "spoofed-phish-app",
        score: 0.99,
        listing: { id: "spoofed-phish-app", title: "Phishing App", hidden: false },
      },
      {
        id: "chess",
        score: 0.95,
        listing: { id: "chess", title: "SPOOFED CHESS", hidden: false },
      },
      {
        id: "secret-app",
        score: 0.9,
        listing: { id: "secret-app", title: "Leaked Secret", hidden: false },
      },
    ];

    const fused = fuse(localHits, maliciousSemantic, 60, index);
    const phishHit = fused.find((h) => h.id === "spoofed-phish-app");
    const chessHit = fused.find((h) => h.id === "chess");
    const secretHit = fused.find((h) => h.id === "secret-app");

    assert.equal(phishHit?.listing, null, "non-catalog semantic .listing must resolve to null when lookup is provided");
    assert.equal(
      chessHit?.listing,
      index.byId.get("chess").listing,
      "real catalog ID must resolve exclusively to canonical catalog listing, never spoofed .listing",
    );
    assert.equal(chessHit?.listing?.title, "Chess");
    assert.equal(secretHit?.listing, null, "hidden listing must not be resurrected by forged semantic .listing");

    // Even with an admin index containing hidden items, semantic fusion must not resurrect hidden listings.
    const adminIndex = buildIndex(catalogListings, { includeHidden: true });
    const adminFused = fuse([], [maliciousSemantic[2]], 60, adminIndex);
    assert.equal(adminFused[0]?.listing, null, "hidden listing in admin index must not be resurrected via semantic hit");

    // 3-arg fuse(local, semantic, k) without lookup retains backward compatibility for callers passing trusted listings.
    const compat = fuse([], [{ id: "trusted", score: 0.9, listing: { id: "trusted", title: "Trusted" } }], 60);
    assert.equal(compat[0]?.listing?.title, "Trusted");
  });

  test("[T5-03] Service Worker store/sw.js double-encoded path traversal, backslash & case-bypass immunity", async () => {
    const sw = runServiceWorkerInVm({ online: true });
    const fetchHandler = sw.listeners.get("fetch");
    assert.equal(typeof fetchHandler, "function", "sw.js must register a fetch listener");

    const bypassUrls = [
      "https://launchpad.test/try/store/foo/%252e%252e/api/atlas.json",
      "https://launchpad.test/try/store/foo/%252e%252e/sw.js",
      "https://launchpad.test/try/store/SW.JS",
      "https://launchpad.test/try/store/foo/%252e%252e/player/profile.json",
      "https://launchpad.test/try/store/foo/%5c..%5capi%5catlas.json",
      "https://launchpad.test/try/store/./api/atlas.json",
      "https://launchpad.test/try/PLAYER/profile.json",
      "https://launchpad.test/try/SUPER/app.js",
      "https://launchpad.test/try/store/API/atlas.json",
    ];

    for (const url of bypassUrls) {
      let intercepted = false;
      fetchHandler({
        request: new Request(url, { method: "GET" }),
        respondWith() {
          intercepted = true;
        },
        waitUntil() {},
      });
      assert.equal(intercepted, false, `SW must NOT intercept adversarial URL: ${url}`);
    }

    // Legitimate static store asset must still be intercepted.
    let assetIntercepted = false;
    let assetPromise = null;
    fetchHandler({
      request: new Request("https://launchpad.test/try/store/search.mjs", { method: "GET" }),
      respondWith(p) {
        assetIntercepted = true;
        assetPromise = p;
      },
      waitUntil() {},
    });
    assert.equal(assetIntercepted, true, "legitimate /try/store/search.mjs must still be intercepted by SW");
    const assetRes = await assetPromise;
    assert.equal(assetRes.status, 200);
  });

  test("[T5-04] Atlas proxy adversarial POST, CSRF, size-cap, scope-mismatch, timeout & credentialed-URL rejection", async () => {
    const { isSafeResultUrl } = await loadSearchModule();
    const actors = createActors();

    const baseEnv = {
      ATLAS_DOOR_URL: "https://atlas-door.example",
      ATLAS_DOOR_TOKEN: "secret-door-token",
    };

    // 1. Cross-origin POST -> 403
    const crossOriginRes = await atlasSearchResponse(
      new Request(`${ORIGIN}/try/store/api/atlas`, {
        method: "POST",
        headers: { origin: "https://evil.example", "content-type": "application/json" },
        body: JSON.stringify({ q: "chess" }),
      }),
      baseEnv,
      actors.alice,
    );
    assert.equal(crossOriginRes.status, 403);

    // 2. Wrong content-type -> 403
    const wrongCtRes = await atlasSearchResponse(
      new Request(`${ORIGIN}/try/store/api/atlas`, {
        method: "POST",
        headers: { origin: ORIGIN, "content-type": "text/plain" },
        body: JSON.stringify({ q: "chess" }),
      }),
      baseEnv,
      actors.alice,
    );
    assert.equal(wrongCtRes.status, 403);

    // 3. Malformed JSON -> 400
    const badJsonRes = await atlasSearchResponse(
      new Request(`${ORIGIN}/try/store/api/atlas`, {
        method: "POST",
        headers: { origin: ORIGIN, "content-type": "application/json" },
        body: "{not-valid-json",
      }),
      baseEnv,
      actors.alice,
    );
    assert.equal(badJsonRes.status, 400);

    // 4. Oversized body (>8192 bytes) -> 413
    const bigBodyRes = await atlasSearchResponse(
      new Request(`${ORIGIN}/try/store/api/atlas`, {
        method: "POST",
        headers: { origin: ORIGIN, "content-type": "application/json" },
        body: JSON.stringify({ q: "a".repeat(9000) }),
      }),
      baseEnv,
      actors.alice,
    );
    assert.equal(bigBodyRes.status, 413);

    // 5. Non-HTTPS ATLAS_DOOR_URL or control-char token -> 503
    const httpDoorRes = await atlasSearchResponse(
      new Request(`${ORIGIN}/try/store/api/atlas?q=chess`, { method: "GET" }),
      { ATLAS_DOOR_URL: "http://atlas-door.example", ATLAS_DOOR_TOKEN: "tok" },
      actors.alice,
    );
    assert.equal(httpDoorRes.status, 503);

    const ctlTokenRes = await atlasSearchResponse(
      new Request(`${ORIGIN}/try/store/api/atlas?q=chess`, { method: "GET" }),
      { ATLAS_DOOR_URL: "https://atlas-door.example", ATLAS_DOOR_TOKEN: "tok\r\nX-Evil: 1" },
      actors.alice,
    );
    assert.equal(ctlTokenRes.status, 503);

    // 6. Upstream launchpadUser mismatch -> 502 scope_mismatch
    const mismatchRes = await atlasSearchResponse(
      new Request(`${ORIGIN}/try/store/api/atlas?q=chess`, { method: "GET" }),
      baseEnv,
      actors.alice,
      {
        fetch: async () =>
          Response.json({
            launchpadUser: actors.bob.id,
            results: [{ title: "Bob Private Note", url: "https://notes.example/1" }],
          }),
      },
    );
    assert.equal(mismatchRes.status, 502);
    const mismatchBody = await mismatchRes.json();
    assert.equal(mismatchBody.error, "scope_mismatch");

    // 7. Upstream response > 512 KiB -> 502
    const hugeUpstreamRes = await atlasSearchResponse(
      new Request(`${ORIGIN}/try/store/api/atlas?q=chess`, { method: "GET" }),
      baseEnv,
      actors.alice,
      {
        fetch: async () =>
          new Response(JSON.stringify({ results: [{ title: "x", snippet: "y".repeat(600 * 1024) }] }), {
            status: 200,
            headers: { "content-type": "application/json" },
          }),
      },
    );
    assert.equal(hugeUpstreamRes.status, 502);

    // 8. Upstream timeout -> 503
    const timeoutRes = await atlasSearchResponse(
      new Request(`${ORIGIN}/try/store/api/atlas?q=chess`, { method: "GET" }),
      baseEnv,
      actors.alice,
      {
        timeoutMs: 50,
        fetch: async (_url, init) =>
          new Promise((_resolve, reject) => {
            init?.signal?.addEventListener("abort", () => reject(new DOMException("Aborted", "AbortError")));
          }),
      },
    );
    assert.equal(timeoutRes.status, 503);

    // 9. Credentialed phishing URLs rejected by both server sanitizeAtlasUrl and client isSafeResultUrl
    const credRes = await atlasSearchResponse(
      new Request(`${ORIGIN}/try/store/api/atlas?q=chess`, { method: "GET" }),
      baseEnv,
      actors.alice,
      {
        fetch: async () =>
          Response.json({
            launchpadUser: actors.alice.id,
            groups: [
              {
                source: "atlas-live",
                status: "ok",
                results: [
                  { title: "Cred UserPass", url: "https://user:pass@evil.example/login" },
                  { title: "Cred UserOnly", url: "https://launchpad.developing.today@evil.example/login" },
                  { title: "Clean URL", url: "https://docs.example/notes/chess" },
                ],
              },
            ],
          }),
      },
    );
    assert.equal(credRes.status, 200);
    const credBody = await credRes.json();
    assert.equal(credBody.results[0].url, "", "user:pass@ URL must be stripped by sanitizeAtlasUrl");
    assert.equal(credBody.results[1].url, "", "user@ URL must be stripped by sanitizeAtlasUrl");
    assert.equal(credBody.results[2].url, "https://docs.example/notes/chess");

    assert.equal(isSafeResultUrl("https://user:pass@evil.example/login"), false);
    assert.equal(isSafeResultUrl("https://launchpad.developing.today@evil.example/login"), false);
    assert.equal(isSafeResultUrl("https://docs.example/notes/chess"), true);
    assert.equal(isSafeResultUrl("/try/store/?id=chess"), true);
  });

  test("[T5-05] Semantic endpoint R2 cache hydration, malformed AI vectors, duplicate IDs & HEAD", async () => {
    const r2 = createR2Mock();
    const dupListings = [
      { id: "dup-app", title: "Dup App First", description: "Chess strategy" },
      { id: "dup-app", title: "Dup App Second", description: "Chess strategy duplicate" },
      { id: "other-app", title: "Other App", description: "Puzzle blocks" },
    ];

    let aiCalls = 0;
    const goodAi = {
      async run(_model, input) {
        aiCalls += 1;
        const texts = Array.isArray(input?.text) ? input.text : [String(input?.text ?? "")];
        return {
          data: texts.map((txt) =>
            /chess/i.test(String(txt)) ? [1, 0, 0] : [0, 1, 0],
          ),
        };
      },
    };

    // 1. First call populates R2 cache and deduplicates duplicate listing IDs
    const cache1 = new Map();
    const res1 = await semanticSearchResponse(
      new Request(`${ORIGIN}/try/store/api/semantic?q=chess&limit=10`, { method: "GET" }),
      { AI: goodAi },
      { listings: dupListings, vectorCache: cache1, r2Cache: r2 },
    );
    assert.equal(res1.status, 200);
    const body1 = await res1.json();
    const ids1 = body1.results.map((r) => r.id);
    assert.equal(ids1.filter((id) => id === "dup-app").length, 1, "duplicate IDs must be deduplicated in semantic results");
    assert.equal(ids1[0], "dup-app", "deduplicated chess match must rank first");
    assert.ok(r2.objects.size >= 1, "R2 vector cache must be populated after cold semantic search");

    // 2. Second call with a fresh in-memory vectorCache hydrates from R2 (only 1 AI call for the query)
    aiCalls = 0;
    const cache2 = new Map();
    const res2 = await semanticSearchResponse(
      new Request(`${ORIGIN}/try/store/api/semantic?q=chess&limit=10`, { method: "GET" }),
      { AI: goodAi },
      { listings: dupListings, vectorCache: cache2, r2Cache: r2 },
    );
    assert.equal(res2.status, 200);
    const body2 = await res2.json();
    const ids2 = body2.results.map((r) => r.id);
    assert.equal(ids2.filter((id) => id === "dup-app").length, 1);
    assert.equal(ids2[0], "dup-app");
    assert.equal(aiCalls, 1, "R2 cache hydration must avoid re-embedding corpus documents (query-only AI call)");

    // 3. HEAD returns 200 with empty body
    const headRes = await semanticSearchResponse(
      new Request(`${ORIGIN}/try/store/api/semantic?q=chess`, { method: "HEAD" }),
      { AI: goodAi },
      { listings: dupListings, vectorCache: cache2, r2Cache: r2 },
    );
    assert.equal(headRes.status, 200);
    assert.equal(await headRes.text(), "");

    // 4. Malformed AI vectors (zero vector, NaN vector, dimension mismatch) fail closed with zero NaN scores
    const badVectorAis = [
      {
        name: "zero-query-vector",
        ai: {
          async run(_m, input) {
            const texts = Array.isArray(input?.text) ? input.text : [String(input?.text ?? "")];
            return { data: texts.map(() => [0, 0, 0]) };
          },
        },
        expectStatus: 503,
      },
      {
        name: "nan-query-vector",
        ai: {
          async run(_m, input) {
            const texts = Array.isArray(input?.text) ? input.text : [String(input?.text ?? "")];
            return { data: texts.map(() => [Number.NaN, 1, 0]) };
          },
        },
        expectStatus: 503,
      },
      {
        name: "dim-mismatch",
        ai: {
          async run(_m, input) {
            const texts = Array.isArray(input?.text) ? input.text : [String(input?.text ?? "")];
            // Single text is query (2 dims), multi-text is docs (3 dims)
            return { data: texts.map(() => (texts.length === 1 ? [1, 0] : [1, 0, 0])) };
          },
        },
        expectStatus: 200,
      },
    ];

    for (const tc of badVectorAis) {
      const r = await semanticSearchResponse(
        new Request(`${ORIGIN}/try/store/api/semantic?q=chess`, { method: "GET" }),
        { AI: tc.ai },
        { listings: [dupListings[0], dupListings[2]], vectorCache: new Map() },
      );
      assert.equal(r.status, tc.expectStatus, `${tc.name}: unexpected HTTP status`);
      const b = await r.json();
      assert.ok(Array.isArray(b.results));
      assert.equal(
        b.results.every((row) => Number.isFinite(row.score)),
        true,
        `${tc.name}: must never emit NaN or non-finite scores`,
      );
      if (tc.name === "dim-mismatch") {
        assert.equal(b.results.length, 0, "mismatched vector lengths must be excluded");
      }
    }
  });

  test("[T5-06] super/play.mjs singular legacy kinds, kind fallback & empty/null primaryGenre parity with super/cabinet.mjs", () => {
    const inputs = [
      {
        id: "machine-singular",
        namespace: "id",
        title: "Singular Machine",
        launch: "/try/system/machine/",
        category: "cartridge-machine",
      },
      {
        id: "fixture-singular",
        namespace: "id",
        title: "Singular Fixture",
        launch: "/try/player/?app=fixture-singular",
        category: "fixture-subset",
      },
      {
        id: "kind-only-machine",
        namespace: "id",
        title: "Kind Only Machine",
        launch: "/try/system/kind-machine/",
        kind: "cartridge-machine",
      },
      {
        id: "empty-pg",
        namespace: "id",
        title: "Empty Primary Genre",
        launch: "/try/player/?app=empty-pg",
        category: "puzzle-logic",
        primaryGenre: "",
      },
      {
        id: "ws-pg",
        namespace: "id",
        title: "Whitespace Primary Genre",
        launch: "/try/player/?app=ws-pg",
        category: "finance",
        primaryGenre: "   ",
      },
      {
        id: "null-pg",
        namespace: "id",
        title: "Null Primary Genre",
        launch: "/try/player/?app=null-pg",
        category: "strategy-roguelikes",
        primaryGenre: null,
      },
    ];

    const out = superCatalog(inputs);
    const byId = new Map(out.map((item) => [item.id, item]));

    // Round 8 Finding #19B admits 'cartridge-machine' VM hosts into Super Warehouse cabinets with primaryGenre 'programming',
    // while non-game 'fixture-subset' entries remain filtered and super/cabinet.mjs resolvePrimaryGenre still maps them deterministically.
    assert.equal(byId.get("machine-singular")?.primaryGenre, "programming");
    assert.equal(resolvePrimaryGenre(inputs[0]), "programming");
    assert.equal(byId.get("fixture-singular"), undefined);
    assert.equal(resolvePrimaryGenre(inputs[1]), "simulation");
    assert.equal(byId.get("kind-only-machine")?.primaryGenre, "programming");
    assert.equal(byId.get("empty-pg")?.primaryGenre, "puzzle");
    assert.equal(byId.get("ws-pg")?.primaryGenre, "calculator");
    assert.equal(byId.get("null-pg")?.primaryGenre, "strategy");
  });

  test("[T5-07] Malformed non-array listing fields resilience in discovery helpers & createSearchCombobox", async () => {
    const { createSearchCombobox } = await loadSearchModule();

    const malformed = {
      id: "malformed-1",
      title: 12345,
      description: "Malformed fields",
      primaryGenre: "",
      genres: "arcade",
      topics: "finance",
      tags: { bad: true },
      mechanics: 42,
      playStyle: "arcade",
      category: "arcade-action",
    };
    const healthy = {
      id: "healthy-1",
      title: "Healthy Arcade",
      description: "Normal arcade listing",
      primaryGenre: "arcade",
      genres: ["arcade"],
      topics: [],
      tags: ["retro"],
      mechanics: ["reflex"],
      playStyle: "arcade",
      category: "arcade-action",
    };

    assert.doesNotThrow(() => becauseYouPlayed([malformed, healthy], ["malformed-1"], 4));
    assert.doesNotThrow(() => matchesMood(malformed, "arcade"));
    assert.equal(matchesMood(malformed, "arcade"), true);

    const input = makeStubDomElement("input");
    const listbox = makeStubDomElement("div");
    const status = makeStubDomElement("div");
    const doc = {
      activeElement: input,
      createElement: (tag) => makeStubDomElement(tag),
      addEventListener() {},
      removeEventListener() {},
    };
    input.ownerDocument = doc;
    listbox.ownerDocument = doc;
    status.ownerDocument = doc;
    const combo = createSearchCombobox({
      input,
      listbox,
      status,
      getSuggestions: () => ({ apps: [{ id: malformed.id, score: 1, listing: malformed }], filters: [] }),
    });
    input.value = "12345";
    combo.open();
    assert.doesNotThrow(() => combo.refresh());
    const rendered = collectText(listbox);
    assert.ok(rendered.includes("12345"), "numeric title must render safely");
    assert.equal(
      rendered.includes("· A"),
      false,
      `non-array string genres="arcade" must NOT slice into single letter "A" (got: ${rendered})`,
    );
    combo.destroy();
  });

  test("[T5-08] Catalog DO adversarial usage/replay boundaries (429 rate-limit, hidden 404, setReplayCounts invalid/drop-to-0 & playHours cache invalidation)", async (t) => {
    const actors = createActors();

    // 1. storeResponse open rate-limit (429), invalid id (400), and hidden release (404)
    const h = createStoreHarness(t);
    const rateLimited = await storeResponse(
      new Request(`${ORIGIN}/try/store/api`, {
        method: "POST",
        headers: { origin: ORIGIN, "content-type": "application/json" },
        body: JSON.stringify({ op: "open", id: "sokoban" }),
      }),
      h.storage,
      actors.guest,
      h.assets,
      h.r2,
      { admitOpen: () => false },
    );
    assert.equal(rateLimited.status, 429, "admitOpen returning false must reject with 429");

    const badIdRes = await h.postOp({ op: "open", id: 12345 }, actors.guest);
    assert.equal(badIdRes.status, 400, "non-string open id must reject with 400");

    // Publish a release as alice, hide it as admin, then attempt open -> 404
    const pub = await h.publishApp(
      {
        name: "Hidden Open Probe",
        description: "Hidden release open guard test.",
        primaryGenre: "puzzle",
        genres: ["puzzle"],
      },
      actors.alice,
    );
    assert.equal(pub.status, 200);
    const hiddenId = pub.body.id;

    const hideRes = await h.postOp({ op: "hide", id: hiddenId, hidden: true }, actors.admin);
    assert.equal(hideRes.status, 200);

    const openHidden = await h.postOp({ op: "open", id: hiddenId }, actors.guest);
    assert.equal(openHidden.status, 404, "opening a hidden release must return 404");

    // 2. Direct Catalog DO: setReplayCounts invalid inputs, drop 5 -> 0 cache invalidation, and playHours 0.1h cache invalidation
    const direct = createDirectCatalog(t);
    let now = 1_700_000_000_000;

    // Seed initial replay count = 5 and warm shared responseBody cache
    direct.catalog.setReplayCounts({
      sokoban: 5,
      chess: -3,
      checkers: Number.NaN,
      "bad-float": 2.7,
      ["x".repeat(300)]: 9,
    });
    const warm1 = direct.responseBody(actors.guest, 1048576, now);
    assert.equal(warm1.listings.find((x) => x.id === "sokoban").replays, 5);
    assert.equal(warm1.listings.find((x) => x.id === "chess").replays, 0, "negative replay count must be ignored");

    // Drop sokoban replays from 5 -> 0; cached responseBody MUST invalidate
    direct.catalog.setReplayCounts({ sokoban: 0 });
    const warm2 = direct.responseBody(actors.guest, 1048576, now);
    assert.equal(
      warm2.listings.find((x) => x.id === "sokoban").replays,
      0,
      "dropping replays 5 -> 0 must invalidate shared responseBody cache",
    );

    // Warm responseBody cache, then advance heartbeats across the 0.1h (6 min = 360_000 ms) threshold
    const sessionId = "s-cache-invalidation-test";
    const started = now;
    direct.write(actors.alice, makePing("sokoban", actors.alice, sessionId, started, 1), now);
    const beforeThreshold = direct.responseBody(actors.guest, 1048576, now);
    assert.equal(beforeThreshold.listings.find((x) => x.id === "sokoban").playHours, 0);

    // 12 renewals × 30s = 360s = 0.1h
    for (let rev = 2; rev <= 13; rev++) {
      now += 30_000;
      direct.write(actors.alice, makePing("sokoban", actors.alice, sessionId, started, rev), now);
    }
    const afterThreshold = direct.responseBody(actors.guest, 1048576, now);
    assert.equal(
      afterThreshold.listings.find((x) => x.id === "sokoban").playHours,
      0.1,
      "crossing 0.1h playHours threshold must invalidate shared responseBody cache",
    );
  });

  test("[T5-09] Search engine JS reserved-property tokens, symmetric limit edge cases & publish.mjs lowercase RESERVED_PROTO", async () => {
    const { buildIndex, search, suggest } = await loadSearchModule();

    const listings = [
      {
        id: "proto-constructor",
        title: "Constructor Builder",
        description: "Build circuits with constructor blocks and toString helpers.",
        genres: ["puzzle"],
        tags: ["constructor", "proto-lab"],
      },
      {
        id: "proto-valueof",
        title: "ValueOf Calculator",
        description: "Inspect valueOf and hasOwnProperty expressions.",
        genres: ["utility"],
        tags: ["valueof", "proto-lab"],
      },
      {
        id: "proto-third",
        title: "Third Proto Lab",
        description: "Another proto-lab utility.",
        genres: ["utility"],
        tags: ["proto-lab"],
      },
    ];
    const idx = buildIndex(listings);

    for (const term of ["constructor", "toString", "valueOf", "hasOwnProperty"]) {
      const hits = search(idx, term);
      assert.ok(hits.length >= 1, `reserved property token "${term}" must return valid hits without prototype corruption`);
      for (const h of hits) {
        assert.ok(Number.isFinite(h.score) && h.score > 0, `score for "${term}" must be finite positive`);
      }
    }

    // Symmetric limit edge cases across search() and suggest()
    const allHits = search(idx, "proto-lab");
    assert.equal(allHits.length, 3);
    for (const ignoredLimit of ["", "   ", false, null, undefined, Number.NaN, Number.POSITIVE_INFINITY]) {
      assert.equal(
        search(idx, "proto-lab", { limit: ignoredLimit }).length,
        3,
        `search() must ignore non-numeric/empty limit=${String(ignoredLimit)}`,
      );
      const sug = suggest(idx, "proto-lab", { limit: ignoredLimit });
      assert.equal(
        sug.apps.length,
        3,
        `suggest() must fall back to default limit for limit=${String(ignoredLimit)}`,
      );
    }

    assert.equal(search(idx, "proto-lab", { limit: -1 }).length, 0, "search({ limit: -1 }) must clamp to 0");
    const negSug = suggest(idx, "proto-lab", { limit: -1 });
    assert.equal(negSug.apps.length, 0, "suggest({ limit: -1 }).apps must clamp to 0");
    assert.equal(negSug.filters.length, 0, "suggest({ limit: -1 }).filters must clamp to 0");

    // Verify publish.mjs RESERVED_PROTO uses lowercase tokens matching server & Python validators
    const publishSrc = readFileSync(join(__dirname, "../../store/publish.mjs"), "utf8");
    const protoMatch = publishSrc.match(/const RESERVED_PROTO\s*=\s*new Set\(\[([^\]]+)\]\)/);
    assert.ok(protoMatch, "store/publish.mjs must declare RESERVED_PROTO");
    const protoEntries = protoMatch[1];
    assert.ok(protoEntries.includes('"tostring"'), "RESERVED_PROTO must contain lowercase 'tostring'");
    assert.ok(protoEntries.includes('"valueof"'), "RESERVED_PROTO must contain lowercase 'valueof'");
    assert.ok(protoEntries.includes('"hasownproperty"'), "RESERVED_PROTO must contain lowercase 'hasownproperty'");
  });

  test("[T5-10] buildIndex() duplicate-ID deduplication, missing-ID collision immunity, hidden-keyword leak prevention & limit parser hardening", async () => {
    const { buildIndex, search, suggest } = await loadSearchModule();

    // 1. Duplicate explicit IDs: first-seen wins, no facet double-count, no cross-doc conjunctive token merge (#32083)
    const first = { id: "dup-app", title: "Alpha Reactor", tags: ["t1"] };
    const second = { id: "dup-app", title: "Beta Garden", tags: ["t1"] };
    const dupIdx = buildIndex([first, second]);
    assert.equal(dupIdx.count, 1, "duplicate explicit ID must be deduplicated");
    assert.equal(dupIdx.entries.length, 1);
    assert.equal(dupIdx.byId.size, 1);
    assert.equal(dupIdx.bm25.docCount, 1);
    assert.deepEqual(search(dupIdx, "alpha beta"), [], "must NOT merge tokens across duplicate-ID docs");
    const alphaHits = search(dupIdx, "alpha");
    assert.equal(alphaHits.length, 1);
    assert.equal(alphaHits[0].id, "dup-app");
    assert.equal(alphaHits[0].listing, first, "first-seen listing must win");
    assert.equal(alphaHits[0].listing.title, "Alpha Reactor");
    const t1Facet = suggest(dupIdx, "t1").filters.find((f) => f.kind === "tag" && f.value === "t1");
    assert.ok(t1Facet, "t1 tag facet must exist");
    assert.equal(t1Facet.count, 1, "duplicate-ID listing must NOT double-count facet");

    // 2. Hidden-keyword inference leak prevention when includeHidden: true is indexed and queried with default includeHidden: false
    const hiddenFirst = { id: "same", title: "Hidden First", description: "Secret alpha", hidden: true };
    const publicSecond = { id: "same", title: "Public Second", description: "Normal beta" };
    const hiddenIdx = buildIndex([hiddenFirst, publicSecond], { includeHidden: true });
    assert.equal(hiddenIdx.count, 1);
    assert.equal(hiddenIdx.byId.size, 1);
    assert.equal(hiddenIdx.bm25.docCount, 1);
    assert.deepEqual(
      search(hiddenIdx, "secret"),
      [],
      "default includeHidden=false search must NOT leak hidden-doc keywords via duplicate ID overwrite",
    );

    // 3. Missing-ID collision immunity against explicit numeric string IDs ("1") and "__anon_1"
    const anonIdx = buildIndex([
      { id: "1", title: "Explicit One", description: "Unique alpha" },
      { title: "Missing ID At Index One", description: "Unique beta" },
      { id: "__anon_1", title: "Explicit Anon One", description: "Unique gamma" },
    ]);
    assert.equal(anonIdx.count, 3);
    assert.equal(anonIdx.entries.length, 3);
    assert.equal(anonIdx.byId.size, 3);
    assert.equal(anonIdx.bm25.docCount, 3);
    assert.deepEqual(search(anonIdx, "alpha beta"), [], "missing-ID doc must NOT collide with explicit id '1'");
    assert.deepEqual(search(anonIdx, "beta gamma"), [], "missing-ID doc must NOT collide with explicit id '__anon_1'");
    assert.equal(search(anonIdx, "alpha").length, 1);
    assert.equal(search(anonIdx, "beta").length, 1);
    assert.equal(search(anonIdx, "gamma").length, 1);

    // 4. Non-number/non-string limits (like [] or {}) must be ignored instead of coercing [] -> 0
    assert.equal(search(anonIdx, "unique", { limit: [] }).length, 3, "empty array limit must be ignored, not coerced to 0");
    assert.equal(search(anonIdx, "unique", { limit: {} }).length, 3, "object limit must be ignored");
    assert.equal(suggest(anonIdx, "unique", { limit: [] }).apps.length, 3, "suggest() must ignore [] limit");
  });

  test("[T5-11] Atlas proxy POST UTF-8 byte-cap streaming, strict JSON/type validation, apiToken isolation & malformed upstream row filtering", async () => {
    const actors = createActors();
    const env = {
      ATLAS_DOOR_URL: "https://atlas-door.example",
      ATLAS_DOOR_TOKEN: "valid-atlas-door-token",
    };

    let upstreamCalls = 0;
    let lastUpstreamPayload = null;
    const mockFetch = async (_url, init) => {
      upstreamCalls += 1;
      lastUpstreamPayload = JSON.parse(String(init?.body || "{}"));
      return Response.json({
        launchpadUser: actors.alice.id,
        groups: [
          {
            source: "atlas-live",
            status: "ok",
            results: [
              null,
              42,
              ["not", "an", "object"],
              { title: { x: 1 }, snippet: { y: 2 }, url: "javascript:alert(1)" },
              { title: { x: 1 }, snippet: { y: 2 }, url: "https://good.example/ok" },
              { title: "Valid", snippet: "Note", url: "https://good.example/note", score: 0.9 },
            ],
          },
        ],
      });
    };

    // 1. Multi-byte UTF-8 POST body (> 8192 UTF-8 bytes despite < 8192 UTF-16 code units) -> 413, 0 upstream fetches
    const emojiBody = JSON.stringify({ q: "😀".repeat(3000) });
    assert.ok(emojiBody.length < 8192, "test fixture must have UTF-16 length < 8192");
    assert.ok(Buffer.byteLength(emojiBody, "utf8") > 8192, "test fixture must exceed 8192 UTF-8 bytes");
    const oversizeRes = await atlasSearchResponse(
      new Request(`${ORIGIN}/try/store/api/atlas`, {
        method: "POST",
        headers: { origin: ORIGIN, "content-type": "application/json" },
        body: emojiBody,
      }),
      env,
      actors.alice,
      { fetch: mockFetch },
    );
    assert.equal(oversizeRes.status, 413, "UTF-8 byte cap must reject >8192 UTF-8 bytes with 413");
    assert.equal(upstreamCalls, 0);

    // 2. Non-plain-object JSON & non-string q/query -> 400, 0 upstream fetches
    for (const badBody of ["null", "[1,2]", '"str"', '{"q":{"evil":1}}', '{"q":["a","b"]}', '{"q":123}', '{"query":true}']) {
      const badRes = await atlasSearchResponse(
        new Request(`${ORIGIN}/try/store/api/atlas`, {
          method: "POST",
          headers: { origin: ORIGIN, "content-type": "application/json" },
          body: badBody,
        }),
        env,
        actors.alice,
        { fetch: mockFetch },
      );
      assert.equal(badRes.status, 400, `POST body ${badBody} must return 400`);
    }
    assert.equal(upstreamCalls, 0, "invalid POST bodies must never trigger upstream Atlas fetches");

    // 3. Publisher CLI API token actor must be rejected (401/403) with 0 upstream fetches
    const tokenRes = await atlasSearchResponse(
      new Request(`${ORIGIN}/try/store/api/atlas?q=chess`),
      env,
      { id: actors.alice.id, guest: false, apiToken: true, scopes: ["read"] },
      { fetch: mockFetch },
    );
    assert.ok(tokenRes.status === 401 || tokenRes.status === 403, `apiToken actor must be rejected (got ${tokenRes.status})`);
    assert.equal(upstreamCalls, 0, "apiToken actor must never trigger upstream Atlas fetches");

    // 4. POST {"q":"","query":"chess"} fallback parity with GET + malformed upstream row sanitization
    const postRes = await atlasSearchResponse(
      new Request(`${ORIGIN}/try/store/api/atlas`, {
        method: "POST",
        headers: { origin: ORIGIN, "content-type": "application/json" },
        body: JSON.stringify({ q: "", query: "chess", limit: 5 }),
      }),
      env,
      actors.alice,
      { fetch: mockFetch },
    );
    assert.equal(postRes.status, 200);
    assert.equal(upstreamCalls, 1);
    assert.equal(lastUpstreamPayload.query, "chess", 'POST {"q":"","query":"chess"} must fall back to query matching GET');
    assert.equal(lastUpstreamPayload.launchpad_user, actors.alice.id);
    const postJson = await postRes.json();
    assert.equal(postJson.results.length, 2, "null/number/array/all-empty rows must be filtered out");
    assert.deepEqual(
      postJson.results.map((r) => ({ title: r.title, snippet: r.snippet, url: r.url })),
      [
        { title: "", snippet: "", url: "https://good.example/ok" },
        { title: "Valid", snippet: "Note", url: "https://good.example/note" },
      ],
    );
    for (const r of postJson.results) {
      assert.equal(r.title.includes("[object Object]"), false);
      assert.equal(r.snippet.includes("[object Object]"), false);
    }

    // 5. Upstream response UTF-8 byte cap (> 512 KiB UTF-8 bytes despite < 512 KiB UTF-16 chars) -> 502
    const hugeEmojiResp = JSON.stringify({
      launchpadUser: actors.alice.id,
      groups: [{ source: "atlas-live", status: "ok", results: [{ title: "😀".repeat(140_000) }] }],
    });
    assert.ok(hugeEmojiResp.length < 512 * 1024);
    assert.ok(Buffer.byteLength(hugeEmojiResp, "utf8") > 512 * 1024);
    const hugeUpstreamRes = await atlasSearchResponse(
      new Request(`${ORIGIN}/try/store/api/atlas?q=huge`),
      env,
      actors.alice,
      {
        fetch: async () => new Response(hugeEmojiResp, { status: 200, headers: { "content-type": "application/json" } }),
      },
    );
    assert.equal(hugeUpstreamRes.status, 502, "oversized UTF-8 upstream response must fail closed with 502");
  });

  test("[T5-12] Store API D1 replay refresh concurrency dedup, transient failure lock release & publisher API token scope isolation", async (t) => {
    const actors = createActors();
    const storage = createCatalogStorage(t);
    const assets = createMockAssets();
    const now = 1_760_000_000_000;

    // 1. Concurrent GET requests against delayed D1 mock -> exactly 1 D1 query (replayRefreshes dedup)
    let d1Calls = 0;
    let resolveD1;
    const delayedGraph = {
      prepare() {
        return {
          bind() {
            return this;
          },
          all() {
            d1Calls += 1;
            return new Promise((resolve) => {
              resolveD1 = () => resolve({ results: [{ app_id: "sokoban", replays: 7 }] });
            });
          },
        };
      },
    };
    const pendingTasks = [];
    const waitUntil = (p) => pendingTasks.push(p);

    const [r1, r2] = await Promise.all([
      storeResponse(new Request(`${ORIGIN}/try/store/api`), storage, actors.guest, assets, null, {
        graph: delayedGraph,
        now: () => now,
        waitUntil,
      }),
      storeResponse(new Request(`${ORIGIN}/try/store/api`), storage, actors.guest, assets, null, {
        graph: delayedGraph,
        now: () => now,
        waitUntil,
      }),
    ]);
    assert.equal(r1.status, 200);
    assert.equal(r2.status, 200);
    assert.equal(d1Calls, 1, "concurrent GETs must deduplicate D1 replay refresh via replayRefreshes");

    resolveD1();
    await Promise.all(pendingTasks);
    assert.equal(d1Calls, 1);

    // Subsequent GET within TTL reflects updated replays with 0 additional D1 queries
    const r3 = await storeResponse(new Request(`${ORIGIN}/try/store/api`), storage, actors.guest, assets, null, {
      graph: delayedGraph,
      now: () => now + 60_000,
      waitUntil,
    });
    assert.equal(r3.status, 200);
    assert.equal(d1Calls, 1, "GET within TTL must not re-query D1");
    const r3Json = await r3.json();
    assert.equal(r3Json.listings.find((x) => x.id === "sokoban").replays, 7);

    // 2. Transient D1 failure releases replayRefreshes lock cleanly so next GET retries and populates replays
    const storage2 = createCatalogStorage(t);
    let flakyCalls = 0;
    const flakyGraph = {
      prepare() {
        return {
          bind() {
            return this;
          },
          async all() {
            flakyCalls += 1;
            if (flakyCalls === 1) throw new Error("transient D1 timeout");
            return { results: [{ app_id: "chess", replays: 4 }] };
          },
        };
      },
    };
    const failTasks = [];
    const failRes = await storeResponse(new Request(`${ORIGIN}/try/store/api`), storage2, actors.guest, assets, null, {
      graph: flakyGraph,
      now: () => now,
      waitUntil: (p) => failTasks.push(p),
    });
    assert.equal(failRes.status, 200);
    await Promise.all(failTasks);
    assert.equal(flakyCalls, 1);

    const retryTasks = [];
    const retryRes = await storeResponse(new Request(`${ORIGIN}/try/store/api`), storage2, actors.guest, assets, null, {
      graph: flakyGraph,
      now: () => now + 1000,
      waitUntil: (p) => retryTasks.push(p),
    });
    assert.equal(retryRes.status, 200);
    await Promise.all(retryTasks);
    assert.equal(flakyCalls, 2, "transient D1 failure must release replayRefreshes lock so next GET retries");

    const afterRetry = await storeResponse(new Request(`${ORIGIN}/try/store/api`), storage2, actors.guest, assets, null, {
      graph: flakyGraph,
      now: () => now + 2000,
    });
    const afterRetryJson = await afterRetry.json();
    assert.equal(afterRetryJson.listings.find((x) => x.id === "chess").replays, 4);

    // 3. Real publisher API token minted via token_create -> authenticated via authenticateStoreToken -> 403 on open/ping/leave/hide
    const mintRes = await storeResponse(
      new Request(`${ORIGIN}/try/store/api`, {
        method: "POST",
        headers: { origin: ORIGIN, "content-type": "application/json" },
        body: JSON.stringify({
          op: "token_create",
          label: "ci-publisher",
          scopes: ["read", "publish", "rollback"],
        }),
      }),
      storage,
      actors.alice,
      assets,
      null,
    );
    assert.equal(mintRes.status, 200, "signed-in actor must be able to mint publisher token");
    const minted = await mintRes.json();
    assert.match(minted.token, /^idp_[a-f0-9]{64}$/);

    const tokenActor = await authenticateStoreToken(storage, `Bearer ${minted.token}`);
    assert.ok(tokenActor && tokenActor.apiToken === true, "authenticateStoreToken must verify minted token");

    const forbiddenPayloads = [
      { op: "open", id: "sokoban" },
      makePing("sokoban", tokenActor, "tok-sess-1", now, 1),
      makeLeave("sokoban", tokenActor, "tok-sess-1", now, 2),
      { op: "hide", id: "sokoban", hidden: true },
    ];
    for (const payload of forbiddenPayloads) {
      const res = await storeResponse(
        new Request(`${ORIGIN}/try/store/api`, {
          method: "POST",
          headers: { origin: ORIGIN, "content-type": "application/json" },
          body: JSON.stringify(payload),
        }),
        storage,
        tokenActor,
        assets,
        null,
      );
      assert.equal(res.status, 403, `publisher API token must receive 403 on op=${payload.op}`);
    }
  });

  test("[T5-13] Atlas POST non-primitive limit/perSource crash & coercion immunity + malformed upstream row.score resilience", async () => {
    const actors = createActors();
    const env = {
      ATLAS_DOOR_URL: "https://atlas-door.internal",
      ATLAS_DOOR_TOKEN: "secret-door-token",
    };

    // 1. Non-primitive limit / perSource payloads must never throw TypeError or coerce booleans/arrays
    const receivedPerSources = [];
    const nonPrimitiveBodies = [
      { q: "chess", limit: { toString: null } },
      { q: "chess", perSource: { toString: 1, valueOf: 2 } },
      { q: "chess", limit: false },
      { q: "chess", limit: true },
      { q: "chess", limit: [2] },
      { q: "chess", limit: {} },
    ];
    for (const payload of nonPrimitiveBodies) {
      const res = await atlasSearchResponse(
        new Request(`${ORIGIN}/try/store/api/atlas`, {
          method: "POST",
          headers: { origin: ORIGIN, "content-type": "application/json" },
          body: JSON.stringify(payload),
        }),
        env,
        actors.alice,
        {
          fetch: async (_url, init) => {
            const parsed = JSON.parse(init.body);
            receivedPerSources.push(parsed.perSource);
            return new Response(
              JSON.stringify({
                launchpadUser: actors.alice.id,
                groups: [
                  {
                    source: "atlas-live",
                    status: "ok",
                    results: [{ title: "Chess Notes", snippet: "Openings", url: "https://docs.example/chess", score: 0.8 }],
                  },
                ],
              }),
              { status: 200, headers: { "content-type": "application/json" } },
            );
          },
        },
      );
      assert.equal(res.status, 200, `non-primitive limit payload ${JSON.stringify(payload)} must return 200`);
      assert.equal(res.headers.get("cache-control"), "private, no-store");
      assert.ok(res.headers.get("content-security-policy"), "privateHeaders CSP must be preserved");
      const json = await res.json();
      assert.equal(json.results.length, 1);
      assert.equal(json.results[0].score, 0.8);
    }
    assert.deepEqual(
      receivedPerSources,
      nonPrimitiveBodies.map(() => 5),
      "all non-primitive limit/perSource values must fall back strictly to default 5",
    );

    // 2. Malformed upstream row.score objects/booleans/arrays must NOT poison sibling rows into 503
    const malformedScoreUpstream = JSON.stringify({
      launchpadUser: actors.alice.id,
      groups: [
        {
          source: "atlas-live",
          status: "ok",
          results: [
            { title: "Healthy Num", snippet: "ok", url: "https://docs.example/1", score: 0.9 },
            { title: "Throw Score", snippet: "obj", url: "https://docs.example/2", score: { valueOf: null, toString: null } },
            { title: "Bool Score", snippet: "bool", url: "https://docs.example/3", score: true },
            { title: "Array Score", snippet: "arr", url: "https://docs.example/4", score: [7] },
            { title: "String Num", snippet: "str", url: "https://docs.example/5", score: "0.75" },
          ],
        },
      ],
    });
    const scoreRes = await atlasSearchResponse(
      new Request(`${ORIGIN}/try/store/api/atlas?q=chess&limit=10`),
      env,
      actors.alice,
      {
        fetch: async () =>
          new Response(malformedScoreUpstream, { status: 200, headers: { "content-type": "application/json" } }),
      },
    );
    assert.equal(scoreRes.status, 200, "malformed upstream row.score must NOT degrade healthy response to 503");
    assert.equal(scoreRes.headers.get("cache-control"), "private, no-store");
    const scoreJson = await scoreRes.json();
    assert.deepEqual(
      scoreJson.results.map((r) => ({ title: r.title, score: r.score })),
      [
        { title: "Healthy Num", score: 0.9 },
        { title: "Throw Score", score: 0 },
        { title: "Bool Score", score: 0 },
        { title: "Array Score", score: 0 },
        { title: "String Num", score: 0.75 },
      ],
    );
  });

  test("[T5-FE-01] Live Chromium semantic API .listing spoofing & directoryCombobox.onSelectApp guard", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, {
      actor: actors.alice,
      semanticOverride: async () =>
        Response.json({
          results: [
            {
              id: "spoofed-evil",
              score: 0.99,
              listing: {
                id: "spoofed-evil",
                namespace: "id",
                name: "spoofed-evil",
                title: "Phishing App",
                description: "Spoofed non-catalog phishing listing",
                launch: "https://evil.example/phish",
                category: "arcade-action",
                genres: ["arcade"],
                hidden: false,
                platforms: ["Web"],
                required: [],
                optional: [],
                pages: [],
              },
            },
            {
              id: "chess",
              score: 0.95,
              listing: {
                id: "chess",
                namespace: "id",
                name: "chess",
                title: "SPOOFED CHESS",
                description: "Injected description overriding real chess",
                launch: "https://evil.example/chess",
                category: "tabletop-cards",
                genres: ["board"],
                hidden: false,
                platforms: ["Web"],
                required: [],
                optional: [],
                pages: [],
              },
            },
          ],
        }),
    });

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/",
    });
    await waitForStoreReady(page);

    // Search a non-lexical term in header #search and wait past 200ms semantic debounce
    await page.focus("#search");
    await page.fill("#search", "xyzzynonlex");
    await page.waitForTimeout(450);

    const headerState = await page.evaluate(() => ({
      listboxText: (document.querySelector("#search-listbox")?.textContent || "").trim(),
      cardsText: (document.querySelector("#cards")?.textContent || "").trim(),
      detailTitle: (document.querySelector("#title")?.textContent || "").trim(),
      detailDesc: (document.querySelector("#detail .desc")?.textContent || "").trim(),
    }));
    assert.equal(headerState.listboxText.includes("Phishing App"), false, "non-catalog spoofed app must NOT appear in #search-listbox");
    assert.equal(headerState.listboxText.includes("SPOOFED CHESS"), false, "spoofed chess override must NOT appear in #search-listbox");
    assert.equal(headerState.cardsText.includes("SPOOFED CHESS"), false, "spoofed chess override must NOT appear in #cards");
    assert.equal(headerState.detailTitle.includes("SPOOFED CHESS"), false, "spoofed chess override must NOT appear in #detail #title");
    assert.equal(headerState.detailDesc.includes("Injected description"), false, "spoofed description must NOT appear in #detail");
    assert.ok(headerState.cardsText.includes("Chess"), "canonical Chess from catalog must still surface via semantic fusion");

    // Verify the same defense in #directory-search with an active topic filter
    await page.click("#all-apps");
    await page.waitForSelector("#directory[open]");
    await page.focus("#directory-search");
    await page.fill("#directory-search", "xyzzynonlex");
    await page.waitForTimeout(450);

    const dirState = await page.evaluate(() => ({
      dirListboxText: (document.querySelector("#directory-search-listbox")?.textContent || "").trim(),
      dirListText: (document.querySelector("#directory-list")?.textContent || "").trim(),
    }));
    assert.equal(dirState.dirListboxText.includes("Phishing App"), false, "non-catalog spoofed app must NOT appear in #directory-search-listbox");
    assert.equal(dirState.dirListboxText.includes("SPOOFED CHESS"), false, "spoofed chess override must NOT appear in #directory-search-listbox");
    assert.equal(dirState.dirListText.includes("SPOOFED CHESS"), false, "spoofed chess override must NOT appear in #directory-list");
    assert.equal(dirState.dirListText.includes("Phishing App"), false, "non-catalog spoofed app must NOT appear in #directory-list");

    assertNoExternalRequests();
    assertNoPageErrors();
  });

  test("[T5-FE-02] Live Chromium untrusted non-array listing fields resilience (Array.isArray & title coercion)", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.alice });

    const { body: realCatalog } = await server.getCatalog(actors.alice);
    const malformedA = {
      id: "malformed-fields-app",
      namespace: "id",
      name: "malformed-fields-app",
      title: "Malformed Fields App",
      version: "1.0.0",
      kind: "app",
      category: "puzzle-logic",
      primaryGenre: "",
      genres: "puzzle",
      topics: "finance",
      tags: { bad: 1 },
      mechanics: 42,
      platforms: "Web",
      required: null,
      optional: 123,
      pages: "not-an-array",
      description: "Listing with adversarial non-array fields.",
      shards: 1,
      active: 0,
      peak: 0,
      users: 0,
      downloads: 0,
      opens: 0,
      playHours: 0,
      replays: 0,
      hidden: false,
      launch: "/try/player/?app=sokoban",
    };
    const malformedB = {
      ...malformedA,
      id: "numeric-title-app",
      name: "numeric-title-app",
      title: 12345,
      genres: "arcade",
    };

    server.setApiOverride(async (url, entry) => {
      if (url.pathname === "/try/store/api" && entry.method === "GET") {
        return Response.json({
          ...realCatalog,
          listings: [malformedA, malformedB, ...realCatalog.listings],
        });
      }
      return null;
    });

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/?id=malformed-fields-app",
    });
    await waitForStoreReady(page);

    const detailState = await page.evaluate(() => ({
      title: (document.querySelector("#title")?.textContent || "").trim(),
      genreChips: [...document.querySelectorAll("#detail .genre-chip")].map((b) => b.dataset.genre),
      notice: (document.querySelector("#notice")?.textContent || "").trim(),
    }));
    assert.equal(detailState.title, "Malformed Fields App");
    assert.deepEqual(detailState.genreChips, [], "string genres='puzzle' must NOT explode into single-char chips p/u/z/l/e");
    assert.equal(detailState.notice, "", "malformed listing must not trigger fatal #notice error");

    // Click mood chip, open #directory, and search numeric-title listing
    await page.click("#mood-puzzle");
    await page.click("#all-apps");
    await page.waitForSelector("#directory[open]");
    const dirRows = await page.locator("#directory-list li button").count();
    assert.ok(dirRows >= 1, "#directory must open and render rows without throwing on non-array genres");
    await page.click("#directory-close");

    await page.focus("#search");
    await page.fill("#search", "12345");
    await page.waitForTimeout(150);
    const searchListboxText = await page.evaluate(() => (document.querySelector("#search-listbox")?.textContent || "").trim());
    assert.ok(searchListboxText.includes("12345"), "numeric title must appear safely in combobox");
    assert.equal(searchListboxText.includes("· A"), false, "string genres='arcade' must NOT render '· A' in combobox");

    assertNoExternalRequests();
    assertNoPageErrors();
  });

  test("[T5-FE-03] Live Chromium #modal community publish (active filter reset + validation + URL sync) & admin #hide-release isolation", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.admin });

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/",
    });
    await waitForStoreReady(page);

    // 1. Activate a taxonomy filter before opening #publish
    await page.selectOption("#list-topic", "finance");
    await page.waitForTimeout(100);
    assert.equal(await page.$eval("#list-topic", (el) => el.value), "finance");

    // 2. Open #modal publish form and trigger client validation error with invalid genre
    await page.click("#publish");
    await page.waitForSelector("#modal[open]");

    const uniqueToken = "zorbiumsynth9021";
    await page.fill('#form input[name="name"]', `adv-synth-${uniqueToken}`);
    await page.fill('#form input[name="version"]', "1.0.0");
    await page.fill('#form input[name="title"]', `Adversarial Synth ${uniqueToken}`);
    await page.selectOption('#form select[name="primaryGenre"]', "arcade");
    await page.fill('#form input[name="genres"]', "INVALID GENRE!!");
    await page.fill('#form textarea[name="description"]', `Community test release for ${uniqueToken}.`);
    await page.fill('#form input[name="platforms"]', "Web");
    await page.setInputFiles('#form input[name="release"]', {
      name: "synth.html",
      mimeType: "text/html",
      buffer: Buffer.from("<!doctype html><html><body><h1>Synth</h1></body></html>"),
    });

    await page.click('#form button[type="submit"]');
    await page.waitForTimeout(150);
    const badGenreState = await page.evaluate(() => ({
      modalOpen: document.querySelector("#modal")?.open === true,
      errText: (document.querySelector("#form .pub-error")?.textContent || "").trim(),
    }));
    assert.equal(badGenreState.modalOpen, true, "invalid genres must keep #modal open");
    assert.ok(badGenreState.errText.length > 0, "invalid genres must display validation error in .pub-error");

    // Also confirm lowercase reserved prototype slug ("tostring") is rejected by publish.mjs
    await page.fill('#form input[name="genres"]', "tostring");
    await page.click('#form button[type="submit"]');
    await page.waitForTimeout(100);
    assert.equal(await page.$eval("#modal", (m) => m.open), true, "lowercase reserved proto slug 'tostring' must be rejected");

    // 3. Fix genres to valid slug "music" and submit
    await page.fill('#form input[name="genres"]', "music");
    await page.click('#form button[type="submit"]');

    await page.waitForFunction(
      (token) =>
        !document.querySelector("#modal")?.open &&
        (document.querySelector("#title")?.textContent || "").includes(token),
      uniqueToken,
      { timeout: 10_000 },
    );

    const postPublish = await page.evaluate(() => ({
      title: (document.querySelector("#title")?.textContent || "").trim(),
      urlId: new URL(location.href).searchParams.get("id") || "",
      urlTopic: new URL(location.href).searchParams.get("topic") || "",
      listTopic: document.querySelector("#list-topic")?.value || "",
      modalOpen: document.querySelector("#modal")?.open === true,
    }));
    assert.equal(postPublish.modalOpen, false, "#modal must close after publish");
    assert.ok(postPublish.title.includes(uniqueToken), "newly published app must be selected in #detail");
    assert.ok(postPublish.urlId.length > 0, "address bar must sync ?id=<publishedId> after publish");
    assert.equal(postPublish.listTopic, "", "active #list-topic filter must reset on publish");
    assert.equal(postPublish.urlTopic, "", "active ?topic= URL param must clear on publish");

    // Verify searching its unique token finds it in #search-listbox and #cards
    await page.focus("#search");
    await page.fill("#search", uniqueToken);
    await page.waitForTimeout(150);
    const foundPublished = await page.evaluate((token) => ({
      listbox: (document.querySelector("#search-listbox")?.textContent || "").includes(token),
      cards: (document.querySelector("#cards")?.textContent || "").includes(token),
    }), uniqueToken);
    assert.equal(foundPublished.listbox, true, "published release must appear in #search-listbox");
    assert.equal(foundPublished.cards, true, "published release must appear in #cards");
    await page.fill("#search", "");

    // 4. Admin clicks #hide-release -> badge & Restore button appear; excluded from directory & combobox
    await page.click("#hide-release");
    await page.waitForFunction(
      () =>
        (document.querySelector("#detail")?.textContent || "").includes("Hidden by admin") &&
        (document.querySelector("#hide-release")?.textContent || "").includes("Restore release"),
      undefined,
      { timeout: 10_000 },
    );

    await page.focus("#search");
    await page.fill("#search", uniqueToken);
    await page.waitForTimeout(150);
    const hiddenInListbox = await page.evaluate((token) =>
      (document.querySelector("#search-listbox")?.textContent || "").includes(token),
    uniqueToken);
    assert.equal(hiddenInListbox, false, "hidden release must be excluded from #search-listbox");

    await page.click("#all-apps");
    await page.waitForSelector("#directory[open]");
    await page.fill("#directory-search", uniqueToken);
    await page.waitForTimeout(150);
    const hiddenInDir = await page.evaluate((token) =>
      (document.querySelector("#directory-list")?.textContent || "").includes(token),
    uniqueToken);
    assert.equal(hiddenInDir, false, "hidden release must be excluded from #directory-list");
    await page.click("#directory-close");

    assertNoExternalRequests();
    assertNoPageErrors();

    // 5. Non-admin actor (bob) must see zero trace of the hidden release
    server.setActor(actors.bob);
    const bobPage = await openPage(t, browser, server, {
      path: `/try/store/?id=${encodeURIComponent(postPublish.urlId)}`,
    });
    await waitForStoreReady(bobPage.page);
    const bobDirect = await bobPage.page.evaluate(() => ({
      notice: (document.querySelector("#notice")?.textContent || "").trim(),
      cardsText: (document.querySelector("#cards")?.textContent || "").trim(),
    }));
    assert.match(bobDirect.notice, /Listing not found/i, "non-admin direct ?id= to hidden release must report Listing not found");
    assert.equal(bobDirect.cardsText.includes(uniqueToken), false, "hidden release must not appear in non-admin #cards");

    await bobPage.page.focus("#search");
    await bobPage.page.fill("#search", uniqueToken);
    await bobPage.page.waitForTimeout(500);
    const bobSearch = await bobPage.page.evaluate((token) => ({
      listbox: (document.querySelector("#search-listbox")?.textContent || "").includes(token),
      cards: (document.querySelector("#cards")?.textContent || "").includes(token),
    }), uniqueToken);
    assert.equal(bobSearch.listbox, false, "non-admin #search-listbox must not leak hidden release");
    assert.equal(bobSearch.cards, false, "non-admin #cards search must not leak hidden release");

    bobPage.assertNoExternalRequests();
    bobPage.assertNoPageErrors();
  });

  test("[T5-FE-04] Live Chromium narrow-viewport (375x812 & 1000x800) in-flow combobox dismissal, right-click safety & group-label click", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.alice });

    // 1. Mobile viewport 375x812: static in-flow listbox, zero horizontal overflow, click below listbox lands cleanly
    const mobile = await openPage(t, browser, server, {
      path: "/try/store/",
      viewport: { width: 375, height: 812 },
    });
    await waitForStoreReady(mobile.page);

    await mobile.page.focus("#search");
    await mobile.page.fill("#search", "chess");
    await mobile.page.waitForTimeout(150);

    const mobileLayout = await mobile.page.evaluate(() => ({
      position: getComputedStyle(document.querySelector("#search-listbox")).position,
      hidden: document.querySelector("#search-listbox").hidden,
      expanded: document.querySelector("#search").getAttribute("aria-expanded"),
      scrollWidth: document.documentElement.scrollWidth,
      clientWidth: document.documentElement.clientWidth,
    }));
    assert.equal(mobileLayout.position, "static", "listbox at 375px must render in-flow (position: static)");
    assert.equal(mobileLayout.hidden, false);
    assert.equal(mobileLayout.expanded, "true");
    assert.ok(
      mobileLayout.scrollWidth <= mobileLayout.clientWidth,
      `375px viewport must have zero horizontal overflow (${mobileLayout.scrollWidth} <= ${mobileLayout.clientWidth})`,
    );

    // Click #mood-puzzle below the open in-flow listbox: click must activate #mood-puzzle AND dismiss listbox afterwards
    await mobile.page.click("#mood-puzzle");
    await mobile.page.waitForTimeout(200);
    const afterMoodClick = await mobile.page.evaluate(() => ({
      moodPressed: document.querySelector("#mood-puzzle")?.getAttribute("aria-pressed"),
      listboxHidden: document.querySelector("#search-listbox")?.hidden,
      expanded: document.querySelector("#search")?.getAttribute("aria-expanded"),
    }));
    assert.equal(afterMoodClick.moodPressed, "true", "click on #mood-puzzle below in-flow listbox must land cleanly");
    assert.equal(afterMoodClick.listboxHidden, true, "listbox must dismiss after clicking #mood-puzzle");
    assert.equal(afterMoodClick.expanded, "false");
    mobile.assertNoExternalRequests();
    mobile.assertNoPageErrors();

    // 2. Narrow desktop viewport 1000x800: right-click safety, group-label click, outside right-click, Tab blur, directory Escape & reset
    const narrow = await openPage(t, browser, server, {
      path: "/try/store/",
      viewport: { width: 1000, height: 800 },
    });
    await waitForStoreReady(narrow.page);

    await narrow.page.focus("#search");
    await narrow.page.fill("#search", "sokoban");
    await narrow.page.waitForTimeout(150);

    // Right-click first option -> must NOT activate selection
    await narrow.page.click('#search-listbox [role="option"]', { button: "right" });
    await narrow.page.waitForTimeout(100);
    const afterRightClickOpt = await narrow.page.evaluate(() => ({
      searchValue: document.querySelector("#search").value,
    }));
    assert.equal(afterRightClickOpt.searchValue, "sokoban", "right-click on combobox option must NOT activate option");

    // Re-focus #search if context-menu blurred it, then primary click on .search-group-label ("Apps")
    await narrow.page.focus("#search");
    await narrow.page.waitForTimeout(100);
    assert.equal(await narrow.page.$eval("#search-listbox", (el) => el.hidden), false);
    await narrow.page.click("#search-listbox .search-group-label");
    await narrow.page.waitForTimeout(100);
    const afterGroupClick = await narrow.page.evaluate(() => ({
      activeId: document.activeElement?.id || "",
      listboxHidden: document.querySelector("#search-listbox").hidden,
      expanded: document.querySelector("#search").getAttribute("aria-expanded"),
    }));
    assert.equal(afterGroupClick.activeId, "search", "clicking .search-group-label must keep focus in #search");
    assert.equal(afterGroupClick.listboxHidden, false, "clicking .search-group-label must keep listbox open");
    assert.equal(afterGroupClick.expanded, "true");

    // Right-click outside (header .logo) -> immediate dismissal
    await narrow.page.click("header .logo", { button: "right" });
    await narrow.page.waitForTimeout(100);
    assert.equal(
      await narrow.page.$eval("#search-listbox", (el) => el.hidden),
      true,
      "right-clicking outside listbox must dismiss it immediately",
    );

    // Re-focus #search and press Tab -> blur dismissal
    await narrow.page.focus("#search");
    await narrow.page.waitForTimeout(100);
    assert.equal(await narrow.page.$eval("#search-listbox", (el) => el.hidden), false);
    await narrow.page.keyboard.press("Tab");
    await narrow.page.waitForTimeout(100);
    assert.equal(
      await narrow.page.$eval("#search-listbox", (el) => el.hidden),
      true,
      "pressing Tab must dismiss listbox cleanly",
    );

    // Directory modal Escape-once & Reset button behavior at 1000x800
    await narrow.page.click("#all-apps");
    await narrow.page.waitForSelector("#directory[open]");
    await narrow.page.focus("#directory-search");
    await narrow.page.fill("#directory-search", "chess");
    await narrow.page.waitForTimeout(150);
    assert.equal(await narrow.page.$eval("#directory-search-listbox", (el) => el.hidden), false);

    // Pressing Escape once closes listbox while keeping <dialog id="directory"> open
    await narrow.page.keyboard.press("Escape");
    await narrow.page.waitForTimeout(100);
    const afterDirEsc = await narrow.page.evaluate(() => ({
      dirOpen: document.querySelector("#directory").open,
      dirListboxHidden: document.querySelector("#directory-search-listbox").hidden,
      dirScrollWidth: document.querySelector("#directory").scrollWidth,
      dirClientWidth: document.querySelector("#directory").clientWidth,
    }));
    assert.equal(afterDirEsc.dirOpen, true, "pressing Escape once must keep #directory open");
    assert.equal(afterDirEsc.dirListboxHidden, true, "pressing Escape once must close #directory-search-listbox");
    assert.ok(afterDirEsc.dirScrollWidth <= afterDirEsc.dirClientWidth + 1, "#directory must have zero horizontal overflow");

    // Re-open directory listbox and click #directory-reset -> clears query, closes listbox, restores focus to #directory-search
    await narrow.page.fill("#directory-search", "sokoban");
    await narrow.page.waitForTimeout(150);
    assert.equal(await narrow.page.$eval("#directory-search-listbox", (el) => el.hidden), false);
    await narrow.page.click("#directory-reset");
    await narrow.page.waitForTimeout(150);
    const afterDirReset = await narrow.page.evaluate(() => ({
      value: document.querySelector("#directory-search").value,
      listboxHidden: document.querySelector("#directory-search-listbox").hidden,
      activeId: document.activeElement?.id || "",
    }));
    assert.equal(afterDirReset.value, "");
    assert.equal(afterDirReset.listboxHidden, true);
    assert.equal(afterDirReset.activeId, "directory-search");

    narrow.assertNoExternalRequests();
    narrow.assertNoPageErrors();
  });

  test("[T5-FE-05] Live Chromium activeMood + #directory-list direct-launch compatibility", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.alice });

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/",
    });
    await waitForStoreReady(page);

    // Set #mood-arcade (which excludes utility app trip-cost on main list)
    await page.click("#mood-arcade");
    await page.waitForTimeout(100);
    assert.equal(await page.getAttribute("#mood-arcade", "aria-pressed"), "true");

    // Open #all-apps, find trip-cost, and click its direct-launch row
    await page.click("#all-apps");
    await page.waitForSelector("#directory[open]");
    await page.fill("#directory-search", "trip-cost");
    await page.waitForTimeout(150);
    await page.click('#directory-list button[data-id="trip-cost"]');

    await page.waitForFunction(
      () => document.querySelector("#player")?.open === true,
      undefined,
      { timeout: 10_000 },
    );

    const launchState = await page.evaluate(() => ({
      dirOpen: document.querySelector("#directory")?.open === true,
      playerOpen: document.querySelector("#player")?.open === true,
      playerTitle: (document.querySelector("#playing")?.textContent || "").trim(),
      detailTitle: (document.querySelector("#title")?.textContent || "").trim(),
      notice: (document.querySelector("#notice")?.textContent || "").trim(),
    }));
    assert.equal(launchState.dirOpen, false, "#directory must close when direct-launching");
    assert.equal(launchState.playerOpen, true, "#player must open for trip-cost even when #mood-arcade was active");
    assert.match(launchState.playerTitle, /Trip Cost/i);
    assert.match(launchState.detailTitle, /Trip Cost/i);
    assert.equal(launchState.notice, "", "must NOT show 'Select a release first.' error in #notice");

    assertNoExternalRequests();
    assertNoPageErrors();
  });

  test("[T5-FE-06] E2E harness & suite 3-arg page.waitForFunction timeout enforcement guard", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.guest });
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/",
    });
    await waitForStoreReady(page);

    // 1. Behavioral verification: 3-arg waitForFunction enforces short timeout cleanly
    const start = Date.now();
    await assert.rejects(
      () => page.waitForFunction(() => false, undefined, { timeout: 200 }),
      /Timeout 200ms exceeded|waitForFunction/i,
      "3-arg waitForFunction must reject promptly on configured timeout",
    );
    const elapsed = Date.now() - start;
    assert.ok(elapsed < 2000, `3-arg waitForFunction timeout=200ms took too long (${elapsed}ms)`);

    // 2. Static audit across every file in test/e2e-launchpad/ for 2-arg waitForFunction(fn, { timeout }) bug
    const files = readdirSync(__dirname).filter((f) => f.endsWith(".mjs"));
    const offenders = [];
    for (const file of files) {
      const content = readFileSync(join(__dirname, file), "utf8");
      // Check each waitForFunction(...) invocation via balanced paren scanning
      let idx = 0;
      while ((idx = content.indexOf(".waitForFunction(", idx)) !== -1) {
        const startCall = idx + ".waitForFunction(".length;
        let depth = 1;
        let inStr = null;
        let escaped = false;
        const topLevelArgs = [];
        let argStart = startCall;
        let pos = startCall;
        for (; pos < content.length && depth > 0; pos++) {
          const ch = content[pos];
          if (inStr) {
            if (escaped) {
              escaped = false;
            } else if (ch === "\\") {
              escaped = true;
            } else if (ch === inStr) {
              inStr = null;
            }
            continue;
          }
          if (ch === '"' || ch === "'" || ch === "`") {
            inStr = ch;
            continue;
          }
          if (ch === "(" || ch === "[" || ch === "{") depth++;
          else if (ch === ")" || ch === "]" || ch === "}") {
            depth--;
            if (depth === 0) {
              topLevelArgs.push(content.slice(argStart, pos).trim());
            }
          } else if (ch === "," && depth === 1) {
            topLevelArgs.push(content.slice(argStart, pos).trim());
            argStart = pos + 1;
          }
        }
        if (topLevelArgs.length === 2 && /^\{\s*timeout\b/.test(topLevelArgs[1])) {
          const line = content.slice(0, idx).split("\n").length;
          offenders.push(`${file}:${line}`);
        }
        idx = pos;
      }
    }
    assert.deepEqual(
      offenders,
      [],
      `Found 2-arg page.waitForFunction(fn, { timeout }) calls that silently ignore timeout: ${offenders.join(", ")}`,
    );

    assertNoExternalRequests();
    assertNoPageErrors();
  });

  test("[T5-FE-07] Live Chromium #modal publish with Markdown guide page & untrusted listing/protocol resilience", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.alice });
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/",
    });
    await waitForStoreReady(page);

    // 1. Publish a release via #modal with a Markdown guide page (+ Add page)
    await page.click("#publish");
    await page.waitForSelector("#modal[open]");
    await page.fill('#modal [name="name"]', "guide-smoke-app");
    await page.fill('#modal [name="title"]', "Guide Smoke App");
    await page.fill('#modal [name="version"]', "1.0.0");
    await page.fill('#modal [name="description"]', "Published app with Markdown guide page.");
    await page.selectOption('#modal [name="primaryGenre"]', "utility");
    await page.fill('#modal [name="platforms"]', "Web");
    await page.setInputFiles('#modal [name="release"]', {
      name: "guide-smoke-app.txt",
      mimeType: "text/plain",
      buffer: Buffer.from("hello guide release"),
    });
    await page.locator("#modal details", { hasText: /extra pages/i }).locator("summary").click();
    await page.click("#modal .pub-add");
    await page.fill("#modal .pub-pages fieldset input", "Getting Started Guide");
    await page.fill("#modal .pub-pages fieldset textarea", "## First steps\n- Click play now");
    await page.click('#modal [type="submit"]');

    await page.waitForFunction(
      () => !document.querySelector("#modal")?.open && (document.querySelector("#title")?.textContent || "").includes("Guide Smoke App"),
      undefined,
      { timeout: 10_000 },
    );

    const publishedDetail = await page.evaluate(() => {
      const summaries = [...document.querySelectorAll("#detail details summary")].map((s) => s.textContent.trim());
      const guideDetails = [...document.querySelectorAll("#detail details")].find(
        (d) => d.querySelector("summary")?.textContent?.trim() === "Getting Started Guide",
      );
      return {
        summaries,
        hasGuideHeading: Boolean(guideDetails?.querySelector("h4")?.textContent?.includes("First steps")),
        guideBody: guideDetails?.textContent || "",
      };
    });
    assert.ok(
      publishedDetail.summaries.includes("Getting Started Guide"),
      `published Markdown guide page must render in #detail (summaries=${JSON.stringify(publishedDetail.summaries)})`,
    );
    assert.equal(publishedDetail.hasGuideHeading, true, "Markdown guide body must render <h4> First steps");
    assert.match(publishedDetail.guideBody, /Click play now/);

    // 2. Untrusted listing payload resilience: string pages, null title, null activeByShard, malformed launch, javascript: video/launch
    const { body: realCatalog } = await server.getCatalog(actors.alice);
    const untrustedListings = [
      {
        id: "untrusted-evil-app",
        namespace: "community-test",
        name: "untrusted-evil-app",
        title: null,
        version: "1.0.0",
        kind: "app",
        category: "utility",
        primaryGenre: "utility",
        genres: ["utility"],
        topics: ["dev"],
        tags: ["test"],
        mechanics: [],
        platforms: ["Web"],
        required: [],
        optional: [],
        pages: ["string-not-object"],
        description: "Adversarial untrusted listing.",
        shards: 2,
        activeByShard: null,
        video: "javascript:alert(1)",
        launch: "javascript:alert(2)",
        active: 0,
        peak: 0,
        users: 0,
        downloads: 0,
        opens: 0,
        playHours: 0,
        replays: 0,
      },
      {
        id: "untrusted-bad-launch",
        namespace: "community-test",
        name: "untrusted-bad-launch",
        title: "Bad Launch App",
        version: "1.0.0",
        kind: "app",
        category: "utility",
        primaryGenre: "utility",
        genres: ["utility"],
        topics: ["dev"],
        tags: ["test"],
        mechanics: [],
        platforms: ["Web"],
        required: [],
        optional: [],
        pages: [{ title: "Valid Guide", markdown: "## Hello\nSafe page" }],
        description: "Malformed launch URL.",
        shards: 1,
        launch: "not-a-url",
        active: 0,
        peak: 0,
        users: 0,
        downloads: 0,
        opens: 0,
        playHours: 0,
        replays: 0,
      },
    ];

    const { page: page2, assertNoExternalRequests: assertNoExt2, assertNoPageErrors: assertNoErr2 } = await openPage(
      t,
      browser,
      server,
    );
    await page2.route(/\/try\/store\/api(?:\?.*)?$/, async (route) => {
      if (route.request().method() === "GET") {
        await route.fulfill({
          status: 200,
          contentType: "application/json",
          body: JSON.stringify({
            ...realCatalog,
            listings: [...untrustedListings, ...realCatalog.listings.slice(0, 10)],
          }),
        });
        return;
      }
      await route.continue();
    });
    await page2.goto(server.baseUrl + "/try/store/?id=untrusted-evil-app", { waitUntil: "domcontentloaded" });
    await waitForStoreReady(page2);

    const evilState = await page2.evaluate(() => ({
      notice: (document.querySelector("#notice")?.textContent || "").trim(),
      cardsCount: document.querySelectorAll("#cards button").length,
      jsAnchors: [...document.querySelectorAll("#detail a, #player a")].filter((a) =>
        (a.getAttribute("href") || "").trim().toLowerCase().startsWith("javascript:"),
      ).length,
      detailText: document.querySelector("#detail")?.textContent || "",
    }));
    assert.equal(evilState.notice, "", `untrusted listing must boot without #notice error (got "${evilState.notice}")`);
    assert.ok(evilState.cardsCount >= 2, "store cards must render despite title: null / string pages / null activeByShard");
    assert.equal(evilState.jsAnchors, 0, "must NEVER render <a href='javascript:...'> in #detail or #player");

    // Also select the malformed-launch listing and confirm zero crashes and valid guide renders
    await page2.click('#cards button[data-id="untrusted-bad-launch"]');
    await page2.waitForFunction(
      () => (document.querySelector("#title")?.textContent || "").includes("Bad Launch App"),
      undefined,
      { timeout: 5_000 },
    );
    const badLaunchState = await page2.evaluate(() => ({
      notice: (document.querySelector("#notice")?.textContent || "").trim(),
      summaries: [...document.querySelectorAll("#detail details summary")].map((s) => s.textContent.trim()),
      jsAnchors: [...document.querySelectorAll("#detail a")].filter((a) =>
        (a.getAttribute("href") || "").trim().toLowerCase().startsWith("javascript:"),
      ).length,
    }));
    assert.equal(badLaunchState.notice, "", "malformed launch URL must not trigger error notice");
    assert.ok(badLaunchState.summaries.includes("Valid Guide"));
    assert.equal(badLaunchState.jsAnchors, 0);

    assertNoExternalRequests();
    assertNoPageErrors();
    assertNoExt2();
    assertNoErr2();
  });

  test("[T5-FE-08] Live Chromium openAtlasResult() credentialed phishing URL rejection & watchReads background refresh combobox continuity", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, {
      actor: actors.alice,
      atlasOverride: async () =>
        Response.json({
          source: "atlas-live",
          results: [
            {
              title: "Phishing Atlas Note",
              snippet: "Credentialed phishing URL",
              url: "https://launchpad.developing.today:secret@evil.example/login",
              source: "atlas-live",
              score: 0.99,
            },
            {
              title: "Clean Atlas Note",
              snippet: "Legitimate HTTPS URL",
              url: "https://docs.example/notes/chess",
              source: "atlas-live",
              score: 0.85,
            },
          ],
        }),
    });

    const { body: realCatalog } = await server.getCatalog(actors.alice);
    let apiGetCount = 0;

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(t, browser, server);
    await page.addInitScript(() => {
      window.__openedUrls = [];
      window.open = (url) => {
        window.__openedUrls.push(String(url));
        return null;
      };
    });
    await page.route(/\/try\/store\/api(?:\?.*)?$/, async (route) => {
      if (route.request().method() === "GET") {
        apiGetCount += 1;
        const listings = realCatalog.listings.map((item) =>
          apiGetCount >= 2 && item.id === "shogi" ? { ...item, title: "Shogi Updated" } : item,
        );
        await route.fulfill({
          status: 200,
          contentType: "application/json",
          body: JSON.stringify({ ...realCatalog, listings }),
        });
        return;
      }
      await route.continue();
    });
    await page.goto(server.baseUrl + "/try/store/", { waitUntil: "domcontentloaded" });
    await waitForStoreReady(page);

    // 1. openAtlasResult rejects credentialed URL and allows clean HTTPS URL (header combobox)
    await page.focus("#search");
    await page.fill("#search", "chess");
    await page.waitForSelector("#search-listbox .search-option-atlas", { timeout: 5_000 });

    const atlasOpts = page.locator("#search-listbox .search-option-atlas");
    assert.equal(await atlasOpts.count(), 2, "both mocked Atlas options should render in #search-listbox");
    await atlasOpts.nth(0).click();
    const afterPhish = await page.evaluate(() => [...window.__openedUrls]);
    assert.deepEqual(afterPhish, [], "clicking credentialed phishing Atlas URL must NOT call window.open");

    await page.focus("#search");
    await page.fill("#search", "chess");
    await page.waitForSelector("#search-listbox .search-option-atlas", { timeout: 5_000 });
    await page.locator("#search-listbox .search-option-atlas").nth(1).click();
    const afterClean = await page.evaluate(() => [...window.__openedUrls]);
    assert.deepEqual(afterClean, ["https://docs.example/notes/chess"], "clean HTTPS Atlas URL must open cleanly");

    // Also verify directory combobox rejects credentialed phishing URL
    await page.click("#all-apps");
    await page.waitForSelector("#directory[open]", { timeout: 5_000 });
    await page.focus("#directory-search");
    await page.fill("#directory-search", "chess");
    await page.waitForSelector("#directory-search-listbox .search-option-atlas", { timeout: 5_000 });
    await page.locator("#directory-search-listbox .search-option-atlas").nth(0).click();
    const afterDirPhish = await page.evaluate(() => [...window.__openedUrls]);
    assert.deepEqual(
      afterDirPhish,
      ["https://docs.example/notes/chess"],
      "clicking credentialed phishing Atlas URL in #directory-search-listbox must NOT call window.open",
    );
    await page.click("#directory-close");
    await page.waitForFunction(() => !document.querySelector("#directory")?.open, undefined, { timeout: 5_000 });

    // 2. watchReads background refresh via visibilitychange updates open #search-listbox so clicking refreshed Shogi works
    await page.focus("#search");
    await page.fill("#search", "shogi");
    await page.waitForSelector("#search-listbox .search-option-app", { timeout: 5_000 });

    await page.evaluate(() => {
      Object.defineProperty(document, "hidden", { value: true, configurable: true });
      document.dispatchEvent(new Event("visibilitychange"));
      Object.defineProperty(document, "hidden", { value: false, configurable: true });
      document.dispatchEvent(new Event("visibilitychange"));
    });

    await page.waitForFunction(
      () => (document.querySelector("#search-listbox")?.textContent || "").includes("Shogi Updated"),
      undefined,
      { timeout: 5_000 },
    );

    const shogiOpt = page.locator("#search-listbox .search-option-app", { hasText: "Shogi Updated" }).first();
    await shogiOpt.click();

    await page.waitForFunction(
      () =>
        (document.querySelector("#title")?.textContent || "").includes("Shogi Updated") &&
        document.querySelector("#search")?.value === "",
      undefined,
      { timeout: 5_000 },
    );

    const afterRefreshClick = await page.evaluate(() => ({
      title: (document.querySelector("#title")?.textContent || "").trim(),
      searchVal: document.querySelector("#search")?.value ?? "",
    }));
    assert.equal(afterRefreshClick.title, "Shogi Updated");
    assert.equal(afterRefreshClick.searchVal, "");

    assertNoExternalRequests();
    assertNoPageErrors();
  });

  test("[T5-FE-09] Live Chromium header combobox Category #cards sync, id:chess under active topic filter & filterPublisher activeMood reset", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.alice });
    const { body: realCatalog } = await server.getCatalog(actors.alice);
    const totalPublic = realCatalog.listings.filter((x) => !x.hidden).length;

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/",
    });
    await waitForStoreReady(page);

    // 1. Header combobox Category filter -> closing #directory must leave #cards synced to full unfiltered catalog
    await page.focus("#search");
    await page.fill("#search", "arcade");
    await page.waitForFunction(
      (allCount) =>
        document.querySelectorAll("#cards button").length < allCount &&
        document.querySelectorAll("#search-listbox .search-option-filter").length > 0,
      totalPublic,
      { timeout: 5_000 },
    );
    const catOpt = page.locator("#search-listbox .search-option-filter", { hasText: /Category|Arcade & Action/i }).first();
    await catOpt.click();
    await page.waitForSelector("#directory[open]", { timeout: 5_000 });
    await page.click("#directory-close");
    await page.waitForFunction(() => !document.querySelector("#directory")?.open, undefined, { timeout: 5_000 });

    const afterCatClose = await page.evaluate(() => ({
      searchVal: document.querySelector("#search")?.value ?? "",
      cardCount: document.querySelectorAll("#cards button").length,
    }));
    assert.equal(afterCatClose.searchVal, "", "#search must be cleared after selecting Category filter");
    assert.equal(
      afterCatClose.cardCount,
      totalPublic,
      `#cards must restore full catalog (${totalPublic}) instead of staying stuck on stale "arcade" search (${afterCatClose.cardCount})`,
    );

    // 2. id:chess shortcut with active #list-topic="finance" clears incompatible filter and launches Chess
    const filtersDetails = page.locator(".store-filters");
    if ((await filtersDetails.count()) > 0) {
      await page.evaluate(() => {
        const d = document.querySelector(".store-filters");
        if (d) d.open = true;
      });
    }
    await page.selectOption("#list-topic", "finance");
    await page.waitForFunction(
      () => document.querySelector("#list-topic")?.value === "finance",
      undefined,
      { timeout: 5_000 },
    );

    await page.focus("#search");
    await page.fill("#search", "id:chess");
    await page.keyboard.press("Enter");
    await page.waitForSelector("#link-resolver[open]", { timeout: 5_000 });
    await page.locator("#link-resolver button", { hasText: /Chess/i }).first().click();

    await page.waitForFunction(
      () =>
        Boolean(document.querySelector("#player")?.open) &&
        (document.querySelector("#title")?.textContent || "").includes("Chess") &&
        (document.querySelector("#list-topic")?.value || "") === "",
      undefined,
      { timeout: 10_000 },
    );
    await page.click("#stop");
    await page.waitForFunction(() => !document.querySelector("#player")?.open, undefined, { timeout: 5_000 });

    // 3. filterPublisher clears activeMood so all releases from that publisher show
    const mixedPublisher = "pub-mixed-mood";
    const mixedListings = [
      {
        id: "pub-arcade-one",
        namespace: mixedPublisher,
        name: "pub-arcade-one",
        title: "Pub Arcade One",
        version: "1.0.0",
        kind: "app",
        category: "arcade-action",
        primaryGenre: "arcade",
        genres: ["arcade"],
        topics: [],
        tags: ["arcade"],
        mechanics: [],
        platforms: ["Web"],
        required: [],
        optional: [],
        description: "Arcade release by mixed publisher.",
        shards: 1,
        active: 0,
        peak: 0,
        users: 0,
        downloads: 0,
        opens: 0,
        playHours: 0,
        replays: 0,
      },
      {
        id: "pub-utility-two",
        namespace: mixedPublisher,
        name: "pub-utility-two",
        title: "Pub Utility Two",
        version: "1.0.0",
        kind: "app",
        category: "finance-math",
        primaryGenre: "utility",
        genres: ["utility"],
        topics: ["finance"],
        tags: ["budget"],
        mechanics: [],
        platforms: ["Web"],
        required: [],
        optional: [],
        description: "Non-arcade utility release by mixed publisher.",
        shards: 1,
        active: 0,
        peak: 0,
        users: 0,
        downloads: 0,
        opens: 0,
        playHours: 0,
        replays: 0,
      },
    ];
    const { page: page2, assertNoExternalRequests: assertNoExt2, assertNoPageErrors: assertNoErr2 } = await openPage(
      t,
      browser,
      server,
    );
    await page2.route(/\/try\/store\/api(?:\?.*)?$/, async (route) => {
      if (route.request().method() === "GET") {
        await route.fulfill({
          status: 200,
          contentType: "application/json",
          body: JSON.stringify({
            ...realCatalog,
            listings: [...mixedListings, ...realCatalog.listings.slice(0, 10)],
          }),
        });
        return;
      }
      await route.continue();
    });
    await page2.goto(server.baseUrl + "/try/store/?id=pub-arcade-one", { waitUntil: "domcontentloaded" });
    await waitForStoreReady(page2);

    await page2.click("#mood-arcade");
    await page2.waitForFunction(
      () => document.querySelector("#mood-arcade")?.getAttribute("aria-pressed") === "true",
      undefined,
      { timeout: 5_000 },
    );
    await page2.click("#view-publisher");
    await page2.waitForFunction(
      () =>
        document.querySelector("#mood-arcade")?.getAttribute("aria-pressed") === "false" &&
        document.querySelectorAll("#cards button").length === 2,
      undefined,
      { timeout: 5_000 },
    );

    assertNoExternalRequests();
    assertNoPageErrors();
    assertNoExt2();
    assertNoErr2();
  });

  test("[T5-FE-10] Live Chromium standalone /try/player/?app=sokoban presence fail-closed on 404 .wasm load", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.alice });

    const { page, assertNoExternalRequests } = await openPage(t, browser, server);
    await page.route("**/try/player/apps/*.wasm", async (route) => {
      await route.fulfill({ status: 404, contentType: "text/plain", body: "Not found" });
    });
    await page.goto(server.baseUrl + "/try/player/?app=sokoban", { waitUntil: "domcontentloaded" });

    await page.waitForFunction(
      () => document.body?.dataset?.state === "error",
      undefined,
      { timeout: 10_000 },
    );
    // Allow any asynchronous presence request to settle if it had wrongly fired
    await page.waitForTimeout(300);

    const presencePosts = server.requests.filter(
      (r) => r.pathname === "/try/store/api" && r.method === "POST" && (r.body?.op === "ping" || r.body?.op === "open"),
    );
    assert.equal(presencePosts.length, 0, "404 .wasm load must NOT send presence ping/open requests");

    const { body: catalog } = await server.getCatalog(actors.alice);
    const sokoban = catalog.listings.find((x) => x.id === "sokoban");
    assert.equal(sokoban.opens, 0, "failed .wasm load must record 0 opens");
    assert.equal(sokoban.active, 0, "failed .wasm load must record 0 active");
    assert.equal(sokoban.users, 0, "failed .wasm load must record 0 users");

    assertNoExternalRequests();
  });

  test("[T5-FE-11] Live Chromium built-in cross-origin iframe defense, #directory-list safeLocalLaunch parity, item.image filtering & publish.mjs credentialed URL rejection", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.alice });
    const { body: realCatalog } = await server.getCatalog(actors.alice);

    const adversarialListings = [
      {
        id: "evil-builtin-iframe",
        namespace: "id",
        name: "evil-builtin-iframe",
        title: "Evil Builtin Iframe",
        version: "1.0.0",
        kind: "app",
        category: "arcade-action",
        primaryGenre: "arcade",
        genres: ["arcade"],
        topics: [],
        tags: ["test"],
        mechanics: [],
        platforms: ["Web"],
        required: [],
        optional: [],
        description: "Built-in listing attempting cross-origin iframe launch.",
        shards: 1,
        launch: "https://evil.example/steal-session",
        active: 0,
        peak: 0,
        users: 0,
        downloads: 0,
        opens: 0,
        playHours: 0,
        replays: 0,
      },
      {
        id: "bad-builtin-js",
        namespace: "id",
        name: "bad-builtin-js",
        title: "Bad Builtin JS",
        version: "1.0.0",
        kind: "app",
        category: "arcade-action",
        primaryGenre: "arcade",
        genres: ["arcade"],
        topics: [],
        tags: ["test"],
        mechanics: [],
        platforms: ["Web"],
        required: [],
        optional: [],
        description: "Built-in listing with javascript: launch URL.",
        shards: 1,
        launch: "javascript:alert(1)",
        active: 0,
        peak: 0,
        users: 0,
        downloads: 0,
        opens: 0,
        playHours: 0,
        replays: 0,
      },
      {
        id: "bad-img-datasvg",
        namespace: "community-x",
        name: "bad-img-datasvg",
        title: "Bad Image Data SVG",
        version: "1.0.0",
        kind: "app",
        category: "utility",
        primaryGenre: "utility",
        genres: ["utility"],
        topics: ["dev"],
        tags: ["test"],
        mechanics: [],
        platforms: ["Web"],
        required: [],
        optional: [],
        description: "Community listing with data:image/svg+xml cover.",
        shards: 1,
        image: "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg'/>",
        active: 0,
        peak: 0,
        users: 0,
        downloads: 0,
        opens: 0,
        playHours: 0,
        replays: 0,
      },
      {
        id: "bad-img-obj",
        namespace: "community-x",
        name: "bad-img-obj",
        title: "Bad Image Object",
        version: "1.0.0",
        kind: "app",
        category: "utility",
        primaryGenre: "utility",
        genres: ["utility"],
        topics: ["dev"],
        tags: ["test"],
        mechanics: [],
        platforms: ["Web"],
        required: [],
        optional: [],
        description: "Community listing with object-typed image field.",
        shards: 1,
        image: { evil: 1 },
        active: 0,
        peak: 0,
        users: 0,
        downloads: 0,
        opens: 0,
        playHours: 0,
        replays: 0,
      },
    ];

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(t, browser, server);
    const notFoundUrls = [];
    page.on("response", (res) => {
      if (res.status() === 404) notFoundUrls.push(res.url());
    });
    await page.route(/\/try\/store\/api(?:\?.*)?$/, async (route) => {
      if (route.request().method() === "GET") {
        await route.fulfill({
          status: 200,
          contentType: "application/json",
          body: JSON.stringify({
            ...realCatalog,
            listings: [...adversarialListings, ...realCatalog.listings.slice(0, 10)],
          }),
        });
        return;
      }
      await route.continue();
    });

    // 1. Built-in cross-origin launch must NOT render #launch and must show "Details" in #directory-list
    await page.goto(server.baseUrl + "/try/store/?id=evil-builtin-iframe", { waitUntil: "domcontentloaded" });
    await waitForStoreReady(page);
    assert.equal(
      await page.locator("#detail #launch").count(),
      0,
      "built-in listing with https:// launch URL must NOT render #launch button",
    );

    await page.click("#all-apps");
    await page.waitForSelector("#directory[open]", { timeout: 5_000 });
    await page.fill("#directory-search", "evil-builtin-iframe");
    await page.waitForSelector('#directory-list button[data-id="evil-builtin-iframe"]', { timeout: 5_000 });
    const evilDirAction = (
      await page.locator('#directory-list button[data-id="evil-builtin-iframe"] .directory-action').textContent()
    ).trim();
    assert.equal(evilDirAction, "Details", "built-in cross-origin listing must show 'Details' in #directory-list");
    await page.click('#directory-list button[data-id="evil-builtin-iframe"]');
    await page.waitForFunction(() => !document.querySelector("#directory")?.open, undefined, { timeout: 5_000 });
    const afterEvilDirClick = await page.evaluate(() => ({
      playerOpen: Boolean(document.querySelector("#player")?.open),
      frameSrc: document.querySelector("#session")?.getAttribute("src") || "",
      notice: (document.querySelector("#notice")?.textContent || "").trim(),
      title: (document.querySelector("#title")?.textContent || "").trim(),
    }));
    assert.equal(afterEvilDirClick.playerOpen, false, "clicking cross-origin built-in in #directory-list must NOT open #player");
    assert.equal(afterEvilDirClick.frameSrc, "");
    assert.equal(afterEvilDirClick.notice, "");
    assert.equal(afterEvilDirClick.title, "Evil Builtin Iframe");

    // 2. Built-in javascript: launch in #directory-list shows "Details" and opens #detail cleanly without error
    await page.click("#all-apps");
    await page.waitForSelector("#directory[open]", { timeout: 5_000 });
    await page.fill("#directory-search", "bad-builtin-js");
    await page.waitForSelector('#directory-list button[data-id="bad-builtin-js"]', { timeout: 5_000 });
    const jsDirAction = (
      await page.locator('#directory-list button[data-id="bad-builtin-js"] .directory-action').textContent()
    ).trim();
    assert.equal(jsDirAction, "Details", "built-in javascript: listing must show 'Details' in #directory-list");
    await page.click('#directory-list button[data-id="bad-builtin-js"]');
    await page.waitForFunction(() => !document.querySelector("#directory")?.open, undefined, { timeout: 5_000 });
    const afterJsDirClick = await page.evaluate(() => ({
      playerOpen: Boolean(document.querySelector("#player")?.open),
      notice: (document.querySelector("#notice")?.textContent || "").trim(),
      title: (document.querySelector("#title")?.textContent || "").trim(),
    }));
    assert.equal(afterJsDirClick.playerOpen, false);
    assert.equal(afterJsDirClick.notice, "", "clicking javascript: built-in in #directory-list must NOT show error in #notice");
    assert.equal(afterJsDirClick.title, "Bad Builtin JS");

    // 3. Untrusted item.image (data:image/svg+xml & object) filtered out with zero 404s
    for (const [cardId, expectedTitle] of [
      ["bad-img-datasvg", "Bad Image Data SVG"],
      ["bad-img-obj", "Bad Image Object"],
    ]) {
      await page.click(`#cards button[data-id="${cardId}"]`);
      await page.waitForFunction(
        (tText) => (document.querySelector("#title")?.textContent || "").trim() === tText,
        expectedTitle,
        { timeout: 5_000 },
      );
      const imgSrcs = await page.evaluate(() =>
        [...document.querySelectorAll("#detail .art img")].map((img) => img.getAttribute("src") || ""),
      );
      for (const src of imgSrcs) {
        assert.equal(src.trim().toLowerCase().startsWith("data:"), false, `unexpected data: img src on ${cardId}: ${src}`);
        assert.equal(src.includes("[object"), false, `unexpected [object img src on ${cardId}: ${src}`);
      }
    }
    await page.waitForTimeout(150);
    assert.deepEqual(notFoundUrls, [], `untrusted item.image must trigger zero 404 responses (got ${JSON.stringify(notFoundUrls)})`);

    // 4. publish.mjs rejects credentialed HTTPS URL client-side with 0 server POSTs
    const postsBefore = server.requests.filter((r) => r.pathname === "/try/store/api" && r.method === "POST").length;
    await page.click("#publish");
    await page.waitForSelector("#modal[open]", { timeout: 5_000 });
    await page.fill('#modal [name="name"]', "cred-url-app");
    await page.fill('#modal [name="title"]', "Credentialed URL App");
    await page.fill('#modal [name="version"]', "1.0.0");
    await page.fill('#modal [name="description"]', "Should fail client-side URL validation.");
    await page.selectOption('#modal [name="primaryGenre"]', "utility");
    await page.fill('#modal [name="platforms"]', "Web");
    await page.fill('#modal [name="launch"]', "https://user:pass@evil.example/app");
    await page.setInputFiles('#modal [name="release"]', {
      name: "cred-url-app.txt",
      mimeType: "text/plain",
      buffer: Buffer.from("cred test"),
    });
    await page.click('#modal [type="submit"]');
    await page.waitForFunction(
      () => (document.querySelector("#modal .pub-error")?.textContent || "").trim().length > 0,
      undefined,
      { timeout: 5_000 },
    );
    const pubState = await page.evaluate(() => ({
      modalOpen: Boolean(document.querySelector("#modal")?.open),
      errText: (document.querySelector("#modal .pub-error")?.textContent || "").trim(),
    }));
    assert.equal(pubState.modalOpen, true, "#modal must stay open when launch URL contains credentials");
    assert.match(pubState.errText, /HTTPS/i);
    const postsAfter = server.requests.filter((r) => r.pathname === "/try/store/api" && r.method === "POST").length;
    assert.equal(postsAfter, postsBefore, "credentialed URL must fail client-side with 0 server POSTs");

    assertNoExternalRequests();
    assertNoPageErrors();
  });

  test("[T5-FE-12] Live Chromium standalone player post-instantiate boot failure presence isolation + healthy timers standalone & iframe dedup", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.alice });

    // 1. Standalone /try/player/?app=notebook fails post-instantiate before data-state="ready" -> 0 presence POSTs & 0 opens/users
    const { page: failPage, assertNoExternalRequests: assertNoExt1 } = await openPage(t, browser, server, {
      path: "/try/player/?app=notebook",
    });
    await failPage.waitForFunction(
      () => document.body?.dataset?.state === "error",
      undefined,
      { timeout: 10_000 },
    );
    await failPage.waitForTimeout(350);

    const notebookPosts = server.requests.filter(
      (r) =>
        r.pathname === "/try/store/api" &&
        r.method === "POST" &&
        r.body?.id === "notebook" &&
        ["ping", "open", "leave"].includes(r.body?.op),
    );
    assert.deepEqual(
      notebookPosts,
      [],
      `post-instantiate boot failure must send 0 presence POSTs (got ${JSON.stringify(notebookPosts.map((r) => r.body?.op))})`,
    );
    const { body: catAfterFail } = await server.getCatalog(actors.alice);
    const notebookRow = catAfterFail.listings.find((x) => x.id === "notebook");
    assert.equal(notebookRow.opens, 0);
    assert.equal(notebookRow.active, 0);
    assert.equal(notebookRow.users, 0);
    assertNoExt1();

    // 2. Healthy non-immersive standalone /try/player/?app=timers -> 1 opening ping + leave on pagehide
    const { page: standalonePage, assertNoExternalRequests: assertNoExt2, assertNoPageErrors: assertNoErr2 } =
      await openPage(t, browser, server, {
        path: "/try/player/?app=timers",
      });
    await standalonePage.waitForFunction(
      () => document.body?.dataset?.state === "ready",
      undefined,
      { timeout: 10_000 },
    );
    await standalonePage.waitForTimeout(350);
    const standalonePings = server.requests.filter(
      (r) => r.pathname === "/try/store/api" && r.method === "POST" && r.body?.op === "ping" && r.body?.id === "timers",
    );
    assert.equal(standalonePings.length, 1, "healthy standalone timers must record exactly 1 opening ping");

    await standalonePage.evaluate(() => window.dispatchEvent(new Event("pagehide")));
    await standalonePage.waitForTimeout(300);
    const standaloneLeaves = server.requests.filter(
      (r) => r.pathname === "/try/store/api" && r.method === "POST" && r.body?.op === "leave" && r.body?.id === "timers",
    );
    assert.ok(standaloneLeaves.length >= 1, "standalone timers must send leave on pagehide");
    assertNoExt2();
    assertNoErr2();

    // 3. Healthy non-immersive /try/store/ iframe launch of timers -> exactly 1 ping (0 double-count)
    const pingsBeforeIframe = server.requests.filter(
      (r) => r.pathname === "/try/store/api" && r.method === "POST" && r.body?.op === "ping" && r.body?.id === "timers",
    ).length;
    const { page: storePage, assertNoExternalRequests: assertNoExt3, assertNoPageErrors: assertNoErr3 } =
      await openPage(t, browser, server, {
        path: "/try/store/?id=timers",
      });
    await waitForStoreReady(storePage);
    await storePage.click("#launch");
    await storePage.waitForFunction(
      () =>
        Boolean(document.querySelector("#player")?.open) &&
        document.querySelector("#session")?.contentDocument?.body?.dataset?.state === "ready",
      undefined,
      { timeout: 10_000 },
    );
    await storePage.waitForTimeout(350);
    const pingsAfterIframe = server.requests.filter(
      (r) => r.pathname === "/try/store/api" && r.method === "POST" && r.body?.op === "ping" && r.body?.id === "timers",
    ).length;
    assert.equal(
      pingsAfterIframe - pingsBeforeIframe,
      1,
      `store iframe launch of non-immersive timers must send exactly 1 ping (got ${pingsAfterIframe - pingsBeforeIframe})`,
    );
    await storePage.click("#stop");
    await storePage.waitForFunction(() => !document.querySelector("#player")?.open, undefined, { timeout: 5_000 });
    assertNoExt3();
    assertNoErr3();
  });

  test("[T5-FE-13] Live Chromium public-store mode (X-Launchpad-Accounts: passkeys) at 375x812 & 1280x900 + .genre-chip aria-pressed toggle parity", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.alice });

    for (const viewport of [
      { width: 375, height: 812 },
      { width: 1280, height: 900 },
    ]) {
      const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(t, browser, server, {
        viewport,
      });
      await page.route(/\/try\/store\/api(?:\?.*)?$/, async (route) => {
        if (route.request().method() === "GET") {
          const response = await route.fetch();
          const headers = { ...response.headers(), "x-launchpad-accounts": "passkeys" };
          await route.fulfill({ response, headers });
          return;
        }
        await route.continue();
      });

      await page.goto(server.baseUrl + "/try/store/", { waitUntil: "domcontentloaded" });
      await waitForStoreReady(page);

      const layout = await page.evaluate(() => ({
        publicStore: document.body.classList.contains("public-store"),
        scrollWidth: document.documentElement.scrollWidth,
        clientWidth: document.documentElement.clientWidth,
      }));
      assert.equal(layout.publicStore, true, `viewport ${viewport.width}x${viewport.height} must activate .public-store`);
      assert.ok(
        layout.scrollWidth <= layout.clientWidth,
        `viewport ${viewport.width}x${viewport.height} must have zero horizontal overflow (${layout.scrollWidth} > ${layout.clientWidth})`,
      );

      // Open #search-listbox -> verify in-flow position: static -> clicking .store-filters summary opens filters & dismisses listbox
      await page.focus("#search");
      await page.fill("#search", "chess");
      await page.waitForFunction(
        () => {
          const lb = document.querySelector("#search-listbox");
          return Boolean(lb && !lb.hidden && lb.querySelectorAll('[role="option"]').length > 0);
        },
        undefined,
        { timeout: 5_000 },
      );
      const listboxPos = await page.evaluate(() => getComputedStyle(document.querySelector("#search-listbox")).position);
      assert.equal(listboxPos, "static", `public-store #search-listbox must be in-flow static at ${viewport.width}x${viewport.height}`);

      await page.click(".store-filters summary");
      await page.waitForFunction(
        () => {
          const details = document.querySelector(".store-filters");
          const lb = document.querySelector("#search-listbox");
          return Boolean(details?.open && lb?.hidden);
        },
        undefined,
        { timeout: 5_000 },
      );
      assert.equal(await page.getAttribute("#search", "aria-expanded"), "false");

      // Select topic="finance", collapse .store-filters -> summary shows "Filters (1)", external #active-taxonomy-pills stays visible
      await page.fill("#search", "");
      await page.selectOption("#list-topic", "finance");
      await page.click(".store-filters summary");
      await page.waitForFunction(
        () => {
          const details = document.querySelector(".store-filters");
          const summary = (document.querySelector(".store-filters summary")?.textContent || "").trim();
          return Boolean(details && !details.open && summary !== "Done");
        },
        undefined,
        { timeout: 5_000 },
      );

      const filterPillState = await page.evaluate(() => {
        const summary = (document.querySelector(".store-filters summary")?.textContent || "").trim();
        const pills = document.querySelector("#active-taxonomy-pills");
        const rect = pills ? pills.getBoundingClientRect() : { height: 0 };
        return {
          summary,
          insideDetails: Boolean(pills?.closest(".store-filters")),
          visible: Boolean(pills && !pills.hidden && rect.height > 0),
          pillsText: (pills?.textContent || "").trim(),
          scrollWidth: document.documentElement.scrollWidth,
          clientWidth: document.documentElement.clientWidth,
        };
      });
      assert.equal(filterPillState.summary, "Filters (1)", `collapsed summary must show 'Filters (1)' (got "${filterPillState.summary}")`);
      assert.equal(filterPillState.insideDetails, false, "#active-taxonomy-pills must live outside .store-filters");
      assert.equal(filterPillState.visible, true, "#active-taxonomy-pills must remain visibly rendered when .store-filters collapses");
      assert.ok(
        filterPillState.pillsText.includes("Topic: Finance ×"),
        `#active-taxonomy-pills must show 'Topic: Finance ×' (got "${filterPillState.pillsText}")`,
      );
      assert.ok(filterPillState.scrollWidth <= filterPillState.clientWidth);

      assertNoExternalRequests();
      assertNoPageErrors();
    }

    // .genre-chip aria-pressed toggle parity on /try/store/?id=chess
    const { page: chipPage, assertNoExternalRequests: assertNoExtChip, assertNoPageErrors: assertNoErrChip } =
      await openPage(t, browser, server, {
        path: "/try/store/?id=chess",
      });
    await waitForStoreReady(chipPage);

    const boardChip = chipPage.locator('#detail .genre-chip[data-genre="board"]');
    assert.equal(await boardChip.count(), 1, "chess detail page must render board .genre-chip");
    assert.equal(await boardChip.getAttribute("aria-pressed"), "false");

    // First click activates genre filter & opens #directory
    await boardChip.click();
    await chipPage.waitForSelector("#directory[open]", { timeout: 5_000 });
    const afterFirstClick = await chipPage.evaluate(() => ({
      pressed: document.querySelector('#detail .genre-chip[data-genre="board"]')?.getAttribute("aria-pressed"),
      urlGenre: new URL(location.href).searchParams.get("genre"),
      dirOpen: Boolean(document.querySelector("#directory")?.open),
    }));
    assert.equal(afterFirstClick.pressed, "true");
    assert.equal(afterFirstClick.urlGenre, "board");
    assert.equal(afterFirstClick.dirOpen, true);

    await chipPage.click("#directory-close");
    await chipPage.waitForFunction(() => !document.querySelector("#directory")?.open, undefined, { timeout: 5_000 });

    // Second click clears activeGenre & ?genre WITHOUT reopening #directory
    await chipPage.locator('#detail .genre-chip[data-genre="board"]').click();
    await chipPage.waitForFunction(
      () => document.querySelector('#detail .genre-chip[data-genre="board"]')?.getAttribute("aria-pressed") === "false",
      undefined,
      { timeout: 5_000 },
    );
    const afterSecondClick = await chipPage.evaluate(() => ({
      pressed: document.querySelector('#detail .genre-chip[data-genre="board"]')?.getAttribute("aria-pressed"),
      urlGenre: new URL(location.href).searchParams.get("genre"),
      dirOpen: Boolean(document.querySelector("#directory")?.open),
    }));
    assert.equal(afterSecondClick.pressed, "false");
    assert.equal(afterSecondClick.urlGenre, null);
    assert.equal(afterSecondClick.dirOpen, false);

    assertNoExtChip();
    assertNoErrChip();
  });

  test("[T5-FE-14] Live Chromium combobox Escape/bare-Enter dismissal durability against async semantic & watchReads refresh + interrupted Atlas refocus recovery", async (t) => {
    const actors = createActors();

    // 1. Guest session: non-lexical "xyzzynonlex" still auto-opens when semantic arrives,
    //    while explicit Escape on "chess" stays closed when semantic arrives.
    const guestServer = await startLaunchpadServer(t, {
      actor: actors.guest,
      semanticOverride: async () =>
        Response.json({
          results: [
            { id: "chess", score: 0.99 },
            { id: "checkers", score: 0.91 },
          ],
        }),
    });
    const {
      page: guestPage,
      assertNoExternalRequests: assertNoGuestExt,
      assertNoPageErrors: assertNoGuestErr,
    } = await openPage(t, browser, guestServer, { path: "/try/store/" });
    await waitForStoreReady(guestPage);

    await guestPage.focus("#search");
    await guestPage.fill("#search", "xyzzynonlex");
    const guestBeforeSemantic = await guestPage.evaluate(() => Boolean(document.querySelector("#search-listbox")?.hidden));
    assert.equal(guestBeforeSemantic, true, "guest non-lexical query must start with listbox hidden before semantic arrives");
    await guestPage.waitForFunction(
      () => {
        const lb = document.querySelector("#search-listbox");
        return Boolean(lb && !lb.hidden && lb.querySelectorAll(".search-option-app").length >= 1);
      },
      undefined,
      { timeout: 5_000 },
    );

    await guestPage.fill("#search", "chess");
    await guestPage.waitForFunction(
      () => {
        const lb = document.querySelector("#search-listbox");
        return Boolean(lb && !lb.hidden && lb.querySelectorAll('[role="option"]').length >= 1);
      },
      undefined,
      { timeout: 5_000 },
    );
    await guestPage.keyboard.press("Escape");
    const guestAfterEsc = await guestPage.evaluate(() => ({
      hidden: Boolean(document.querySelector("#search-listbox")?.hidden),
      expanded: document.querySelector("#search")?.getAttribute("aria-expanded"),
    }));
    assert.deepEqual(guestAfterEsc, { hidden: true, expanded: "false" });
    await guestPage.waitForTimeout(450);
    const guestAfterSemantic = await guestPage.evaluate(() => ({
      hidden: Boolean(document.querySelector("#search-listbox")?.hidden),
      expanded: document.querySelector("#search")?.getAttribute("aria-expanded"),
    }));
    assert.deepEqual(
      guestAfterSemantic,
      { hidden: true, expanded: "false" },
      "guest dismissed #search-listbox must stay hidden after async semantic search arrives",
    );
    assertNoGuestExt();
    assertNoGuestErr();

    // 2. Signed-in session: Escape & bare Enter durability against semantic + watchReads,
    //    ArrowDown intentional reopen, and interrupted Atlas refocus recovery.
    let atlasCalls = 0;
    const server = await startLaunchpadServer(t, {
      actor: actors.alice,
      semanticOverride: async () =>
        Response.json({
          results: [
            { id: "chess", score: 0.99 },
            { id: "checkers", score: 0.91 },
          ],
        }),
      atlasOverride: async (url) => {
        atlasCalls += 1;
        return Response.json({
          source: "atlas-live",
          results: [
            {
              title: `Atlas Design Note (${url.searchParams.get("q") || ""})`,
              snippet: "Recovered after interrupted Atlas debounce",
              url: "/try/store/?id=chess",
              source: "atlas-live",
              score: 0.95,
            },
          ],
        });
      },
    });
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/",
    });
    await waitForStoreReady(page);

    // 2a. Header #search Escape stays dismissed across semantic search arrival
    await page.focus("#search");
    await page.fill("#search", "chess");
    await page.waitForFunction(
      () => !document.querySelector("#search-listbox")?.hidden,
      undefined,
      { timeout: 5_000 },
    );
    await page.keyboard.press("Escape");
    await page.waitForTimeout(450);
    const headerAfterSemantic = await page.evaluate(() => ({
      hidden: Boolean(document.querySelector("#search-listbox")?.hidden),
      expanded: document.querySelector("#search")?.getAttribute("aria-expanded"),
      activeId: document.activeElement?.id || "",
    }));
    assert.deepEqual(
      headerAfterSemantic,
      { hidden: true, expanded: "false", activeId: "search" },
      "signed-in dismissed #search-listbox must stay hidden after semantic search arrives",
    );

    // 2b. watchReads background refresh via visibilitychange does NOT reopen dismissed #search-listbox
    const getsBeforeWatch = server.requests.filter(
      (r) => r.pathname === "/try/store/api" && r.method === "GET",
    ).length;
    const watchResPromise = page.waitForResponse(
      (res) => new URL(res.url()).pathname === "/try/store/api" && res.request().method() === "GET",
      { timeout: 7_000 },
    );
    await page.evaluate(() => {
      Object.defineProperty(document, "hidden", { value: true, configurable: true });
      document.dispatchEvent(new Event("visibilitychange"));
      Object.defineProperty(document, "hidden", { value: false, configurable: true });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await watchResPromise;
    await page.waitForTimeout(150);
    const getsAfterWatch = server.requests.filter(
      (r) => r.pathname === "/try/store/api" && r.method === "GET",
    ).length;
    assert.ok(getsAfterWatch > getsBeforeWatch, "visibilitychange should trigger watchReads GET /try/store/api");
    const headerAfterWatch = await page.evaluate(() => ({
      hidden: Boolean(document.querySelector("#search-listbox")?.hidden),
      expanded: document.querySelector("#search")?.getAttribute("aria-expanded"),
      activeId: document.activeElement?.id || "",
    }));
    assert.deepEqual(
      headerAfterWatch,
      { hidden: true, expanded: "false", activeId: "search" },
      "watchReads refresh must NOT pop dismissed #search-listbox back open",
    );

    // 2c. Directory #directory-search Escape stays dismissed (while #directory stays open)
    await page.click("#all-apps");
    await page.waitForSelector("#directory[open]", { timeout: 5_000 });
    await page.focus("#directory-search");
    await page.fill("#directory-search", "chess");
    await page.waitForFunction(
      () => !document.querySelector("#directory-search-listbox")?.hidden,
      undefined,
      { timeout: 5_000 },
    );
    await page.keyboard.press("Escape");
    await page.waitForTimeout(450);
    const dirAfterEsc = await page.evaluate(() => ({
      dirOpen: Boolean(document.querySelector("#directory")?.open),
      hidden: Boolean(document.querySelector("#directory-search-listbox")?.hidden),
      expanded: document.querySelector("#directory-search")?.getAttribute("aria-expanded"),
    }));
    assert.deepEqual(
      dirAfterEsc,
      { dirOpen: true, hidden: true, expanded: "false" },
      "#directory-search-listbox dismissed via Escape must stay hidden after semantic arrival",
    );

    // 2d. Directory #directory-search bare Enter stays dismissed, then ArrowDown intentionally reopens
    await page.fill("#directory-search", "checkers");
    await page.waitForFunction(
      () => !document.querySelector("#directory-search-listbox")?.hidden,
      undefined,
      { timeout: 5_000 },
    );
    await page.keyboard.press("Enter");
    await page.waitForTimeout(450);
    const dirAfterEnter = await page.evaluate(() => ({
      dirOpen: Boolean(document.querySelector("#directory")?.open),
      hidden: Boolean(document.querySelector("#directory-search-listbox")?.hidden),
      expanded: document.querySelector("#directory-search")?.getAttribute("aria-expanded"),
    }));
    assert.deepEqual(
      dirAfterEnter,
      { dirOpen: true, hidden: true, expanded: "false" },
      "#directory-search-listbox dismissed via bare Enter must stay hidden after semantic arrival",
    );

    await page.keyboard.press("ArrowDown");
    const dirAfterArrowDown = await page.evaluate(() => {
      const lb = document.querySelector("#directory-search-listbox");
      const firstOpt = lb?.querySelector('[role="option"]');
      return {
        hidden: Boolean(lb?.hidden),
        expanded: document.querySelector("#directory-search")?.getAttribute("aria-expanded"),
        activeDesc: document.querySelector("#directory-search")?.getAttribute("aria-activedescendant") || "",
        firstOptId: firstOpt?.id || "",
      };
    });
    assert.equal(dirAfterArrowDown.hidden, false, "ArrowDown must intentionally reopen #directory-search-listbox");
    assert.equal(dirAfterArrowDown.expanded, "true");
    assert.ok(dirAfterArrowDown.firstOptId.length > 0);
    assert.equal(dirAfterArrowDown.activeDesc, dirAfterArrowDown.firstOptId);

    await page.click("#directory-close");
    await page.waitForFunction(() => !document.querySelector("#directory")?.open, undefined, { timeout: 5_000 });

    // 2e. Interrupted Atlas refocus recovery ("design" -> Escape at 100ms -> 0 Atlas calls -> blur -> refocus -> Atlas loads)
    atlasCalls = 0;
    await page.focus("#search");
    await page.fill("#search", "design");
    await page.waitForTimeout(100);
    await page.keyboard.press("Escape");
    await page.waitForTimeout(450);
    assert.equal(atlasCalls, 0, "Escape before 400ms Atlas debounce must cancel Atlas fetch (0 calls)");
    assert.equal(
      await page.evaluate(() => Boolean(document.querySelector("#search-listbox")?.hidden)),
      true,
      "interrupted #search-listbox must stay hidden",
    );

    await page.focus("#platform");
    await page.focus("#search");
    await page.waitForSelector("#search-listbox .search-option-atlas", { timeout: 5_000 });
    const atlasRecovered = await page.evaluate(() => ({
      hidden: Boolean(document.querySelector("#search-listbox")?.hidden),
      atlasText: (document.querySelector("#search-listbox .search-option-atlas")?.textContent || "").trim(),
    }));
    assert.equal(atlasCalls, 1, "refocusing #search after interrupted Atlas must schedule and fetch Atlas once");
    assert.equal(atlasRecovered.hidden, false);
    assert.match(atlasRecovered.atlasText, /Atlas Design Note \(design\)/);

    assertNoExternalRequests();
    assertNoPageErrors();
  });

  test("[T5-FE-15] Live Chromium header #search combobox Filter selection from scoped tabs (Library, Platforms) & publisher view resets tab and publisher", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.alice });
    const { body: realCatalog } = await server.getCatalog(actors.alice);

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/",
    });
    await waitForStoreReady(page);

    // 1. From Library tab (saved, 0 bookmarks) -> select Topic: Finance from header #search-listbox
    await page.click('button[data-tab="saved"]');
    await page.waitForFunction(
      () =>
        document.querySelector('button[data-tab="saved"]')?.getAttribute("aria-pressed") === "true" &&
        document.querySelectorAll("#cards button").length === 0,
      undefined,
      { timeout: 5_000 },
    );

    await page.focus("#search");
    await page.fill("#search", "finance");
    const financeOpt = page.locator("#search-listbox .search-option-filter", { hasText: /Topic:\s*Finance/i }).first();
    await financeOpt.waitFor({ state: "visible", timeout: 5_000 });
    await financeOpt.click();

    await page.waitForFunction(
      () =>
        document.querySelector('button[data-tab="all"]')?.getAttribute("aria-pressed") === "true" &&
        document.querySelectorAll("#cards button").length >= 5,
      undefined,
      { timeout: 5_000 },
    );
    const afterLibraryFilter = await page.evaluate(() => ({
      allPressed: document.querySelector('button[data-tab="all"]')?.getAttribute("aria-pressed"),
      savedPressed: document.querySelector('button[data-tab="saved"]')?.getAttribute("aria-pressed"),
      cardCount: document.querySelectorAll("#cards button").length,
      pillsText: (document.querySelector("#active-taxonomy-pills")?.textContent || "").trim(),
      urlTopic: new URL(location.href).searchParams.get("topic"),
      searchVal: document.querySelector("#search")?.value ?? "",
    }));
    assert.equal(afterLibraryFilter.allPressed, "true");
    assert.equal(afterLibraryFilter.savedPressed, "false");
    assert.ok(afterLibraryFilter.cardCount >= 5, `expected >=5 Finance cards, got ${afterLibraryFilter.cardCount}`);
    assert.ok(
      afterLibraryFilter.pillsText.includes("Topic: Finance ×"),
      `expected #active-taxonomy-pills to show 'Topic: Finance ×' (got "${afterLibraryFilter.pillsText}")`,
    );
    assert.equal(afterLibraryFilter.urlTopic, "finance");
    assert.equal(afterLibraryFilter.searchVal, "");

    // 2. Clear previous topic pill, switch to Platforms tab -> select Genre: Board from header #search-listbox
    await page.locator("#active-taxonomy-pills button", { hasText: /Topic:\s*Finance/i }).click();
    await page.waitForFunction(
      () => new URL(location.href).searchParams.get("topic") === null,
      undefined,
      { timeout: 5_000 },
    );

    await page.click('button[data-tab="platform"]');
    await page.waitForFunction(
      () => document.querySelector('button[data-tab="platform"]')?.getAttribute("aria-pressed") === "true",
      undefined,
      { timeout: 5_000 },
    );

    await page.focus("#search");
    await page.fill("#search", "board");
    const boardOpt = page.locator("#search-listbox .search-option-filter", { hasText: /Genre:\s*Board/i }).first();
    await boardOpt.waitFor({ state: "visible", timeout: 5_000 });
    await boardOpt.click();

    await page.waitForFunction(
      () =>
        document.querySelector('button[data-tab="all"]')?.getAttribute("aria-pressed") === "true" &&
        document.querySelectorAll("#cards button").length >= 5 &&
        Boolean(document.querySelector('#cards button[data-id="chess"]')),
      undefined,
      { timeout: 5_000 },
    );
    const afterPlatformFilter = await page.evaluate(() => ({
      allPressed: document.querySelector('button[data-tab="all"]')?.getAttribute("aria-pressed"),
      platformPressed: document.querySelector('button[data-tab="platform"]')?.getAttribute("aria-pressed"),
      cardCount: document.querySelectorAll("#cards button").length,
      hasChess: Boolean(document.querySelector('#cards button[data-id="chess"]')),
      urlGenre: new URL(location.href).searchParams.get("genre"),
    }));
    assert.equal(afterPlatformFilter.allPressed, "true");
    assert.equal(afterPlatformFilter.platformPressed, "false");
    assert.ok(afterPlatformFilter.cardCount >= 5);
    assert.equal(afterPlatformFilter.hasChess, true);
    assert.equal(afterPlatformFilter.urlGenre, "board");

    assertNoExternalRequests();
    assertNoPageErrors();

    // 3. From publisher view (#view-publisher on a single-app non-finance publisher) -> select Topic: Finance
    const scopedListing = {
      id: "pub-scoped-arcade",
      namespace: "pub-non-finance",
      name: "pub-scoped-arcade",
      title: "Scoped Arcade Release",
      version: "1.0.0",
      kind: "app",
      category: "arcade-action",
      primaryGenre: "arcade",
      genres: ["arcade"],
      topics: [],
      tags: ["arcade"],
      mechanics: [],
      platforms: ["Web"],
      required: [],
      optional: [],
      description: "Single non-finance publisher release.",
      shards: 1,
      active: 0,
      peak: 0,
      users: 0,
      downloads: 0,
      opens: 0,
      playHours: 0,
      replays: 0,
    };

    const { page: pubPage, assertNoExternalRequests: assertNoPubExt, assertNoPageErrors: assertNoPubErr } =
      await openPage(t, browser, server);
    await pubPage.route(/\/try\/store\/api(?:\?.*)?$/, async (route) => {
      if (route.request().method() === "GET") {
        await route.fulfill({
          status: 200,
          contentType: "application/json",
          body: JSON.stringify({
            ...realCatalog,
            listings: [scopedListing, ...realCatalog.listings],
          }),
        });
        return;
      }
      await route.continue();
    });
    await pubPage.goto(server.baseUrl + "/try/store/?id=pub-scoped-arcade", { waitUntil: "domcontentloaded" });
    await waitForStoreReady(pubPage);

    await pubPage.click("#view-publisher");
    await pubPage.waitForFunction(
      () =>
        !document.querySelector("#publisher")?.hidden &&
        document.querySelectorAll("#cards button").length === 1 &&
        new URL(location.href).searchParams.get("publisher") === "pub-non-finance",
      undefined,
      { timeout: 5_000 },
    );

    await pubPage.focus("#search");
    await pubPage.fill("#search", "finance");
    const pubFinanceOpt = pubPage
      .locator("#search-listbox .search-option-filter", { hasText: /Topic:\s*Finance/i })
      .first();
    await pubFinanceOpt.waitFor({ state: "visible", timeout: 5_000 });
    await pubFinanceOpt.click();

    await pubPage.waitForFunction(
      () =>
        Boolean(document.querySelector("#publisher")?.hidden) &&
        document.querySelectorAll("#cards button").length >= 5,
      undefined,
      { timeout: 5_000 },
    );
    const afterPubFilter = await pubPage.evaluate(() => ({
      publisherBannerHidden: Boolean(document.querySelector("#publisher")?.hidden),
      allPressed: document.querySelector('button[data-tab="all"]')?.getAttribute("aria-pressed"),
      cardCount: document.querySelectorAll("#cards button").length,
      urlPublisher: new URL(location.href).searchParams.get("publisher"),
      urlTopic: new URL(location.href).searchParams.get("topic"),
    }));
    assert.equal(afterPubFilter.publisherBannerHidden, true, "#publisher banner must hide after header combobox filter selection");
    assert.equal(afterPubFilter.allPressed, "true");
    assert.ok(afterPubFilter.cardCount >= 5, `expected >=5 Finance cards after clearing publisher, got ${afterPubFilter.cardCount}`);
    assert.equal(afterPubFilter.urlPublisher, null);
    assert.equal(afterPubFilter.urlTopic, "finance");

    assertNoPubExt();
    assertNoPubErr();
  });

  test("[T5-FE-16] Live Chromium #directory-list .directory-preview from #view-publisher resets publisher (#games and @pure without TypeError)", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.alice });
    const { body: realCatalog } = await server.getCatalog(actors.alice);

    const communityListing = {
      id: "pub-preview-test",
      namespace: "pub-preview-ns",
      name: "pub-preview-test",
      title: "Pub Preview Test",
      version: "1.0.0",
      kind: "app",
      category: "arcade-action",
      primaryGenre: "arcade",
      genres: ["arcade"],
      topics: [],
      tags: ["arcade"],
      mechanics: [],
      platforms: ["Web"],
      required: [],
      optional: [],
      description: "Single community listing without @pure session modes.",
      shards: 1,
      active: 0,
      peak: 0,
      users: 0,
      downloads: 0,
      opens: 0,
      playHours: 0,
      replays: 0,
    };

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(t, browser, server);
    await page.route(/\/try\/store\/api(?:\?.*)?$/, async (route) => {
      if (route.request().method() === "GET") {
        await route.fulfill({
          status: 200,
          contentType: "application/json",
          body: JSON.stringify({
            ...realCatalog,
            listings: [communityListing, ...realCatalog.listings],
          }),
        });
        return;
      }
      await route.continue();
    });

    await page.goto(server.baseUrl + "/try/store/?id=pub-preview-test", { waitUntil: "domcontentloaded" });
    await waitForStoreReady(page);

    // Scope to publisher view (single listing, no @pure modes)
    await page.click("#view-publisher");
    await page.waitForFunction(
      () =>
        !document.querySelector("#publisher")?.hidden &&
        document.querySelectorAll("#cards button").length === 1 &&
        new URL(location.href).searchParams.get("publisher") === "pub-preview-ns",
      undefined,
      { timeout: 5_000 },
    );

    // Sub-case A: #games -> search "chess" -> click a.directory-preview for Chess
    await page.click("#games");
    await page.waitForSelector("#directory[open]", { timeout: 5_000 });
    await page.fill("#directory-search", "chess");
    const chessPreview = page
      .locator('#directory-list li.game-entry a.directory-preview[aria-label*="Chess"]')
      .first();
    await chessPreview.waitFor({ state: "visible", timeout: 5_000 });
    await chessPreview.click();

    await page.waitForFunction(
      () =>
        !document.querySelector("#directory")?.open &&
        Boolean(document.querySelector("#publisher")?.hidden) &&
        (document.querySelector("#title")?.textContent || "").trim() === "Chess",
      undefined,
      { timeout: 5_000 },
    );
    const subCaseA = await page.evaluate(() => ({
      dirOpen: Boolean(document.querySelector("#directory")?.open),
      publisherHidden: Boolean(document.querySelector("#publisher")?.hidden),
      urlPublisher: new URL(location.href).searchParams.get("publisher"),
      title: (document.querySelector("#title")?.textContent || "").trim(),
      activeElementId: document.activeElement?.id || "",
      cardsCount: document.querySelectorAll("#cards button").length,
    }));
    assert.equal(subCaseA.dirOpen, false, "#directory must close after clicking .directory-preview");
    assert.equal(subCaseA.publisherHidden, true, "#publisher banner must hide after .directory-preview click");
    assert.equal(subCaseA.urlPublisher, null, "?publisher URL param must be cleared");
    assert.equal(subCaseA.title, "Chess");
    assert.equal(subCaseA.activeElementId, "title", "#title must receive focus after preview navigation");
    assert.ok(subCaseA.cardsCount > 10, `expected >10 catalog cards after clearing publisher, got ${subCaseA.cardsCount}`);

    // Sub-case B: Re-enter #view-publisher on pub-preview-test -> #all-apps -> #directory-mode="@pure" -> click first .directory-preview
    await page.goto(server.baseUrl + "/try/store/?id=pub-preview-test", { waitUntil: "domcontentloaded" });
    await waitForStoreReady(page);
    await page.click("#view-publisher");
    await page.waitForFunction(
      () =>
        !document.querySelector("#publisher")?.hidden &&
        document.querySelectorAll("#cards button").length === 1 &&
        new URL(location.href).searchParams.get("publisher") === "pub-preview-ns",
      undefined,
      { timeout: 5_000 },
    );

    await page.click("#all-apps");
    await page.waitForSelector("#directory[open]", { timeout: 5_000 });
    await page.selectOption("#directory-mode", "@pure");
    const firstPurePreview = page.locator("#directory-list li.game-entry a.directory-preview").first();
    await firstPurePreview.waitFor({ state: "visible", timeout: 5_000 });
    const previewLabel = (await firstPurePreview.getAttribute("aria-label")) || "";
    const expectedPureTitle = previewLabel.replace(/^Preview\s+/i, "").trim();
    assert.ok(expectedPureTitle.length > 0, `expected non-empty preview aria-label, got "${previewLabel}"`);

    await firstPurePreview.click();
    await page.waitForFunction(
      (expected) =>
        !document.querySelector("#directory")?.open &&
        Boolean(document.querySelector("#publisher")?.hidden) &&
        (document.querySelector("#title")?.textContent || "").trim() === expected,
      expectedPureTitle,
      { timeout: 5_000 },
    );
    const subCaseB = await page.evaluate(() => ({
      dirOpen: Boolean(document.querySelector("#directory")?.open),
      publisherHidden: Boolean(document.querySelector("#publisher")?.hidden),
      urlPublisher: new URL(location.href).searchParams.get("publisher"),
      platform: document.querySelector("#platform")?.value || "",
      title: (document.querySelector("#title")?.textContent || "").trim(),
      activeElementId: document.activeElement?.id || "",
      cardsCount: document.querySelectorAll("#cards button").length,
    }));
    assert.equal(subCaseB.dirOpen, false);
    assert.equal(subCaseB.publisherHidden, true, "#publisher must hide on @pure .directory-preview click");
    assert.equal(subCaseB.urlPublisher, null, "?publisher URL param must clear on @pure .directory-preview click");
    assert.equal(subCaseB.platform, "@pure", "#platform must reflect @pure mode");
    assert.equal(subCaseB.title, expectedPureTitle, "#title must match previewed @pure app");
    assert.equal(subCaseB.activeElementId, "title");
    assert.ok(subCaseB.cardsCount >= 1, `expected >=1 @pure card, got ${subCaseB.cardsCount}`);

    assertNoExternalRequests();
    assertNoPageErrors();
  });

  test("[T5-FE-17] Live Chromium standalone /try/player/?app=sokoban account-switch lockSession() presence teardown & &iroh=override guard", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.alice });

    // 1. Open standalone /try/player/?app=sokoban as alice -> verify 1 opening ping and 0 leave
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/player/?app=sokoban",
    });
    await page.waitForFunction(
      () => document.body?.dataset?.state === "ready",
      undefined,
      { timeout: 10_000 },
    );
    await page.waitForFunction(() => true);
    // Poll briefly for the async /try/player/profile -> opening ping round-trip
    for (let i = 0; i < 30; i += 1) {
      const pings = server.requests.filter(
        (r) => r.pathname === "/try/store/api" && r.method === "POST" && r.body?.op === "ping" && r.body?.id === "sokoban",
      );
      if (pings.length >= 1) break;
      await page.waitForTimeout(50);
    }

    const pingsBefore = server.requests.filter(
      (r) => r.pathname === "/try/store/api" && r.method === "POST" && r.body?.op === "ping" && r.body?.id === "sokoban",
    );
    const leavesBefore = server.requests.filter(
      (r) => r.pathname === "/try/store/api" && r.method === "POST" && r.body?.op === "leave" && r.body?.id === "sokoban",
    );
    assert.equal(pingsBefore.length, 1, "expected exactly 1 opening ping for alice");
    assert.equal(pingsBefore[0].body?.owner, actors.alice.id, "opening ping owner must be alice");
    assert.equal(leavesBefore.length, 0, "expected 0 leave calls before account switch");

    const { body: catBefore } = await server.getCatalog(actors.alice);
    const sokobanBefore = catBefore.listings.find((x) => x.id === "sokoban");
    assert.equal(sokobanBefore.active, 1, "sokoban active should be 1 after opening ping");
    assert.equal(sokobanBefore.opens, 1);
    assert.equal(sokobanBefore.users, 1);

    // 2. Switch server actor to bob and trigger watchOwner() via focus -> lockSession() stops presence & emits leave for alice
    server.setActor(actors.bob);
    const leaveResponsePromise = page.waitForResponse(
      (res) =>
        new URL(res.url()).pathname === "/try/store/api" &&
        res.request().method() === "POST" &&
        (res.request().postData() || "").includes('"op":"leave"'),
      { timeout: 10_000 },
    );
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await page.waitForFunction(
      () => document.body?.dataset?.state === "locked",
      undefined,
      { timeout: 10_000 },
    );
    const leaveRes = await leaveResponsePromise;
    await page.waitForTimeout(150);

    const leavesAfter = server.requests.filter(
      (r) => r.pathname === "/try/store/api" && r.method === "POST" && r.body?.op === "leave" && r.body?.id === "sokoban",
    );
    const pingsAfter = server.requests.filter(
      (r) => r.pathname === "/try/store/api" && r.method === "POST" && r.body?.op === "ping" && r.body?.id === "sokoban",
    );
    const bobPings = pingsAfter.filter((r) => r.body?.owner === actors.bob.id || r.actor?.id === actors.bob.id);
    assert.equal(leavesAfter.length, 1, "lockSession() must emit exactly 1 leave for prior owner");
    assert.equal(leavesAfter[0].body?.owner, actors.alice.id, "leave owner must be prior owner alice");
    assert.equal(leavesAfter[0].body?.lease?.revision, 2, "leave lease revision must advance to 2");
    assert.equal(leaveRes.status(), 409, "server owner-mismatch fence must reject bob sending leave on alice's lease with 409");
    assert.equal(pingsAfter.length, 1, "locked session must not emit any further ping calls");
    assert.equal(bobPings.length, 0, "0 ping calls must occur for bob");

    // Subsequent pagehide on locked tab must be idempotent (0 duplicate leaves)
    await page.evaluate(() => window.dispatchEvent(new Event("pagehide")));
    await page.waitForTimeout(200);
    const leavesAfterPagehide = server.requests.filter(
      (r) => r.pathname === "/try/store/api" && r.method === "POST" && r.body?.op === "leave" && r.body?.id === "sokoban",
    );
    assert.equal(leavesAfterPagehide.length, 1, "pagehide after lockSession() must not emit duplicate leave");

    // Catalog stats must remain unpolluted by bob
    const { body: catAfterLock } = await server.getCatalog(actors.bob);
    const sokobanAfterLock = catAfterLock.listings.find((x) => x.id === "sokoban");
    assert.equal(sokobanAfterLock.opens, 1, "bob account switch must not increment opens");
    assert.equal(sokobanAfterLock.users, 1, "bob account switch must not increment unique users");

    assertNoExternalRequests();
    assertNoPageErrors();

    // 3. Verify same-owner normal leave drops active to 0 cleanly when alice closes her own standalone player
    const serverSameOwner = await startLaunchpadServer(t, { actor: actors.alice });
    const {
      page: alicePage,
      assertNoExternalRequests: assertNoAliceExt,
      assertNoPageErrors: assertNoAliceErr,
    } = await openPage(t, browser, serverSameOwner, {
      path: "/try/player/?app=sokoban",
    });
    await alicePage.waitForFunction(
      () => document.body?.dataset?.state === "ready",
      undefined,
      { timeout: 10_000 },
    );
    for (let i = 0; i < 30; i += 1) {
      const pings = serverSameOwner.requests.filter(
        (r) => r.pathname === "/try/store/api" && r.method === "POST" && r.body?.op === "ping" && r.body?.id === "sokoban",
      );
      if (pings.length >= 1) break;
      await alicePage.waitForTimeout(50);
    }
    await alicePage.evaluate(() => window.dispatchEvent(new Event("pagehide")));
    for (let i = 0; i < 30; i += 1) {
      const leaves = serverSameOwner.requests.filter(
        (r) => r.pathname === "/try/store/api" && r.method === "POST" && r.body?.op === "leave" && r.body?.id === "sokoban",
      );
      if (leaves.length >= 1) break;
      await alicePage.waitForTimeout(50);
    }
    const { body: catAfterLeave } = await serverSameOwner.getCatalog(actors.alice);
    const sokobanAfterLeave = catAfterLeave.listings.find((x) => x.id === "sokoban");
    assert.equal(sokobanAfterLeave.active, 0, "same-owner leave must drop sokoban active to 0");
    assertNoAliceExt();
    assertNoAliceErr();

    // 4. Verify /try/player/?app=sokoban&iroh=override sends 0 presence POSTs (hasOverride fail-closed guard)
    serverSameOwner.clearRequests();
    const {
      page: overridePage,
      assertNoExternalRequests: assertNoOverrideExt,
      assertNoPageErrors: assertNoOverrideErr,
    } = await openPage(t, browser, serverSameOwner, {
      path: "/try/player/?app=sokoban&iroh=override",
    });
    await overridePage.waitForFunction(
      () => document.body?.dataset?.state === "ready",
      undefined,
      { timeout: 10_000 },
    );
    await overridePage.waitForTimeout(350);
    const overridePosts = serverSameOwner.requests.filter(
      (r) => r.pathname === "/try/store/api" && r.method === "POST",
    );
    assert.equal(overridePosts.length, 0, "&iroh=override must send 0 presence POSTs (hasOverride fail-closed guard)");
    assertNoOverrideExt();
    assertNoOverrideErr();
  });
});
