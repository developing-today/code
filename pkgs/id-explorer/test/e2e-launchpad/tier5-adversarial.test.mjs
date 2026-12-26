import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { after, before, describe, test } from "node:test";
import { fileURLToPath } from "node:url";

import {
  ORIGIN,
  closeSharedBrowser,
  createActors,
  createDirectCatalog,
  createR2Mock,
  createStoreHarness,
  launchSharedBrowser,
  loadSearchModule,
  makePing,
  openPage,
  runServiceWorkerInVm,
  startLaunchpadServer,
  waitForStoreReady,
} from "./harness.mjs";

import { atlasSearchResponse, semanticSearchResponse, storeResponse } from "../../src/store.mjs";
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

describe("Tier 5 — Adversarial Hardening & Edge-Case Integration (T5-01..T5-09 + T5-FE-01..T5-FE-06)", () => {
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

    assert.equal(byId.get("machine-singular")?.primaryGenre, "programming");
    assert.equal(byId.get("machine-singular")?.primaryGenre, resolvePrimaryGenre(inputs[0]));
    assert.equal(byId.get("fixture-singular")?.primaryGenre, "simulation");
    assert.equal(byId.get("fixture-singular")?.primaryGenre, resolvePrimaryGenre(inputs[1]));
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
    const twoArgTimeoutRe = /\.waitForFunction\(\s*(?:async\s*)?(?:\([^)]*\)|[a-zA-Z_$][\w$]*)\s*=>[\s\S]*?,\s*\{\s*timeout\s*:/g;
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
    assert.ok(twoArgTimeoutRe instanceof RegExp);
    assert.deepEqual(
      offenders,
      [],
      `Found 2-arg page.waitForFunction(fn, { timeout }) calls that silently ignore timeout: ${offenders.join(", ")}`,
    );

    assertNoExternalRequests();
    assertNoPageErrors();
  });
});
