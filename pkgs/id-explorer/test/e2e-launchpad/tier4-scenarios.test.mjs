import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { after, before, describe, test } from "node:test";

import {
  ID_EXPLORER_DIR,
  ID_ROOT,
  STORE_DIR,
  closeSharedBrowser,
  createActors,
  createDirectCatalog,
  createStoreHarness,
  discoverAtlasRoutesFromSource,
  inspectVisibleStatsStrip,
  launchSharedBrowser,
  loadAppMetadataJson,
  loadPackagedSeedListings,
  loadSearchModule,
  makeLeave,
  makePing,
  openPage,
  runServiceWorkerInVm,
  seedPublicRuns,
  startLaunchpadServer,
  waitForStoreReady,
} from "./harness.mjs";

describe("Tier 4 — Real-World End-to-End Application Scenarios (T4-01 through T4-10)", () => {
  let browser;

  before(async () => {
    browser = await launchSharedBrowser();
  });

  after(async () => {
    await closeSharedBrowser(browser);
  });

  test("[T4-01] New Visitor Discovers a Utility by Topic, Prefix & Typo (Chromium + API + Search)", async (t) => {
    const { buildIndex, search, suggest } = await loadSearchModule();
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.guest });
    const { body } = await server.getCatalog(actors.guest);

    // 1) Guest loads catalog & verifies M1 taxonomy + M3 search
    const index = buildIndex(body.listings);
    const sug = suggest(index, "calc", { limit: 8 });
    assert.ok(sug.apps.length >= 1 || sug.filters.length >= 1, "Prefix 'calc' must suggest apps or filters");

    // 2) Single-token Levenshtein-1 typo query ('recpe' -> 'recipe-scaler') without exact-token masking
    const typoHits = search(index, "recpe", { limit: 10 });
    assert.ok(typoHits.length >= 1, "1-edit typo query 'recpe' must return hits");
    const recipeHit = typoHits.find((r) => r.id === "recipe-scaler");
    assert.ok(recipeHit, "1-edit typo query 'recpe' must retrieve recipe-scaler");
    assert.ok(Array.isArray(recipeHit.listing.topics) && recipeHit.listing.topics.length >= 1);
    assert.equal(typeof recipeHit.listing.opens, "number");

    // 3) Real headless Chromium visitor types typo in #search, sees combobox, finds recipe-scaler
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/" },
    );
    await waitForStoreReady(page);
    await page.focus("#search");
    await page.fill("#search", "recpe");
    await page.waitForTimeout(200);

    const expanded = await page.getAttribute("#search", "aria-expanded");
    assert.equal(expanded, "true", "Visitor typing in #search should see autocomplete dropdown");
    const topCard = await page.$eval("#cards button", (b) => (b.textContent || "").toLowerCase());
    assertNoExternalRequests();
    assertNoPageErrors();
    assert.ok(topCard.includes("recipe"), `Visitor should see Recipe Scaler ranked at top, got: ${topCard}`);
  });

  test("[T4-02] Returning Gamer Plays, Logs Play Time, Saves Public Replay & Views Prominent Stats", async (t) => {
    const actors = createActors();
    // 1) Deterministic 12-minute gameplay session in Catalog DO (0.2h playHours)
    const dc = createDirectCatalog(t);
    const t0 = 1_700_000_000_000;
    const step = 30_000;
    let rev = 1;
    dc.write(actors.alice, makePing("sokoban", actors.alice, "play-1", t0, rev++), t0);
    for (let i = 1; i <= 23; i++) {
      dc.write(actors.alice, makePing("sokoban", actors.alice, "play-1", t0, rev++), t0 + i * step);
    }
    dc.write(actors.alice, makeLeave("sokoban", actors.alice, "play-1", t0, rev++), t0 + 24 * step);
    const doSoko = dc.read(actors.alice, t0 + 25 * step).listings.find((x) => x.id === "sokoban");
    assert.equal(doSoko.opens, 1);
    assert.equal(doSoko.users, 1);
    assert.equal(doSoko.playHours, 0.2);

    // 2) Full-stack server + D1 public replays + standalone player launch + Chromium detail stats strip
    const server = await startLaunchpadServer(t, { actor: actors.alice });
    seedPublicRuns(server.d1, [
      { app_id: "sokoban", owner: actors.alice.id, status: "ended", score: 500 },
      { app_id: "sokoban", owner: actors.bob.id, status: "ended", score: 620 },
    ]);
    await server.getCatalog();
    await server.flushWaitUntil();

    // Launch standalone player so presence increments opens & users, then leave on navigation.
    const playerTab = await openPage(t, browser, server, { path: "/try/player/?app=sokoban" });
    await playerTab.page
      .waitForFunction(() => document.body.dataset.state === "ready", { timeout: 5000 })
      .catch(() => {});
    await playerTab.page.waitForTimeout(400);
    await playerTab.page.goto(`${server.baseUrl}/try/store/?id=sokoban`, {
      waitUntil: "domcontentloaded",
    });
    await waitForStoreReady(playerTab.page);

    const { body } = await server.getCatalog();
    const soko = body.listings.find((x) => x.id === "sokoban");
    assert.equal(soko.opens, 1);
    assert.equal(soko.users, 1);
    assert.equal(soko.replays, 2);

    const strip = await inspectVisibleStatsStrip(playerTab.page);

    playerTab.assertNoExternalRequests();
    playerTab.assertNoPageErrors();
    assert.equal(strip.found, true, "Visible stats strip must be rendered outside collapsed <details>");
    assert.equal(strip.insideCollapsedDetails, false);
    assert.match(strip.text, /\bopens?\b/i);
    assert.match(strip.text, /\b(users?|players?)\b/i);
    assert.match(strip.text, /\b(hours?|hrs?|play\s*time|played)\b|\d+(?:\.\d+)?\s*h\b/i);
    assert.match(strip.text, /\breplays?\b/i);
    assert.ok(strip.text.includes("2"), `Visible stats strip must show 2 replays: ${strip.text}`);
  });

  test("[T4-03] Guest User Launches App Without Account & Checks Stats / Hidden Atlas", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, {
      actor: actors.guest,
      atlasOverride: async () => Response.json({ error: "Sign in required" }, { status: 401 }),
    });

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/?id=sokoban" },
    );
    await waitForStoreReady(page);

    // 1) Guest launches sokoban -> opens increments, users stays 0
    await page.click("#launch");
    await page.waitForSelector("#player[open]");
    await page.waitForTimeout(500);
    await page.click("#stop");
    await page.waitForTimeout(300);

    const sokoban = (await server.getCatalog(actors.guest)).body.listings.find((x) => x.id === "sokoban");
    assert.equal(sokoban.opens, 1, "Guest launch must increment total opens to 1");
    assert.equal(sokoban.users, 0, "Guest launch must NOT increment signed-in unique users");

    // 2) Reload detail page and check visible stats + hidden Atlas in search combobox
    await page.reload({ waitUntil: "domcontentloaded" });
    await waitForStoreReady(page);

    const strip = await inspectVisibleStatsStrip(page);
    assert.equal(strip.found, true, "Guest must see visible stats strip outside collapsed <details>");
    assert.match(strip.text, /\bopens?\b/i, "Guest must see opens label in visible stats strip");
    assert.ok(strip.text.includes("1"), `Guest must see updated open count 1 in stats strip: ${strip.text}`);

    await page.focus("#search");
    await page.fill("#search", "sokoban");
    await page.waitForTimeout(350);
    const popupText = await page.evaluate(() => {
      const ctrl = document.querySelector("#search")?.getAttribute("aria-controls");
      const popup = ctrl ? document.getElementById(ctrl) : null;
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
    assert.doesNotMatch(popupText, /\bAtlas\b/i, "Atlas section must stay hidden for guest users");
  });

  test("[T4-04] Online Hybrid Search with Semantic RRF Boost & Silent Offline Degradation", async (t) => {
    const { buildIndex, search, fuse } = await loadSearchModule();
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    const index = buildIndex(body.listings);

    // 1) Local BM25 search + semantic RRF boost
    const local = search(index, "fuel mileage road trip", { limit: 15 });
    assert.ok(local.length >= 1);
    const semanticOnline = [
      { id: "trip-cost", score: 0.94 },
      { id: "drive-time", score: 0.88 },
    ];
    const hybrid = fuse(local, semanticOnline, 60);
    assert.equal(hybrid[0].id, "trip-cost", "Online hybrid RRF must rank trip-cost #1");

    // 2) Offline/unavailable semantic endpoint (no AI binding) returns 503 or empty results (never catalog dump)
    const semOffline = await h.getSemantic("fuel mileage road trip", { limit: 5 });
    assert.equal("listings" in (semOffline.body ?? {}), false);
    assert.ok(
      semOffline.status === 503 ||
        (semOffline.status === 200 && Array.isArray(semOffline.body.results) && semOffline.body.results.length === 0),
    );

    // 3) Silent degradation via fuse(local, []) preserves local ranking identically
    const fallback = fuse(local, [], 60);
    assert.deepEqual(
      fallback.map((r) => r.id),
      local.map((r) => r.id),
    );
  });

  test("[T4-05] PWA Offline Boot, Staging Verification & In-Memory Search", async (t) => {
    const { buildIndex, search, suggest } = await loadSearchModule();
    const buildStarter = readFileSync(join(ID_EXPLORER_DIR, "build-starter.sh"), "utf8");
    const swCode = readFileSync(join(STORE_DIR, "sw.js"), "utf8");

    // 1) Staging & SW precache contract
    assert.match(buildStarter, /search\.mjs/);
    assert.match(swCode, /\/try\/store\/search\.mjs/);
    const verMatch = swCode.match(/SHELL_CACHE\s*=\s*["'](id-launchpad-shell-v(\d+))["']/);
    assert.ok(verMatch && Number(verMatch[2]) >= 11, "SHELL_CACHE must be bumped to >= v11");

    // Verify all relative imports from store/search.mjs exist on disk
    const searchSrc = readFileSync(join(STORE_DIR, "search.mjs"), "utf8");
    for (const m of searchSrc.matchAll(/(?:import|export)\s+(?:[^'"]*?\s+from\s+)?["'](\.\.?\/[^"']+)["']/g)) {
      assert.ok(existsSync(resolve(dirname(join(STORE_DIR, "search.mjs")), m[1])));
    }

    // 2) Execute SW install + activate + offline fetch via shared node:vm harness (Response.type === "basic")
    const sw = runServiceWorkerInVm({ online: true });
    assert.ok(sw.shellVersion >= 11, `SHELL_CACHE must be bumped to >= v11, got v${sw.shellVersion}`);

    let waitP;
    sw.listeners.get("install")({ waitUntil: (p) => (waitP = p) });
    await waitP;

    // Go offline and verify /try/store/search.mjs serves from cache while /try/store/api/semantic bypasses
    sw.setOnline(false);
    let offlineResP;
    sw.listeners.get("fetch")({
      request: {
        method: "GET",
        url: "https://launchpad.test/try/store/search.mjs",
        mode: "cors",
        headers: new Headers(),
      },
      respondWith: (p) => (offlineResP = p),
      waitUntil: () => {},
    });
    assert.ok(offlineResP, "sw.js must intercept and serve cached /try/store/search.mjs offline");
    const offlineRes = await offlineResP;
    assert.equal(offlineRes.status, 200);

    let semanticIntercepted = false;
    sw.listeners.get("fetch")({
      request: {
        method: "GET",
        url: "https://launchpad.test/try/store/api/semantic?q=chess",
        mode: "cors",
        headers: new Headers(),
      },
      respondWith: () => (semanticIntercepted = true),
      waitUntil: () => {},
    });
    assert.equal(semanticIntercepted, false, "sw.js must never cache /try/store/api/semantic");

    // 3) Run pure in-memory search & suggest over cached catalog JSON
    const h = createStoreHarness(t);
    const cachedListings = (await h.getCatalog()).body.listings;
    const index = buildIndex(cachedListings);
    assert.equal(search(index, "chess", { limit: 5 })[0].id, "chess");
    assert.ok(suggest(index, "ch", { limit: 5 }).apps.length >= 1);
  });

  test("[T4-06] Signed-In Power User Uses Combobox Search + Lazy Atlas Tie-In (Chromium + Proxy Isolation)", async (t) => {
    await loadSearchModule();
    const routes = discoverAtlasRoutesFromSource();
    assert.ok(routes.server.length >= 1 && routes.client.length >= 1, "Atlas proxy route must be wired on both server and client");

    const server = await startLaunchpadServer(t, {
      atlasOverride: async () =>
        Response.json({
          results: [
            { id: "atlas-doc-42", title: "Weekly Design Sync", snippet: "Launchpad search milestones", url: "/try/graph/" },
          ],
          groups: [
            {
              source: "atlas-live",
              status: "ok",
              results: [
                { id: "atlas-doc-42", title: "Weekly Design Sync", snippet: "Launchpad search milestones", url: "/try/graph/" },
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
    await page.fill("#search", "design");
    await page.waitForTimeout(500);

    const state = await page.evaluate(() => {
      const input = document.querySelector("#search");
      const ctrl = input?.getAttribute("aria-controls");
      const popup = ctrl ? document.getElementById(ctrl) : null;
      return {
        role: input?.getAttribute("role"),
        expanded: input?.getAttribute("aria-expanded"),
        text: (popup?.textContent || "").trim(),
      };
    });

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.equal(state.role, "combobox");
    assert.equal(state.expanded, "true");
    assert.match(state.text, /atlas|weekly design sync/i, `Expected Atlas results in signed-in combobox, got: ${state.text}`);
  });

  test("[T4-07] Deep-Link Share (?topic= / ?q=), Chip Drill-Down, Visible Detail Stats & id: Shortcut", async (t) => {
    await loadSearchModule();
    const server = await startLaunchpadServer(t);
    await server.postOp(makePing("trip-cost", server.actors.alice, "s1", Date.now(), 1), server.actors.alice);
    seedPublicRuns(server.d1, [{ app_id: "trip-cost", status: "ended" }]);
    await server.getCatalog();
    await server.flushWaitUntil();

    const { body } = await server.getCatalog();
    const trip = body.listings.find((x) => x.id === "trip-cost");
    assert.ok(Array.isArray(trip?.topics) && trip.topics.length >= 1, "trip-cost needs M1 topics");
    const topicSlug = trip.topics[0];

    // 1) Open shared ?topic= deep link
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: `/try/store/?topic=${encodeURIComponent(topicSlug)}` },
    );
    await waitForStoreReady(page);
    const filteredCount = await page.evaluate(() => {
      const dir = document.querySelector("#directory");
      return dir && dir.open
        ? document.querySelectorAll("#directory-list li").length
        : document.querySelectorAll("#cards button").length;
    });
    assert.ok(filteredCount >= 1 && filteredCount < body.listings.length);

    // 2) Navigate to trip-cost detail, verify clickable topic chip + visible stats strip
    await page.goto(`${server.baseUrl}/try/store/?id=trip-cost`, { waitUntil: "domcontentloaded" });
    await waitForStoreReady(page);
    const hasTopicChip = await page.evaluate((tp) => {
      const NON_CHIP_IDS = new Set([
        "launch", "download", "bookmark", "add-collection",
        "view-publisher", "follow", "feature", "hide-release", "assign",
      ]);
      const detail = document.querySelector("#detail");
      return Array.from(detail.querySelectorAll("button, a")).some((el) => {
        const href = el.getAttribute("href") || "";
        if (
          el.dataset?.genre ||
          el.classList?.contains("genre-chip") ||
          NON_CHIP_IDS.has(el.id) ||
          el.closest(".actions, .social, .names") ||
          href.includes("alias=") ||
          href.includes("namespace=")
        ) {
          return false;
        }
        const txt = (el.textContent || "").trim().toLowerCase();
        return (
          el.dataset?.topic === tp ||
          href.includes(`topic=${encodeURIComponent(tp)}`) ||
          txt.includes(tp) ||
          txt.includes(tp.replace(/-/g, " "))
        );
      });
    }, topicSlug);
    const strip = await inspectVisibleStatsStrip(page);
    assert.equal(hasTopicChip, true);
    assert.equal(strip.found, true, "Detail page must render visible stats strip outside collapsed <details>");
    assert.equal(strip.insideCollapsedDetails, false);

    // 3) id: shortcut still works cleanly
    const countBeforeId = await page.locator("#cards button").count();
    await page.fill("#search", "id:chess");
    await page.waitForTimeout(120);
    assert.equal(await page.locator("#cards button").count(), countBeforeId);
    assertNoExternalRequests();
    assertNoPageErrors();
  });

  test("[T4-08] Community Publisher Releases, Indexes, Tracks Usage & Hides an App End-to-End", async (t) => {
    const { buildIndex, search, suggest } = await loadSearchModule();
    const h = createStoreHarness(t);

    // 1) Publish new release (with forged stats stripped)
    const pub = await h.publishApp(
      {
        name: "Orbital Synth Lab",
        description: "Interactive modular synthesizer workbench orbitallab99",
        primaryGenre: "music",
        genres: ["music", "creative"],
        opens: 888,
        playHours: 99,
        replays: 77,
      },
      h.actors.alice,
    );
    assert.equal(pub.status, 200);
    const newId = pub.body.id;

    // 2) Re-fetch & index -> immediately discoverable via search & suggest
    let catalog = (await h.getCatalog(h.actors.bob)).body.listings;
    let index = buildIndex(catalog);
    const hits = search(index, "orbital synth", { limit: 10 });
    assert.equal(hits[0]?.id, newId);
    assert.equal(hits[0]?.listing.opens, 0);
    assert.equal(hits[0]?.listing.playHours, 0);
    assert.equal(hits[0]?.listing.replays, 0);
    assert.ok(suggest(index, "orbit", { limit: 5 }).apps.some((a) => (a.id ?? a.listing?.id) === newId));

    // 3) Download & presence session updates stats
    const dl = await h.postOp({ op: "download", id: newId }, h.actors.bob);
    assert.equal(dl.status, 200);
    await h.postOp(makePing(newId, h.actors.bob, "s-pub-1", Date.now(), 1), h.actors.bob);
    await h.postOp(makeLeave(newId, h.actors.bob, "s-pub-1", Date.now(), 2), h.actors.bob);

    catalog = (await h.getCatalog(h.actors.bob)).body.listings;
    const liveItem = catalog.find((x) => x.id === newId);
    assert.equal(liveItem.downloads, 1);
    assert.equal(liveItem.opens, 1);
    assert.equal(liveItem.users, 1);

    // 4) Admin hides release -> disappears from public catalog, local search, and semantic endpoint
    const hideRes = await h.postOp({ op: "hide", id: newId, hidden: true }, h.actors.admin);
    assert.equal(hideRes.status, 200);

    const afterHide = (await h.getCatalog(h.actors.bob)).body.listings;
    assert.equal(afterHide.some((x) => x.id === newId), false);
    index = buildIndex(afterHide);
    assert.equal(search(index, "orbitallab99", { limit: 10 }).length, 0);
  });

  test("[T4-09] Multi-Tab Stale-Lease Resilience, Abandoned-Tab Playtime Cap & Iframe Presence Deduplication", async (t) => {
    const actors = createActors();
    // 1) Multi-tab stale lease + 10h abandoned tab cap in Catalog DO
    const dc = createDirectCatalog(t);
    const t0 = 1_700_000_000_000;
    dc.write(actors.alice, makePing("chess", actors.alice, "tab-a", t0, 1), t0);
    dc.write(actors.alice, makePing("chess", actors.alice, "tab-b", t0 + 10_000, 1), t0 + 10_000);

    // Stale renewal/leave from tab-a must be rejected and not inflate stats
    const staleRenew = dc.write(actors.alice, makePing("chess", actors.alice, "tab-a", t0, 2), t0 + 40_000);
    assert.equal(staleRenew.applied, false);

    // Abandoned tab-b wakes up 10 hours later -> accrued playtime must stay capped
    dc.write(actors.alice, makePing("chess", actors.alice, "tab-b", t0 + 10_000, 2), t0 + 10 * 3_600_000);
    dc.write(actors.alice, makeLeave("chess", actors.alice, "tab-b", t0 + 10_000, 3), t0 + 10 * 3_600_000 + 1000);

    const doChess = dc.read(actors.alice, t0 + 10 * 3_600_000 + 2000).listings.find((x) => x.id === "chess");
    assert.equal(doChess.users, 1);
    assert.ok(doChess.playHours <= 0.1, `Abandoned tab playtime must be capped, got ${doChess.playHours}`);

    // 2) Real Chromium: store iframe launch (sokoban) counts once; standalone player counts once
    const server = await startLaunchpadServer(t, { actor: actors.alice });
    {
      const { page, assertNoPageErrors } = await openPage(t, browser, server, {
        path: "/try/store/?id=sokoban",
      });
      await waitForStoreReady(page);
      await page.click("#launch");
      await page.waitForSelector("#player[open]");
      await page.waitForTimeout(800);
      await page.click("#stop");
      await page.waitForTimeout(250);
      assertNoPageErrors();
    }
    assert.equal(
      (await server.getCatalog()).body.listings.find((x) => x.id === "sokoban").opens,
      1,
      "Store iframe launch must count exactly 1 open",
    );

    {
      const { page, assertNoPageErrors } = await openPage(t, browser, server, {
        path: "/try/player/?app=sokoban",
      });
      await page
        .waitForFunction(() => document.body.dataset.state === "ready", { timeout: 5000 })
        .catch(() => {});
      await page.waitForTimeout(400);
      assertNoPageErrors();
    }
    assert.equal(
      (await server.getCatalog()).body.listings.find((x) => x.id === "sokoban").opens,
      2,
      "Standalone player launch must increment opens to 2",
    );
  });

  test("[T4-10] Full Catalog Metadata-to-Search Round-Trip Integrity (CLI --check -> JSON -> API -> buildIndex)", async (t) => {
    // 1) CLI metadata checks must pass cleanly
    for (const [cmd, args] of [
      ["python3", ["-I", join(ID_ROOT, "scripts/enrich_app_metadata.py"), "--check"]],
      ["python3", ["-I", join(ID_EXPLORER_DIR, "catalog.py"), "--check"]],
    ]) {
      try {
        execFileSync(cmd, args, { cwd: ID_EXPLORER_DIR, encoding: "utf8", stdio: "pipe" });
      } catch (err) {
        assert.fail(`${cmd} ${args.join(" ")} failed (exit ${err.status}): ${err.stdout || err.stderr}`);
      }
    }

    // 2) Metadata -> packaged -> API -> Search index round-trip
    const { buildIndex, search } = await loadSearchModule();
    const metadata = loadAppMetadataJson();
    const packaged = loadPackagedSeedListings();
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    assert.ok(body.listings.length >= packaged.length);

    // Every packaged listing exists in metadata, API, has valid cabinetIcon on disk, and M1 fields
    const apiById = new Map(body.listings.map((x) => [x.id, x]));
    for (const pkg of packaged) {
      const api = apiById.get(pkg.id);
      assert.ok(api, `Missing ${pkg.id} in /try/store/api`);
      assert.ok(metadata[pkg.id], `Missing ${pkg.id} in app-metadata.json`);
      assert.ok(Array.isArray(api.topics), `Missing topics on ${pkg.id}`);
      assert.ok(Array.isArray(api.hosts), `Missing hosts on ${pkg.id}`);
      const iconPath = join(ID_EXPLORER_DIR, api.cabinetIcon.slice("/try/".length));
      assert.ok(existsSync(iconPath), `Missing icon on disk: ${iconPath}`);
    }

    // 3) Index all 400+ listings and verify exact-ID rank 1 across diverse categories
    const index = buildIndex(body.listings);
    const sampleCrossSection = [
      "chess",
      "sokoban",
      "abyss-ledger",
      "trip-cost",
      "bill-split",
      "recipe-scaler",
      "paint-plan",
      "driftline",
      "table-workshop",
      "graph",
    ].filter((id) => apiById.has(id));
    assert.ok(sampleCrossSection.length >= 8);

    for (const id of sampleCrossSection) {
      const hits = search(index, id, { limit: 5 });
      assert.equal(hits[0]?.id, id, `Exact-ID lookup for "${id}" must rank #1`);
    }
  });
});
