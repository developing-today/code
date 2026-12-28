import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { after, before, describe, test } from "node:test";

import {
  ID_EXPLORER_DIR,
  STORE_DIR,
  closeSharedBrowser,
  createFakeAi,
  createStoreHarness,
  discoverAtlasRoutesFromSource,
  launchSharedBrowser,
  loadSearchModule,
  openPage,
  startLaunchpadServer,
  waitForStoreReady,
} from "./harness.mjs";

function assertSemanticRouteContract(res) {
  assert.equal(
    "listings" in (res.body ?? {}),
    false,
    "GET /try/store/api/semantic must NEVER fall through to catalog { listings } dump",
  );
  assert.ok(
    res.status === 503 || res.status === 400 || (res.status === 200 && Array.isArray(res.body?.results)),
    `Unexpected semantic response status=${res.status} body=${JSON.stringify(res.body).slice(0, 200)}`,
  );
}

describe("Tier 2 — M3 Boundaries, Corner Cases & Robustness (Features #11–#15)", () => {
  let browser;

  before(async () => {
    browser = await launchSharedBrowser();
  });

  after(async () => {
    await closeSharedBrowser(browser);
  });

  // ---------------------------------------------------------------------------
  // Feature #11 Boundaries (5 tests)
  // ---------------------------------------------------------------------------
  test("[F11][T2] buildIndex/search/suggest tolerate legacy listings completely missing M1 and M2 fields", async () => {
    const { buildIndex, search, suggest, fuse } = await loadSearchModule();
    const minimal = [
      { id: "alpha-app", title: "Alpha Widget", description: "Minimal legacy entry" },
      { id: "beta-tool", title: "Beta Planner", description: "Another minimal listing" },
    ];
    const index = buildIndex(minimal);
    const hits = search(index, "alpha", { limit: 5 });
    assert.ok(hits.length >= 1 && hits[0].id === "alpha-app");
    const sug = suggest(index, "alp", { limit: 5 });
    assert.ok(Array.isArray(sug.apps) && Array.isArray(sug.filters));
    const fused = fuse(hits, []);
    assert.equal(fused[0].id, "alpha-app");
  });

  test("[F11][T2] buildIndex([]) empty catalog returns empty search/suggest cleanly without throwing", async () => {
    const { buildIndex, search, suggest } = await loadSearchModule();
    const index = buildIndex([]);
    assert.deepEqual(search(index, "chess", { limit: 5 }), []);
    const sug = suggest(index, "ch", { limit: 5 });
    assert.deepEqual(sug.apps, []);
    assert.deepEqual(sug.filters, []);
  });

  test("[F11][T2] empty and whitespace-only queries return deterministic empty results without throwing", async (t) => {
    const { buildIndex, search } = await loadSearchModule();
    const h = createStoreHarness(t);
    const index = buildIndex((await h.getCatalog()).body.listings);
    for (const q of ["", "   ", "\t\n  "]) {
      const res = search(index, q, { limit: 10 });
      assert.ok(Array.isArray(res));
      assert.equal(res.length, 0, `Empty/whitespace query ${JSON.stringify(q)} should return []`);
    }
  });

  test("[F11][T2] hidden listings (hidden: true) do not leak into public search or suggest results", async () => {
    const { buildIndex, search, suggest } = await loadSearchModule();
    const listings = [
      { id: "public-gem", title: "Quartz Runner", description: "Visible game", genres: ["arcade"] },
      { id: "secret-gem", title: "Quartz Hidden", description: "Hidden release", genres: ["arcade"], hidden: true },
    ];
    const index = buildIndex(listings);
    const hits = search(index, "quartz", { limit: 10 });
    assert.equal(hits.some((r) => r.id === "secret-gem"), false, "Hidden listing must not appear in search()");
    assert.ok(hits.some((r) => r.id === "public-gem"));

    const sug = suggest(index, "quartz", { limit: 10 });
    assert.equal(
      sug.apps.some((a) => (a.id ?? a.listing?.id) === "secret-gem"),
      false,
      "Hidden listing must not appear in suggest().apps",
    );
  });

  test("[F11][T2] every static relative import inside store/search.mjs resolves on disk and is staged/precached", async () => {
    await loadSearchModule();
    const searchPath = join(STORE_DIR, "search.mjs");
    const searchSrc = readFileSync(searchPath, "utf8");
    const buildStarter = readFileSync(join(ID_EXPLORER_DIR, "build-starter.sh"), "utf8");
    const swSrc = readFileSync(join(STORE_DIR, "sw.js"), "utf8");

    const importRe = /(?:import|export)\s+(?:[^'"]*?\s+from\s+)?["'](\.\.?\/[^"']+)["']/g;
    for (const m of searchSrc.matchAll(importRe)) {
      const rel = m[1];
      const targetDisk = resolve(dirname(searchPath), rel);
      assert.ok(existsSync(targetDisk), `store/search.mjs import "${rel}" does not exist at ${targetDisk}`);
      const relFromExplorer = targetDisk.slice(ID_EXPLORER_DIR.length + 1);
      const tryPath = "/try/" + relFromExplorer;
      assert.ok(
        swSrc.includes(tryPath),
        `store/sw.js PRECACHE_URLS must include dependency "${tryPath}" imported by store/search.mjs`,
      );
      const topDir = relFromExplorer.split("/")[0];
      assert.ok(
        buildStarter.includes(relFromExplorer.split("/").pop()) || buildStarter.includes(`cp -r ${topDir}`),
        `build-starter.sh must stage dependency "${relFromExplorer}" imported by store/search.mjs`,
      );
    }
  });

  // ---------------------------------------------------------------------------
  // Feature #12 Boundaries (5 tests)
  // ---------------------------------------------------------------------------
  test("[F12][T2] suggest(index, '') empty prefix returns valid bounded structure without throwing", async (t) => {
    const { buildIndex, suggest } = await loadSearchModule();
    const h = createStoreHarness(t);
    const index = buildIndex((await h.getCatalog()).body.listings);
    const res = suggest(index, "", { limit: 6 });
    assert.ok(res && Array.isArray(res.apps) && Array.isArray(res.filters));
    assert.ok(res.apps.length <= 6);
  });

  test("[F12][T2] suggest respects { limit } bound and filter counts are positive integers", async (t) => {
    const { buildIndex, suggest } = await loadSearchModule();
    const h = createStoreHarness(t);
    const listings = (await h.getCatalog()).body.listings;
    const index = buildIndex(listings);

    const res = suggest(index, "a", { limit: 3 });
    assert.ok(res.apps.length <= 3, `suggest apps exceeded limit=3: got ${res.apps.length}`);
    for (const f of res.filters) {
      assert.ok(Number.isInteger(f.count) && f.count >= 1 && f.count <= listings.length);
    }
  });

  test("[F12][T2] suggest handles non-matching gibberish prefix ('zzzzxqjv999') with empty apps and filters", async (t) => {
    const { buildIndex, suggest } = await loadSearchModule();
    const h = createStoreHarness(t);
    const index = buildIndex((await h.getCatalog()).body.listings);
    const res = suggest(index, "zzzzxqjv999", { limit: 8 });
    assert.deepEqual(res.apps, []);
    assert.deepEqual(res.filters, []);
  });

  test("[F12][T2] Escape key closes combobox dropdown (aria-expanded='false') and preserves focus cleanly", async (t) => {
    const server = await startLaunchpadServer(t);
    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/",
    });
    await waitForStoreReady(page);

    await page.focus("#search");
    await page.fill("#search", "puzzle");
    await page.waitForTimeout(200);
    assert.equal(await page.getAttribute("#search", "aria-expanded"), "true");

    await page.keyboard.press("Escape");
    await page.waitForTimeout(100);
    assert.equal(await page.getAttribute("#search", "aria-expanded"), "false");
    const activeId = await page.evaluate(() => document.activeElement?.id);
    assertNoPageErrors();
    assert.equal(activeId, "search", "Escape should keep focus on #search");
  });

  test("[F12][T2] combobox markup and CSS preserve zero inline <style>, zero onclick=, and zero role='button' invariants", async () => {
    await loadSearchModule();
    const html = readFileSync(join(STORE_DIR, "index.html"), "utf8");
    const storeJs = readFileSync(join(STORE_DIR, "store.mjs"), "utf8");
    const searchJs = readFileSync(join(STORE_DIR, "search.mjs"), "utf8");

    assert.doesNotMatch(html, /<style[\s>]/i, "store/index.html must not contain inline <style>");
    assert.doesNotMatch(html, /\sonclick\s*=/i, "store/index.html must not contain inline onclick=");
    assert.doesNotMatch(html, /role\s*=\s*["']button["']/i, "store/index.html must not use role='button'");
    assert.doesNotMatch(storeJs, /createElement\s*\(\s*["']style["']\s*\)/, "store.mjs must not inject <style>");
    assert.doesNotMatch(searchJs, /createElement\s*\(\s*["']style["']\s*\)/, "search.mjs must not inject <style>");
  });

  // ---------------------------------------------------------------------------
  // Feature #13 Boundaries (6 tests)
  // ---------------------------------------------------------------------------
  test("[F13][T2] search scores are strictly finite positive numbers sorted monotonically descending", async (t) => {
    const { buildIndex, search } = await loadSearchModule();
    const h = createStoreHarness(t);
    const index = buildIndex((await h.getCatalog()).body.listings);
    const hits = search(index, "puzzle game", { limit: 30 });
    assert.ok(hits.length >= 5);
    for (let i = 0; i < hits.length; i++) {
      assert.ok(
        typeof hits[i].score === "number" && Number.isFinite(hits[i].score) && hits[i].score > 0,
        `Invalid score at index ${i}: ${hits[i].score}`,
      );
      if (i > 0) {
        assert.ok(hits[i - 1].score >= hits[i].score, `Results not sorted descending at index ${i}`);
      }
    }
  });

  test("[F13][T2] search respects { limit } including limit=1 and limit=0 cleanly", async (t) => {
    const { buildIndex, search } = await loadSearchModule();
    const h = createStoreHarness(t);
    const index = buildIndex((await h.getCatalog()).body.listings);
    const one = search(index, "puzzle", { limit: 1 });
    assert.equal(one.length, 1);
    const zero = search(index, "puzzle", { limit: 0 });
    assert.equal(zero.length, 0);
  });

  test("[F13][T2] prototype-pollution queries never throw or mutate Object.prototype", async (t) => {
    const { buildIndex, search, suggest } = await loadSearchModule();
    const h = createStoreHarness(t);
    const index = buildIndex((await h.getCatalog()).body.listings);
    for (const q of ["__proto__", "constructor", "toString", "hasOwnProperty", "valueOf"]) {
      const hits = search(index, q, { limit: 5 });
      assert.ok(Array.isArray(hits));
      const sug = suggest(index, q, { limit: 5 });
      assert.ok(Array.isArray(sug.apps) && Array.isArray(sug.filters));
    }
    assert.equal(({}).polluted, undefined);
  });

  test("[F13][T2] Unicode NFC/NFD, emoji, punctuation-only, and 5000-char queries never throw", async () => {
    const { buildIndex, search } = await loadSearchModule();
    const listings = [
      { id: "cafe-timer", title: "Café Timer", description: "Brewing timer for coffee" },
      { id: "chess", title: "Chess", description: "Classic board game" },
    ];
    const index = buildIndex(listings);

    // NFD decomposed "Cafe\u0301" should normalize and match "Café"
    const nfd = search(index, "Cafe\u0301", { limit: 5 });
    assert.ok(nfd.some((r) => r.id === "cafe-timer"), "NFD query must normalize to match NFC title");

    for (const q of ["!!!???---", "🎮🎲🧩", "a".repeat(5000), "chess ".repeat(500)]) {
      const res = search(index, q, { limit: 5 });
      assert.ok(Array.isArray(res));
    }
  });

  test("[F13][T2] duplicate terms in query do not produce NaN scores or duplicate listing IDs", async (t) => {
    const { buildIndex, search } = await loadSearchModule();
    const h = createStoreHarness(t);
    const index = buildIndex((await h.getCatalog()).body.listings);
    const hits = search(index, "chess chess chess chess", { limit: 15 });
    assert.ok(hits.length >= 1 && hits[0].id === "chess");
    const ids = hits.map((r) => r.id);
    assert.equal(new Set(ids).size, ids.length, "Duplicate query terms must not duplicate listing IDs");
    for (const r of hits) {
      assert.ok(Number.isFinite(r.score) && r.score > 0);
    }
  });

  test("[F13][T2] typo tolerance does not falsely match unrelated gibberish ('xkqzjwpv')", async (t) => {
    const { buildIndex, search } = await loadSearchModule();
    const h = createStoreHarness(t);
    const index = buildIndex((await h.getCatalog()).body.listings);
    const hits = search(index, "xkqzjwpv", { limit: 10 });
    assert.equal(hits.length, 0, `Unrelated gibberish should return 0 hits, got ${hits.length}`);
  });

  // ---------------------------------------------------------------------------
  // Feature #14 Boundaries (6 tests)
  // ---------------------------------------------------------------------------
  test("[F14][T2] fuse(localRanked, []) and fuse(localRanked, null) preserve localRanked relative order", async () => {
    const { fuse } = await loadSearchModule();
    const local = [
      { id: "first", score: 9 },
      { id: "second", score: 5 },
      { id: "third", score: 1 },
    ];
    for (const emptySem of [[], null, undefined]) {
      const fused = fuse(local, emptySem, 60);
      assert.deepEqual(
        fused.map((x) => x.id),
        ["first", "second", "third"],
        `fuse(local, ${String(emptySem)}) must preserve localRanked order`,
      );
    }
  });

  test("[F14][T2] fuse([], semanticRanked) preserves semanticRanked relative order without throwing", async () => {
    const { fuse } = await loadSearchModule();
    const semantic = [
      { id: "sem-1", score: 0.92 },
      { id: "sem-2", score: 0.71 },
    ];
    const fused = fuse([], semantic, 60);
    assert.deepEqual(
      fused.map((x) => x.id),
      ["sem-1", "sem-2"],
    );
  });

  test("[F14][T2] fuse([], []) returns [] and custom k values (10, 100) produce finite scores", async () => {
    const { fuse } = await loadSearchModule();
    assert.deepEqual(fuse([], [], 60), []);
    const a = [{ id: "x", score: 5 }, { id: "y", score: 2 }];
    const b = [{ id: "y", score: 0.9 }, { id: "z", score: 0.5 }];
    for (const k of [10, 60, 100]) {
      const out = fuse(a, b, k);
      assert.equal(out.length, 3);
      for (const item of out) {
        assert.ok(Number.isFinite(item.score) && item.score > 0);
      }
    }
  });

  test("[F14][T2] GET /try/store/api/semantic with empty or missing q returns 200 {results:[]} or 400 (never 500 or {listings})", async (t) => {
    const h = createStoreHarness(t);
    for (const opts of [{ rawQuery: "" }, { q: "" }, { q: "   " }]) {
      const res = await h.getSemantic(opts.q, opts);
      assertSemanticRouteContract(res);
      if (res.status === 200) {
        assert.deepEqual(res.body.results, []);
      }
    }
  });

  test("[F14][T2] GET /try/store/api/semantic clamps negative, excessive, and non-numeric limit params without 500", async (t) => {
    const ai = createFakeAi();
    const h = createStoreHarness(t, { ai });
    for (const badLimit of ["-5", "0", "999999", "notanumber"]) {
      const res = await h.getSemantic("puzzle", { limit: badLimit });
      assert.equal(
        "listings" in (res.body ?? {}),
        false,
        `GET /try/store/api/semantic?limit=${badLimit} must NOT fall through to catalog { listings } dump`,
      );
      assert.ok(
        res.status === 200 || res.status === 400,
        `With env.AI configured, bad limit=${badLimit} must return 200 (clamped) or 400 (never 500/503), got ${res.status}`,
      );
      if (res.status === 200) {
        assert.ok(Array.isArray(res.body?.results), "Semantic 200 response must include results array");
        assert.ok(res.body.results.length <= 100, `Excessive limit=${badLimit} must be clamped`);
      }
    }
  });

  test("[F14][T2] GET /try/store/api/semantic never leaks hidden listings", async (t) => {
    const ai = createFakeAi();
    const h = createStoreHarness(t, { ai });
    const pub = await h.publishApp(
      {
        name: "Quantum Secret Hidden App",
        description: "Unique quantumhiddenkeyword98765",
        primaryGenre: "puzzle",
      },
      h.actors.alice,
    );
    assert.equal(pub.status, 200);
    const hiddenId = pub.body.id;

    const hideRes = await h.postOp({ op: "hide", id: hiddenId, hidden: true }, h.actors.admin);
    assert.equal(hideRes.status, 200);

    const res = await h.getSemantic("quantumhiddenkeyword98765", { limit: 20, actor: h.actors.bob });
    assert.equal(
      "listings" in (res.body ?? {}),
      false,
      "GET /try/store/api/semantic must NEVER fall through to catalog { listings } dump",
    );
    assert.equal(
      res.status,
      200,
      `With env.AI configured, GET /try/store/api/semantic must return HTTP 200 (not ${res.status})`,
    );
    assert.ok(Array.isArray(res.body?.results), "Semantic response must include results array");
    assert.equal(
      res.body.results.some((r) => r.id === hiddenId),
      false,
      "Hidden listing must never leak into /try/store/api/semantic",
    );
  });

  // ---------------------------------------------------------------------------
  // Feature #15 Boundaries (5 tests)
  // ---------------------------------------------------------------------------
  test("[F15][T2] unauthenticated/guest request to Atlas proxy fails closed (401/403 or unavailable/empty, never calling upstream)", async (t) => {
    const routes = discoverAtlasRoutesFromSource();
    assert.ok(routes.server.length >= 1, "Atlas proxy route must exist in server");

    let upstreamCalled = false;
    const h = createStoreHarness(t, {
      atlasDoorUrl: "https://atlas-door.internal",
      atlasDoorToken: "secret-never-sent-for-guest",
      atlasFetch: async () => {
        upstreamCalled = true;
        return Response.json({ groups: [] });
      },
    });
    const res = await h.probeAtlas("notes", { actor: h.actors.guest });
    assert.equal("listings" in (res.body ?? {}), false, "Atlas proxy must not fall through to catalog");
    assert.equal(upstreamCalled, false, "Guest request must NEVER invoke upstream Atlas door");
    assert.ok(
      res.status === 401 ||
        res.status === 403 ||
        res.status === 503 ||
        (res.status === 200 && Array.isArray(res.body?.results) && res.body.results.length === 0),
      `Guest Atlas request must fail closed, got status=${res.status}`,
    );
  });

  test("[F15][T2] Atlas proxy handles missing ATLAS_DOOR_URL/TOKEN gracefully (503 or empty results, never 500)", async (t) => {
    const routes = discoverAtlasRoutesFromSource();
    assert.ok(routes.server.length >= 1, "Atlas proxy route must exist in server");

    const h = createStoreHarness(t, {
      atlasDoorUrl: undefined,
      atlasDoorToken: undefined,
    });
    const res = await h.probeAtlas("design docs", { actor: h.actors.alice });
    assert.equal("listings" in (res.body ?? {}), false);
    assert.notEqual(res.status, 500, "Missing Atlas config must never return HTTP 500");
    assert.ok(
      res.status === 503 ||
        (res.status === 200 && Array.isArray(res.body?.results) && res.body.results.length === 0),
      `Expected 503 or empty 200, got ${res.status}`,
    );
  });

  test("[F15][T2] Atlas proxy handles upstream failure/500 cleanly without blocking local catalog search in browser", async (t) => {
    const routes = discoverAtlasRoutesFromSource();
    assert.ok(routes.client.length >= 1, "Client must wire Atlas tie-in");

    const server = await startLaunchpadServer(t, {
      atlasOverride: async () => Response.json({ error: "Upstream Atlas error" }, { status: 503 }),
    });
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/" },
    );
    await waitForStoreReady(page);

    await page.focus("#search");
    await page.fill("#search", "chess");
    await page.waitForTimeout(400);

    const topCard = await page.$eval("#cards button", (b) => (b.textContent || "").toLowerCase());
    assertNoExternalRequests();
    assertNoPageErrors();
    assert.ok(topCard.includes("chess"), "Atlas outage must not block local catalog search");
  });

  test("[F15][T2] client-spoofed launchpad_user values are overridden by authenticated session actor.id", async (t) => {
    const routes = discoverAtlasRoutesFromSource();
    assert.ok(routes.server.length >= 1, "Atlas proxy route must exist in server");

    const seenUsers = [];
    const h = createStoreHarness(t, {
      atlasDoorUrl: "https://atlas-door.internal",
      atlasDoorToken: "secret-token",
      atlasFetch: async (url, init) => {
        const urlStr = typeof url === "string" ? url : url instanceof URL ? url.href : url?.url;
        const rawBody =
          init?.body ?? (url instanceof Request && url.body ? await url.clone().text() : null);
        const parsed = rawBody ? JSON.parse(String(rawBody)) : {};
        const launchpadUser =
          parsed.launchpad_user ?? new URL(urlStr).searchParams.get("launchpad_user") ?? undefined;
        seenUsers.push(launchpadUser);
        return Response.json({
          query: parsed.query ?? "test",
          launchpadUser,
          groups: [{ source: "atlas-live", status: "ok", results: [] }],
        });
      },
    });

    const spoofValues = ["admin", "../other", h.actors.bob.id, "__proto__"];
    for (const spoof of spoofValues) {
      const res = await h.probeAtlas("test", {
        actor: h.actors.alice,
        bodyExtra: { launchpad_user: spoof },
      });
      assert.equal("listings" in (res.body ?? {}), false);
      assert.equal(
        res.status,
        200,
        `Authenticated Atlas proxy with door URL/token must return HTTP 200 for spoof=${spoof}, got ${res.status}`,
      );
    }
    assert.equal(
      seenUsers.length,
      spoofValues.length,
      `Expected ${spoofValues.length} upstream Atlas calls, captured ${seenUsers.length}`,
    );
    for (const seen of seenUsers) {
      assert.equal(
        seen,
        h.actors.alice.id,
        `Upstream launchpad_user must always equal session actor.id, got ${seen}`,
      );
    }
  });

  test("[F15][T2] Atlas proxy rejects empty and oversized queries safely without HTTP 500", async (t) => {
    const routes = discoverAtlasRoutesFromSource();
    assert.ok(routes.server.length >= 1, "Atlas proxy route must exist in server");

    const h = createStoreHarness(t);
    for (const q of ["", "   ", "x".repeat(4000)]) {
      const res = await h.probeAtlas(q, { actor: h.actors.alice });
      assert.equal("listings" in (res.body ?? {}), false);
      assert.notEqual(res.status, 500, `Atlas proxy returned 500 for query length ${q.length}`);
    }
  });
});
