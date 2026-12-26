import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, describe, test } from "node:test";

import {
  ID_EXPLORER_DIR,
  STORE_DIR,
  closeSharedBrowser,
  createActors,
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
    "GET /try/store/api/semantic must NOT fall through to full catalog { listings } dump",
  );
  const valid =
    res.status === 503 ||
    (res.status === 200 && Array.isArray(res.body?.results));
  assert.ok(
    valid,
    `Expected 503 or 200 with { results: [] }, got status=${res.status} body=${JSON.stringify(res.body).slice(0, 200)}`,
  );
}

describe("Tier 1 — M3 Unified Search, Combobox, BM25, Semantic & Atlas (Features #11–#15)", () => {
  let browser;

  before(async () => {
    browser = await launchSharedBrowser();
  });

  after(async () => {
    await closeSharedBrowser(browser);
  });

  // ---------------------------------------------------------------------------
  // Feature #11: Unified Search Box (5 tests)
  // ---------------------------------------------------------------------------
  test("[F11][T1] store/search.mjs exists and exports buildIndex, search, suggest, fuse", async () => {
    const mod = await loadSearchModule();
    assert.equal(typeof mod.buildIndex, "function");
    assert.equal(typeof mod.search, "function");
    assert.equal(typeof mod.suggest, "function");
    assert.equal(typeof mod.fuse, "function");
  });

  test("[F11][T1] buildIndex + search indexes and queries the full live catalog from GET /try/store/api", async (t) => {
    const { buildIndex, search } = await loadSearchModule();
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    assert.ok(body.listings.length >= 380);

    const index = buildIndex(body.listings);
    const results = search(index, "chess", { limit: 10 });
    assert.ok(Array.isArray(results) && results.length >= 1);
    assert.equal(results[0].id, "chess");
    assert.ok(typeof results[0].score === "number" && Number.isFinite(results[0].score));
    assert.equal(results[0].listing?.id, "chess");
  });

  test("[F11][T1] headless Chromium header #search and directory #directory-search produce consistent top ranking", async (t) => {
    await loadSearchModule();
    const server = await startLaunchpadServer(t);
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/" },
    );
    await waitForStoreReady(page);

    await page.fill("#search", "sokoban");
    await page.waitForTimeout(150);
    const headerExact = await page.$$eval("#cards button", (els) =>
      els.slice(0, 5).map((b) => (b.textContent || "").trim().toLowerCase()),
    );

    // 1-edit typo query ('sokobon') proves both inputs share the unified BM25/typo ranker (legacy matches() fails it).
    await page.fill("#search", "sokobon");
    await page.waitForTimeout(150);
    const headerTypo = await page.$$eval("#cards button", (els) =>
      els.slice(0, 5).map((b) => (b.textContent || "").trim().toLowerCase()),
    );

    await page.click("#all-apps");
    await page.waitForSelector("#directory[open]");
    await page.fill("#directory-search", "sokoban");
    await page.waitForTimeout(150);
    const dirExact = await page.$$eval("#directory-list li", (els) =>
      els.slice(0, 5).map((li) => (li.textContent || "").trim().toLowerCase()),
    );

    await page.fill("#directory-search", "sokobon");
    await page.waitForTimeout(150);
    const dirTypo = await page.$$eval("#directory-list li", (els) =>
      els.slice(0, 5).map((li) => (li.textContent || "").trim().toLowerCase()),
    );

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.ok(headerExact.length >= 1 && headerExact[0].includes("sokoban"), `Header exact top hit should be Sokoban: ${JSON.stringify(headerExact)}`);
    assert.ok(dirExact.length >= 1 && dirExact[0].includes("sokoban"), `Directory exact top hit should be Sokoban: ${JSON.stringify(dirExact)}`);
    assert.ok(headerTypo.length >= 1 && headerTypo[0].includes("sokoban"), `Header typo ('sokobon') top hit should be Sokoban: ${JSON.stringify(headerTypo)}`);
    assert.ok(dirTypo.length >= 1 && dirTypo[0].includes("sokoban"), `Directory typo ('sokobon') top hit should match unified ranker (Sokoban): ${JSON.stringify(dirTypo)}`);
  });

  test("[F11][T1] store/search.mjs is staged in build-starter.sh and precached in store/sw.js with bumped SHELL_CACHE (>= v11)", async () => {
    await loadSearchModule();
    const buildStarter = readFileSync(join(ID_EXPLORER_DIR, "build-starter.sh"), "utf8");
    const swSrc = readFileSync(join(STORE_DIR, "sw.js"), "utf8");

    assert.match(buildStarter, /search\.mjs/, "build-starter.sh must stage store/search.mjs");
    assert.match(swSrc, /\/try\/store\/search\.mjs/, "store/sw.js PRECACHE_URLS must include /try/store/search.mjs");

    const verMatch = swSrc.match(/SHELL_CACHE\s*=\s*["']id-launchpad-shell-v(\d+)["']/);
    assert.ok(verMatch, "store/sw.js must define SHELL_CACHE version");
    assert.ok(
      Number(verMatch[1]) >= 11,
      `store/sw.js SHELL_CACHE must be bumped to >= v11, found v${verMatch[1]}`,
    );
  });

  test("[F11][T1] typing in header #search filters #cards and clearing restores full catalog", async (t) => {
    await loadSearchModule();
    const server = await startLaunchpadServer(t);
    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/",
    });
    await waitForStoreReady(page);

    const initialCount = await page.locator("#cards button").count();
    await page.fill("#search", "trip-cost");
    await page.waitForTimeout(150);
    const filteredCount = await page.locator("#cards button").count();
    assert.ok(filteredCount >= 1 && filteredCount < initialCount);

    await page.fill("#search", "");
    await page.waitForTimeout(150);
    const restoredCount = await page.locator("#cards button").count();
    assertNoPageErrors();
    assert.equal(restoredCount, initialCount);
  });

  // ---------------------------------------------------------------------------
  // Feature #12: Autocomplete Dropdown (5 tests)
  // ---------------------------------------------------------------------------
  test("[F12][T1] suggest(index, prefix, {limit}) returns { apps, filters } with valid filter { kind, value, count }", async (t) => {
    const { buildIndex, suggest } = await loadSearchModule();
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    const index = buildIndex(body.listings);

    const res = suggest(index, "puz", { limit: 8 });
    assert.ok(res && typeof res === "object");
    assert.ok(Array.isArray(res.apps), "suggest().apps must be an array");
    assert.ok(Array.isArray(res.filters), "suggest().filters must be an array");
    assert.ok(res.apps.length >= 1, "suggest('puz') should return at least 1 app");
    assert.ok(res.filters.length >= 1, "suggest('puz') should return at least 1 matching filter (e.g. puzzle genre)");

    for (const app of res.apps) {
      const id = app.id ?? app.listing?.id;
      assert.equal(typeof id, "string");
    }
    for (const f of res.filters) {
      assert.equal(typeof f.kind, "string");
      assert.equal(typeof f.value, "string");
      assert.ok(Number.isInteger(f.count) && f.count >= 1, `Filter count must be int >=1: ${JSON.stringify(f)}`);
    }
  });

  test("[F12][T1] headless Chromium #search exposes WAI-ARIA combobox attributes linked to a role='listbox'", async (t) => {
    const server = await startLaunchpadServer(t);
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/" },
    );
    await waitForStoreReady(page);

    const aria = await page.evaluate(() => {
      const input = document.querySelector("#search");
      if (!input) return null;
      const controlsId = input.getAttribute("aria-controls");
      const popup = controlsId ? document.getElementById(controlsId) : null;
      const listbox = popup?.getAttribute("role") === "listbox"
        ? popup
        : popup?.querySelector('[role="listbox"]') || document.querySelector('[role="listbox"]');
      return {
        role: input.getAttribute("role"),
        ariaExpanded: input.getAttribute("aria-expanded"),
        ariaControls: controlsId,
        hasListbox: Boolean(listbox),
      };
    });

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.equal(aria?.role, "combobox", '#search must have role="combobox"');
    assert.ok(
      aria?.ariaExpanded === "false" || aria?.ariaExpanded === "true",
      "#search must expose aria-expanded",
    );
    assert.ok(aria?.ariaControls, "#search must expose aria-controls pointing to dropdown");
    assert.equal(aria?.hasListbox, true, "Combobox must control a role='listbox' popup");
  });

  test("[F12][T1] typing in #search opens autocomplete dropdown displaying Apps and Filters sections", async (t) => {
    const server = await startLaunchpadServer(t);
    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/",
    });
    await waitForStoreReady(page);

    await page.focus("#search");
    await page.fill("#search", "puz");
    await page.waitForTimeout(200);

    const state = await page.evaluate(() => {
      const input = document.querySelector("#search");
      const controlsId = input?.getAttribute("aria-controls");
      const popup = controlsId ? document.getElementById(controlsId) : null;
      if (!popup) return { open: false };
      const rect = popup.getBoundingClientRect();
      const options = popup.querySelectorAll('[role="option"]');
      return {
        expanded: input.getAttribute("aria-expanded"),
        visible: rect.width > 0 && rect.height > 0 && !popup.hidden,
        optionCount: options.length,
        text: (popup.textContent || "").trim(),
      };
    });

    assertNoPageErrors();
    assert.equal(state.expanded, "true", "Typing in #search should set aria-expanded='true'");
    assert.equal(state.visible, true, "Autocomplete dropdown popup must be visible");
    assert.ok(state.optionCount >= 2, `Expected >=2 selectable options in dropdown, got ${state.optionCount}`);
    assert.match(state.text, /app|puzzle/i);
  });

  test("[F12][T1] keyboard ArrowDown / ArrowUp / Enter / Escape navigates, selects, and dismisses the combobox", async (t) => {
    const server = await startLaunchpadServer(t);
    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/",
    });
    await waitForStoreReady(page);

    const readActiveOption = () =>
      page.evaluate(() => {
        const input = document.querySelector("#search");
        const controlsId = input?.getAttribute("aria-controls");
        const popup = controlsId ? document.getElementById(controlsId) : null;
        const options = Array.from(popup ? popup.querySelectorAll('[role="option"]') : []);
        const activeId = input?.getAttribute("aria-activedescendant") || "";
        const selectedIdx = options.findIndex(
          (o) => o.getAttribute("aria-selected") === "true" || (activeId && o.id === activeId),
        );
        const activeEl = selectedIdx >= 0 ? options[selectedIdx] : activeId ? document.getElementById(activeId) : null;
        return {
          optionCount: options.length,
          activeId,
          selectedIdx,
          activeText: (activeEl?.textContent || "").trim(),
          hasSelectedOption: Boolean(activeId || selectedIdx >= 0),
        };
      });

    await page.focus("#search");
    await page.fill("#search", "puz");
    await page.waitForTimeout(200);

    const expandedBefore = await page.getAttribute("#search", "aria-expanded");
    assert.equal(expandedBefore, "true", "Combobox must expand on input");

    // ArrowDown highlights first option
    await page.keyboard.press("ArrowDown");
    await page.waitForTimeout(80);
    const firstActive = await readActiveOption();
    assert.equal(
      firstActive.hasSelectedOption,
      true,
      "ArrowDown must highlight an option via aria-activedescendant or aria-selected='true'",
    );
    assert.ok(firstActive.optionCount >= 2, `Expected >=2 combobox options for 'puz', got ${firstActive.optionCount}`);

    // Second ArrowDown advances highlight to a distinct option
    await page.keyboard.press("ArrowDown");
    await page.waitForTimeout(80);
    const secondActive = await readActiveOption();
    assert.equal(secondActive.hasSelectedOption, true, "Second ArrowDown must keep an option highlighted");
    assert.ok(
      secondActive.selectedIdx !== firstActive.selectedIdx ||
        secondActive.activeId !== firstActive.activeId ||
        secondActive.activeText !== firstActive.activeText,
      `Second ArrowDown must advance active option (first=${JSON.stringify(firstActive)}, second=${JSON.stringify(secondActive)})`,
    );

    // ArrowUp moves highlight back to the previous option
    await page.keyboard.press("ArrowUp");
    await page.waitForTimeout(80);
    const backActive = await readActiveOption();
    assert.equal(backActive.hasSelectedOption, true, "ArrowUp must keep an option highlighted");
    assert.ok(
      backActive.selectedIdx === firstActive.selectedIdx ||
        (firstActive.activeId && backActive.activeId === firstActive.activeId) ||
        backActive.activeText === firstActive.activeText,
      `ArrowUp must move highlight back to first option (first=${JSON.stringify(firstActive)}, afterUp=${JSON.stringify(backActive)})`,
    );

    // Escape dismisses open dropdown
    await page.keyboard.press("Escape");
    await page.waitForTimeout(80);
    const expandedAfterEsc = await page.getAttribute("#search", "aria-expanded");
    assert.equal(expandedAfterEsc, "false", "Escape must collapse combobox (aria-expanded='false')");

    // Re-open on 'sokoban', navigate with ArrowDown, and press Enter to select
    await page.fill("#search", "sokoban");
    await page.waitForTimeout(200);
    assert.equal(await page.getAttribute("#search", "aria-expanded"), "true");
    await page.keyboard.press("ArrowDown");
    await page.waitForTimeout(80);
    const chosenBeforeEnter = await readActiveOption();
    assert.equal(chosenBeforeEnter.hasSelectedOption, true, "ArrowDown must highlight an option before Enter");

    await page.keyboard.press("Enter");
    await page.waitForTimeout(200);
    const afterEnter = await page.evaluate(() => ({
      expanded: document.querySelector("#search")?.getAttribute("aria-expanded"),
      title: (document.querySelector("#title")?.textContent || "").trim(),
      href: location.href,
      playerOpen: Boolean(document.querySelector("#player")?.open),
    }));

    assertNoPageErrors();
    assert.ok(
      afterEnter.expanded === "false" ||
        afterEnter.playerOpen ||
        /sokoban/i.test(afterEnter.title) ||
        afterEnter.href.includes("sokoban"),
      `Enter on highlighted combobox option must select/activate or collapse dropdown, got ${JSON.stringify(afterEnter)}`,
    );
  });

  test("[F12][T1] id: shortcut in #search is preserved alongside combobox", async (t) => {
    await loadSearchModule();
    const server = await startLaunchpadServer(t);
    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/?id=sokoban",
    });
    await waitForStoreReady(page);

    const initialCount = await page.locator("#cards button").count();
    await page.focus("#search");
    await page.fill("#search", "id:chess");
    await page.waitForTimeout(150);

    // Typing id: must NOT zero out the catalog cards via normal text search.
    const countWhileIdPrefix = await page.locator("#cards button").count();
    assert.equal(
      countWhileIdPrefix,
      initialCount,
      "Typing id: prefix should preserve id: shortcut behavior without filtering catalog away",
    );

    await page.keyboard.press("Enter");
    await page
      .waitForFunction(
        () => {
          const resolver = document.querySelector("#link-resolver");
          const title = (document.querySelector("#title")?.textContent || "").trim();
          return (
            Boolean(resolver && resolver.open) ||
            /chess/i.test(title) ||
            new URL(location.href).searchParams.get("id") === "chess"
          );
        },
        { timeout: 1500 },
      )
      .catch(() => {});

    const resolvedState = await page.evaluate(() => {
      const resolver = document.querySelector("#link-resolver");
      return {
        resolverOpen: Boolean(resolver && resolver.open),
        resolverText: (resolver?.textContent || "").trim(),
        title: (document.querySelector("#title")?.textContent || "").trim(),
        href: location.href,
      };
    });

    assertNoPageErrors();
    const activatedChess =
      (resolvedState.resolverOpen && /chess/i.test(resolvedState.resolverText)) ||
      /chess/i.test(resolvedState.title) ||
      new URL(resolvedState.href).searchParams.get("id") === "chess";
    assert.equal(
      activatedChess,
      true,
      `Pressing Enter on "id:chess" must resolve Chess via ID link resolver or detail view, got ${JSON.stringify(resolvedState)}`,
    );
  });

  // ---------------------------------------------------------------------------
  // Feature #13: BM25 Ranking (6 tests)
  // ---------------------------------------------------------------------------
  test("[F13][T1] exact ID query pins the matching app to rank 1 across diverse apps", async (t) => {
    const { buildIndex, search } = await loadSearchModule();
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    const index = buildIndex(body.listings);

    for (const targetId of ["chess", "trip-cost", "abyss-ledger", "driftline", "sokoban"]) {
      const results = search(index, targetId, { limit: 10 });
      assert.ok(results.length >= 1, `Expected search('${targetId}') to return results`);
      assert.equal(results[0].id, targetId, `Exact ID "${targetId}" must be pinned to rank 1`);
    }
  });

  test("[F13][T1] exact title query (case-insensitive) pins the matching app to rank 1", async (t) => {
    const { buildIndex, search } = await loadSearchModule();
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    const index = buildIndex(body.listings);

    for (const id of ["trip-cost", "bill-split", "abyss-ledger"]) {
      const target = body.listings.find((x) => x.id === id);
      assert.ok(target?.title);
      const results = search(index, target.title.toUpperCase(), { limit: 10 });
      assert.ok(results.length >= 1);
      assert.equal(results[0].id, id, `Exact title "${target.title}" must pin ${id} to rank 1`);
    }
  });

  test("[F13][T1] BM25 field weighting ranks title matches strictly above description-only matches", async () => {
    const { buildIndex, search } = await loadSearchModule();
    const synthetic = [
      {
        id: "body-match",
        title: "General Helper",
        description: "A helper utility mentioning nebula and starlight constellations",
        genres: ["utility"],
        tags: [],
      },
      {
        id: "title-match",
        title: "Nebula Planner",
        description: "Organize projects smoothly",
        genres: ["utility"],
        tags: [],
      },
    ];
    const index = buildIndex(synthetic);
    const results = search(index, "nebula", { limit: 5 });
    assert.equal(results.length, 2);
    assert.equal(results[0].id, "title-match", "Title match must outrank description-only match");
    assert.ok(results[0].score > results[1].score);
  });

  test("[F13][T1] prefix matching retrieves intended apps for partial prefixes ('drif', 'soko', 'abyss')", async (t) => {
    const { buildIndex, search } = await loadSearchModule();
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    const index = buildIndex(body.listings);

    for (const [prefix, expectedId] of [
      ["drif", "driftline"],
      ["soko", "sokoban"],
      ["abyss", "abyss-ledger"],
    ]) {
      const results = search(index, prefix, { limit: 10 });
      assert.ok(
        results.some((r) => r.id === expectedId),
        `Prefix "${prefix}" should retrieve ${expectedId}, got [${results.map((r) => r.id).join(", ")}]`,
      );
    }
  });

  test("[F13][T1] 1-edit typo tolerance on 4+ char terms retrieves intended apps ('sokobon', 'drftline', 'roguelke')", async (t) => {
    const { buildIndex, search } = await loadSearchModule();
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    const index = buildIndex(body.listings);

    // Single-token Levenshtein-1 typos (distance 1 under both standard Levenshtein & Damerau-Levenshtein, no exact-token masking).
    for (const [typo, predicate, label] of [
      ["sokobon", (r) => r.id === "sokoban", "sokoban"],
      ["drftline", (r) => r.id === "driftline", "driftline"],
      [
        "roguelke",
        (r) => r.id === "abyss-ledger" || (Array.isArray(r.listing?.genres) && r.listing.genres.includes("roguelike")),
        "roguelike app",
      ],
    ]) {
      const results = search(index, typo, { limit: 20 });
      assert.ok(
        results.some(predicate),
        `1-edit typo query "${typo}" should retrieve ${label}, got [${results.slice(0, 8).map((r) => r.id).join(", ")}]`,
      );
    }
  });

  test("[F13][T1] zero recall regression vs legacy matches() on multi-word, mechanic, and domain queries", async (t) => {
    const { buildIndex, search } = await loadSearchModule();
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    const index = buildIndex(body.listings);

    const cases = [
      ["bill split", "bill-split"],
      ["ghost", "abyss-ledger"],
      ["roguelike", "abyss-ledger"],
      ["fuel", "trip-cost"],
    ];
    for (const [query, expectedId] of cases) {
      const results = search(index, query, { limit: 50 });
      assert.ok(
        results.some((r) => r.id === expectedId),
        `Query "${query}" must preserve recall for ${expectedId}`,
      );
    }
  });

  // ---------------------------------------------------------------------------
  // Feature #14: Embedding Search (5 tests)
  // ---------------------------------------------------------------------------
  test("[F14][T1] GET /try/store/api/semantic dispatches cleanly (503 or 200 {results}, NEVER raw {listings} dump)", async (t) => {
    const h = createStoreHarness(t);
    const res = await h.getSemantic("puzzle game", { limit: 5 });
    assertSemanticRouteContract(res);
  });

  test("[F14][T1] fuse(localRanked, semanticRanked, k=60) promotes consensus hits above single-list hits", async () => {
    const { fuse } = await loadSearchModule();
    const local = [
      { id: "only-local", score: 10 },
      { id: "consensus", score: 8 },
      { id: "low-local", score: 2 },
    ];
    const semantic = [
      { id: "only-semantic", score: 0.95 },
      { id: "consensus", score: 0.91 },
      { id: "low-semantic", score: 0.4 },
    ];
    const fused = fuse(local, semantic, 60);
    assert.ok(Array.isArray(fused) && fused.length >= 4);
    assert.equal(
      fused[0].id,
      "consensus",
      `RRF fuse() must rank consensus hit first, got [${fused.map((x) => x.id).join(", ")}]`,
    );
  });

  test("[F14][T1] fuse(localRanked, semanticRanked) deduplicates IDs and sorts monotonically descending", async () => {
    const { fuse } = await loadSearchModule();
    const local = [
      { id: "a", score: 5 },
      { id: "b", score: 4 },
      { id: "c", score: 3 },
    ];
    const semantic = [
      { id: "b", score: 0.9 },
      { id: "d", score: 0.8 },
      { id: "a", score: 0.7 },
    ];
    const fused = fuse(local, semantic, 60);
    const ids = fused.map((x) => x.id);
    assert.equal(new Set(ids).size, ids.length, "fuse() must deduplicate IDs");
    for (let i = 1; i < fused.length; i++) {
      assert.ok(
        Number.isFinite(fused[i - 1].score) && Number.isFinite(fused[i].score),
        "fuse() scores must be finite",
      );
      assert.ok(fused[i - 1].score >= fused[i].score, "fuse() output must be sorted descending");
    }
  });

  test("[F14][T1] GET /try/store/api/semantic with mocked Workers AI returns sorted { results: [{ id, score }] } bounded by limit", async (t) => {
    const ai = createFakeAi();
    const h = createStoreHarness(t, { ai });
    const res = await h.getSemantic("road trip fuel mileage", { limit: 5 });
    assert.equal(
      "listings" in (res.body ?? {}),
      false,
      "GET /try/store/api/semantic must NOT fall through to full catalog { listings } dump",
    );
    assert.equal(
      res.status,
      200,
      `With env.AI configured, GET /try/store/api/semantic must return HTTP 200 (not ${res.status}): ${JSON.stringify(res.body).slice(0, 200)}`,
    );
    assert.ok(Array.isArray(res.body?.results), "Semantic response must contain results array");
    assert.ok(
      res.body.results.length >= 1 && res.body.results.length <= 5,
      `Expected 1..5 semantic results with mocked AI, got ${res.body.results.length}`,
    );
    for (let i = 0; i < res.body.results.length; i++) {
      const item = res.body.results[i];
      assert.equal(typeof item.id, "string");
      assert.ok(typeof item.score === "number" && Number.isFinite(item.score));
      if (i > 0) {
        assert.ok(res.body.results[i - 1].score >= item.score);
      }
    }
  });

  test("[F14][T1] client silently falls back to local BM25 search when /try/store/api/semantic returns 503", async (t) => {
    await loadSearchModule();
    const server = await startLaunchpadServer(t, {
      semanticOverride: async () =>
        Response.json({ error: "Semantic search unavailable" }, { status: 503 }),
    });
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/" },
    );
    await waitForStoreReady(page);

    await page.fill("#search", "chess");
    await page.waitForTimeout(350);

    const topCard = await page.$eval("#cards button", (b) => (b.textContent || "").toLowerCase());
    const noticeText = await page.$eval("#notice", (el) => (el.textContent || "").trim());

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.ok(topCard.includes("chess"), `Local fallback must still return chess, got: ${topCard}`);
    assert.doesNotMatch(noticeText, /error|503|failed|unavailable/i, "503 semantic fallback must be silent");
  });

  // ---------------------------------------------------------------------------
  // Feature #15: Atlas Tie-In (5 tests)
  // ---------------------------------------------------------------------------
  test("[F15][T1] same-origin Atlas proxy route exists in server source and matches client fetch path", () => {
    const routes = discoverAtlasRoutesFromSource();
    assert.ok(
      routes.server.length >= 1,
      "Expected same-origin Atlas proxy route (/try/store/api/atlas or /try/store/atlas) in src/store.mjs or src/public.ts",
    );
    assert.ok(
      routes.client.length >= 1,
      "Expected client store/store.mjs to call same-origin Atlas proxy route",
    );
    const shared = routes.client.filter((r) => routes.server.includes(r));
    assert.ok(
      shared.length >= 1,
      `Client Atlas route(s) ${JSON.stringify(routes.client)} must match server route(s) ${JSON.stringify(routes.server)}`,
    );
  });

  test("[F15][T1] authenticated request to Atlas proxy derives launchpad_user from session actor.id", async (t) => {
    const routes = discoverAtlasRoutesFromSource();
    assert.ok(routes.server.length >= 1, "Atlas proxy route must exist in server");

    const capturedUpstream = [];
    const atlasFetch = async (url, init) => {
      const urlStr = typeof url === "string" ? url : url instanceof URL ? url.href : url?.url;
      const rawBody =
        init?.body ?? (url instanceof Request && url.body ? await url.clone().text() : null);
      const body = rawBody ? JSON.parse(String(rawBody)) : null;
      const launchpadUser =
        body?.launchpad_user ?? new URL(urlStr).searchParams.get("launchpad_user") ?? undefined;
      capturedUpstream.push({ url: urlStr, headers: init?.headers, body, launchpadUser });
      return Response.json({
        query: body?.query ?? "notes",
        launchpadUser,
        groups: [
          {
            source: "atlas-live",
            status: "ok",
            results: [{ id: "note-1", title: "My Architecture Note", url: "/try/graph/" }],
          },
        ],
      });
    };

    const h = createStoreHarness(t, {
      atlasDoorUrl: "https://atlas-door.internal",
      atlasDoorToken: "test-secret-token-never-leak",
      atlasFetch,
    });
    const res = await h.probeAtlas("architecture", {
      actor: h.actors.alice,
      bodyExtra: { launchpad_user: "spoofed-other-user" },
    });

    assert.equal(
      "listings" in (res.body ?? {}),
      false,
      "Atlas proxy route must NOT fall through to catalog { listings }",
    );
    assert.equal(
      res.status,
      200,
      `Authenticated Atlas proxy with configured door URL/token must return HTTP 200 (not ${res.status}): ${JSON.stringify(res.body).slice(0, 200)}`,
    );
    assert.ok(
      capturedUpstream.length >= 1,
      "Authenticated Atlas proxy must invoke upstream Atlas door",
    );
    assert.equal(
      capturedUpstream[0].launchpadUser,
      h.actors.alice.id,
      "Atlas proxy must derive launchpad_user strictly from authenticated session actor.id",
    );
    assert.equal(
      JSON.stringify(res.body).includes("test-secret-token-never-leak"),
      false,
      "Atlas proxy response must never leak door token",
    );
  });

  test("[F15][T1] headless Chromium signed-in combobox renders Atlas section when proxy returns results", async (t) => {
    const routes = discoverAtlasRoutesFromSource();
    assert.ok(routes.client.length >= 1, "Client must wire Atlas proxy route");

    const server = await startLaunchpadServer(t, {
      atlasOverride: async () =>
        Response.json({
          results: [
            { id: "atlas-note-1", title: "Launchpad Roadmap Note", snippet: "Catalog search design", url: "/try/graph/" },
          ],
          groups: [
            {
              source: "atlas-live",
              status: "ok",
              results: [
                { id: "atlas-note-1", title: "Launchpad Roadmap Note", snippet: "Catalog search design", url: "/try/graph/" },
              ],
            },
          ],
        }),
    });

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/" },
    );
    await waitForStoreReady(page);

    await page.focus("#search");
    await page.fill("#search", "roadmap");
    await page.waitForTimeout(500);

    const atlasState = await page.evaluate(() => {
      const input = document.querySelector("#search");
      const controlsId = input?.getAttribute("aria-controls");
      const popup = controlsId ? document.getElementById(controlsId) : null;
      const text = (popup?.textContent || "").trim();
      return { text, hasAtlasHit: /atlas|launchpad roadmap note/i.test(text) };
    });

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.equal(
      atlasState.hasAtlasHit,
      true,
      `Signed-in combobox should surface Atlas section/results, got popup text: ${atlasState.text}`,
    );
  });

  test("[F15][T1] guest/unauthenticated user sees Atlas section gracefully hidden in combobox UI", async (t) => {
    const routes = discoverAtlasRoutesFromSource();
    assert.ok(routes.client.length >= 1, "Client must wire Atlas feature");

    const actors = createActors();
    let atlasCallsByGuest = 0;
    const server = await startLaunchpadServer(t, {
      actor: actors.guest,
      atlasOverride: async () => {
        atlasCallsByGuest += 1;
        return Response.json({ error: "Sign in required" }, { status: 401 });
      },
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
    await page.waitForTimeout(450);

    const popupText = await page.evaluate(() => {
      const input = document.querySelector("#search");
      const controlsId = input?.getAttribute("aria-controls");
      const popup = controlsId ? document.getElementById(controlsId) : null;
      if (!popup) return "";
      const walker = document.createTreeWalker(popup, NodeFilter.SHOW_TEXT);
      const parts = [];
      let node;
      while ((node = walker.nextNode())) {
        const p = node.parentElement;
        if (!p) continue;
        const style = getComputedStyle(p);
        if (style.display === "none" || style.visibility === "hidden") continue;
        const chunk = (node.textContent || "").replace(/\s+/g, " ").trim();
        if (chunk) parts.push(chunk);
      }
      return parts.join(" ");
    });

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.doesNotMatch(
      popupText,
      /\bAtlas\b/i,
      `Atlas section must stay hidden for guests, got popup text: ${popupText}`,
    );
    assert.ok(atlasCallsByGuest <= 1, "Guest should not repeatedly hammer Atlas proxy");
  });

  test("[F15][T1] browser client code never embeds or exposes Atlas door bearer secrets", async () => {
    await loadSearchModule();
    const routes = discoverAtlasRoutesFromSource();
    assert.ok(routes.client.length >= 1, "Client must implement Atlas tie-in");

    const storeClient = readFileSync(join(STORE_DIR, "store.mjs"), "utf8");
    const searchClient = readFileSync(join(STORE_DIR, "search.mjs"), "utf8");
    for (const [name, src] of [
      ["store/store.mjs", storeClient],
      ["store/search.mjs", searchClient],
    ]) {
      assert.doesNotMatch(src, /ATLAS_DOOR_TOKEN/, `${name} must never reference ATLAS_DOOR_TOKEN`);
      assert.doesNotMatch(src, /pm-search-door|workers\.dev/, `${name} must call same-origin proxy, never upstream worker directly`);
    }
  });
});
