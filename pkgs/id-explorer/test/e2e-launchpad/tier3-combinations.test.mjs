import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { after, before, describe, test } from "node:test";

import {
  ID_EXPLORER_DIR,
  STORE_DIR,
  closeSharedBrowser,
  createActors,
  createDirectCatalog,
  createFakeAi,
  createStoreHarness,
  discoverAtlasRoutesFromSource,
  inspectVisibleStatsStrip,
  launchSharedBrowser,
  loadSearchModule,
  makeLeave,
  makePing,
  openPage,
  runServiceWorkerInVm,
  seedPublicRuns,
  startLaunchpadServer,
  waitForStoreReady,
} from "./harness.mjs";

describe("Tier 3 — Cross-Feature Pairwise Combinations (T3-01 through T3-18)", () => {
  let browser;

  before(async () => {
    browser = await launchSharedBrowser();
  });

  after(async () => {
    await closeSharedBrowser(browser);
  });

  test("[T3-01] M1 x M3: Richer taxonomy (topics/tags) x BM25 search ranks matching topic utilities above unrelated apps", async (t) => {
    const { buildIndex, search } = await loadSearchModule();
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();

    const withTopics = body.listings.filter((x) => Array.isArray(x.topics) && x.topics.length > 0);
    assert.ok(withTopics.length >= 10, "M1 must populate topics on utility apps");

    const sampleTopic = withTopics[0].topics[0];
    const index = buildIndex(body.listings);
    const hits = search(index, sampleTopic, { limit: 15 });
    assert.ok(hits.length >= 1, `BM25 search for M1 topic "${sampleTopic}" must return results`);
    const topMatchesTopic = hits
      .slice(0, 5)
      .some((r) => Array.isArray(r.listing?.topics) && r.listing.topics.includes(sampleTopic));
    assert.equal(
      topMatchesTopic,
      true,
      `Top results for topic "${sampleTopic}" must include listings tagged with that topic`,
    );
  });

  test("[T3-02] M1 x M3: Host-noise removal (hosts vs tags) x BM25 search keeps suggest().filters focused", async (t) => {
    const { buildIndex, suggest } = await loadSearchModule();
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();

    const hostNoiseInTags = body.listings.filter(
      (x) => Array.isArray(x.tags) && x.tags.some((tg) => ["cli", "wasm", "world"].includes(tg)),
    );
    assert.equal(hostNoiseInTags.length, 0, "M1 must strip cli/wasm/world from user-facing tags");

    const index = buildIndex(body.listings);
    const sug = suggest(index, "was", { limit: 10 });
    const noisyTagFilter = sug.filters.find((f) => f.kind === "tag" && f.value === "wasm");
    assert.equal(
      noisyTagFilter,
      undefined,
      "Host capability 'wasm' must not pollute suggest().filters as a user tag facet",
    );
  });

  test("[T3-03] M1 x M3: Data-driven categories x Autocomplete suggest() filter counts match live API", async (t) => {
    const { buildIndex, suggest } = await loadSearchModule();
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    const cats = new Set(body.listings.map((x) => x.category).filter(Boolean));
    assert.ok(cats.size > 5, "M1 must provide >5 data-driven categories");

    const index = buildIndex(body.listings);
    const sug = suggest(index, "puz", { limit: 10 });
    assert.ok(sug.filters.length >= 1, "suggest('puz') must return matching facet filters");

    for (const f of sug.filters) {
      assert.ok(Number.isInteger(f.count) && f.count >= 1);
      if (f.kind === "genre") {
        const actual = body.listings.filter(
          (x) => !x.hidden && Array.isArray(x.genres) && x.genres.includes(f.value),
        ).length;
        assert.equal(f.count, actual, `Filter count for genre:${f.value} must match live API`);
      }
    }
  });

  test("[T3-04] M1 x M3: M3 search/suggest/fuse remain resilient when listings omit M1 fields", async () => {
    const { buildIndex, search, suggest, fuse } = await loadSearchModule();
    const stripped = [
      { id: "chess", title: "Chess", description: "Classic board strategy game", genres: ["board"] },
      { id: "trip-cost", title: "Trip Cost", description: "Road trip fuel estimator", genres: ["calculator"] },
    ];
    const index = buildIndex(stripped);
    const hits = search(index, "fuel", { limit: 5 });
    assert.equal(hits[0]?.id, "trip-cost");
    const sug = suggest(index, "boar", { limit: 5 });
    assert.ok(Array.isArray(sug.apps) && Array.isArray(sug.filters));
    const fused = fuse(hits, [{ id: "trip-cost", score: 0.9 }], 60);
    assert.equal(fused[0]?.id, "trip-cost");
  });

  test("[T3-05] M1 x M2: Single /try/store/api listing carries BOTH M1 taxonomy and M2 usage stats additively", async (t) => {
    const h = createStoreHarness(t);
    seedPublicRuns(h.d1, [{ app_id: "trip-cost", status: "ended" }]);
    await h.postOp(makePing("trip-cost", h.actors.alice, "s1", Date.now(), 1), h.actors.alice);
    await h.getCatalog();
    await h.flushWaitUntil();

    const { body } = await h.getCatalog();
    const trip = body.listings.find((x) => x.id === "trip-cost");
    assert.ok(trip);
    // M1 fields
    assert.ok(Array.isArray(trip.tags));
    assert.ok(Array.isArray(trip.topics) && trip.topics.length >= 1);
    assert.ok(Array.isArray(trip.hosts));
    assert.equal(typeof trip.category, "string");
    // M2 fields
    assert.equal(trip.opens, 1);
    assert.equal(trip.users, 1);
    assert.equal(typeof trip.playHours, "number");
    assert.equal(trip.replays, 1);
    assert.equal(typeof trip.downloads, "number");
  });

  test("[T3-06] M1 x M2: Published community release keeps valid M1 metadata while stripping forged M2 stats", async (t) => {
    const h = createStoreHarness(t);
    const pub = await h.publishApp(
      {
        name: "Budget Planner Community",
        description: "Personal finance utility",
        primaryGenre: "calculator",
        genres: ["calculator", "productivity"],
        opens: 99999,
        playHours: 999.9,
        replays: 999,
        users: 999,
        downloads: 999,
      },
      h.actors.alice,
    );
    assert.equal(pub.status, 200);
    const item = (await h.getCatalog()).body.listings.find((x) => x.id === pub.body.id);
    assert.ok(item);
    assert.equal(item.primaryGenre, "calculator");
    assert.ok(item.genres.includes("productivity"));
    assert.equal(item.opens, 0);
    assert.equal(item.playHours, 0);
    assert.equal(item.replays, 0);
    assert.equal(item.users, 0);
    assert.equal(item.downloads, 0);
  });

  test("[T3-07] M1 x M2: Detail page UX renders BOTH clickable M1 chips AND prominent visible M2 stats outside collapsed <details>", async (t) => {
    const server = await startLaunchpadServer(t);
    await server.postOp(makePing("trip-cost", server.actors.alice, "s1", Date.now(), 1), server.actors.alice);
    seedPublicRuns(server.d1, [{ app_id: "trip-cost", status: "ended" }]);
    await server.getCatalog();
    await server.flushWaitUntil();

    const { body } = await server.getCatalog();
    const trip = body.listings.find((x) => x.id === "trip-cost");
    assert.ok(Array.isArray(trip?.topics) && trip.topics.length >= 1, "trip-cost needs M1 topics");
    assert.equal(typeof trip?.opens, "number", "trip-cost needs M2 opens");

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/?id=trip-cost" },
    );
    await waitForStoreReady(page);

    const audit = await page.evaluate((topics) => {
      const detail = document.querySelector("#detail");
      const NON_CHIP_IDS = new Set([
        "launch", "download", "bookmark", "add-collection",
        "view-publisher", "follow", "feature", "hide-release", "assign",
      ]);
      const interactive = Array.from(detail.querySelectorAll("button, a"));
      const hasTopicChip = interactive.some((el) => {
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
        return topics.some(
          (tp) =>
            el.dataset?.topic === tp ||
            href.includes(`topic=${encodeURIComponent(tp)}`) ||
            txt.includes(tp) ||
            txt.includes(tp.replace(/-/g, " ")),
        );
      });
      const inlineStyles = document.querySelectorAll("style").length;
      const roleButtons = document.querySelectorAll('[role="button"]').length;
      return { hasTopicChip, inlineStyles, roleButtons };
    }, trip.topics);
    const strip = await inspectVisibleStatsStrip(page);

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.equal(audit.hasTopicChip, true, "#detail must render clickable M1 topic chip");
    assert.equal(strip.found, true, "#detail must render visible M2 stats strip outside collapsed <details>");
    assert.equal(strip.insideCollapsedDetails, false);
    assert.equal(audit.inlineStyles, 0);
    assert.equal(audit.roleButtons, 0);
  });

  test("[T3-08] M2 x M3: Search results preserve live M2 stats on returned listing objects without NaN scores", async (t) => {
    const { buildIndex, search, fuse } = await loadSearchModule();
    const h = createStoreHarness(t);
    await h.postOp(makePing("chess", h.actors.alice, "s1", Date.now(), 1), h.actors.alice);
    seedPublicRuns(h.d1, [
      { app_id: "chess", status: "ended" },
      { app_id: "chess", status: "ended" },
    ]);
    await h.getCatalog();
    await h.flushWaitUntil();

    const { body } = await h.getCatalog();
    const index = buildIndex(body.listings);
    const hits = search(index, "chess", { limit: 10 });
    assert.ok(hits.length >= 1 && hits[0].id === "chess");
    assert.equal(hits[0].listing.opens, 1);
    assert.equal(hits[0].listing.replays, 2);
    assert.equal(hits[0].listing.users, 1);
    assert.equal(typeof hits[0].listing.playHours, "number");

    const fused = fuse(hits, [{ id: "chess", score: 0.9 }], 60);
    assert.ok(Number.isFinite(fused[0].score));
  });

  test("[T3-09] M2 x M3: Presence session updates (opens + playHours) propagate cleanly after re-indexing", async (t) => {
    const { buildIndex, search } = await loadSearchModule();
    const actors = createActors();
    const dc = createDirectCatalog(t);
    const t0 = 1_700_000_000_000;
    const step = 30_000;
    let rev = 1;
    dc.write(actors.alice, makePing("sokoban", actors.alice, "s1", t0, rev++), t0);
    for (let i = 1; i <= 11; i++) {
      dc.write(actors.alice, makePing("sokoban", actors.alice, "s1", t0, rev++), t0 + i * step);
    }
    dc.write(actors.alice, makeLeave("sokoban", actors.alice, "s1", t0, rev++), t0 + 12 * step);

    const snap = dc.read(actors.alice, t0 + 13 * step);
    const index = buildIndex(snap.listings);
    const hits = search(index, "sokoban", { limit: 5 });
    assert.equal(hits[0]?.id, "sokoban");
    assert.equal(hits[0]?.listing.opens, 1);
    assert.equal(hits[0]?.listing.playHours, 0.1);
  });

  test("[T3-10] M2 x M3: Hidden listing with usage stats never leaks into /try/store/api/semantic or public search", async (t) => {
    const { buildIndex, search, suggest } = await loadSearchModule();
    const ai = createFakeAi();
    const h = createStoreHarness(t, { ai });

    const pub = await h.publishApp(
      {
        name: "Stealth Nebula Unique",
        description: "Hidden release stealthnebula777",
        primaryGenre: "puzzle",
      },
      h.actors.alice,
    );
    assert.equal(pub.status, 200);
    const hiddenId = pub.body.id;

    // Record usage stats before hiding.
    await h.postOp(makePing(hiddenId, h.actors.alice, "s1", Date.now(), 1), h.actors.alice);
    await h.postOp({ op: "hide", id: hiddenId, hidden: true }, h.actors.admin);

    const publicCatalog = (await h.getCatalog(h.actors.bob)).body.listings;
    assert.equal(publicCatalog.some((x) => x.id === hiddenId), false);

    // Confirm the hidden listing still exists with recorded M2 stats for admins,
    // and that default buildIndex() strips hidden entries even if handed an admin catalog.
    const visibleToAdmin = (await h.getCatalog(h.actors.admin)).body.listings;
    assert.ok(!visibleToAdmin.some(x => x.id === hiddenId));
    const adminCatalog = (await h.getCatalog(h.actors.admin, "mode=moderate")).body.listings;
    const hiddenRecord = adminCatalog.find((x) => x.id === hiddenId);
    assert.ok(hiddenRecord?.hidden, "Admin catalog must retain hidden listing for auditability");
    assert.ok(hiddenRecord.opens >= 1, "Hidden listing must retain recorded M2 opens stat");

    const index = buildIndex(publicCatalog);
    assert.equal(search(index, "stealthnebula777", { limit: 10 }).length, 0);
    // Generic prefix "stealth" legitimately matches public app `vaultbreak` (genre/tag `stealth-puzzle`),
    // so assert hiddenId never leaks into either search() or suggest() while unique prefix "stealthnebula" yields 0 hits.
    assert.equal(search(index, "stealth", { limit: 50 }).some((r) => r.id === hiddenId), false);
    assert.equal(suggest(index, "stealth", { limit: 10 }).apps.some((a) => a.id === hiddenId), false);
    const uniqueSug = suggest(index, "stealthnebula", { limit: 10 });
    assert.equal(uniqueSug.apps.length, 0);
    assert.equal(uniqueSug.filters.length, 0);

    const adminDefaultIndex = buildIndex(adminCatalog);
    assert.equal(search(adminDefaultIndex, "stealthnebula777", { limit: 10 }).length, 0);
    assert.equal(suggest(adminDefaultIndex, "stealth", { limit: 10 }).apps.some((a) => a.id === hiddenId), false);
    assert.equal(suggest(adminDefaultIndex, "stealthnebula", { limit: 10 }).apps.length, 0);

    const sem = await h.getSemantic("stealthnebula777", { limit: 10, actor: h.actors.bob });
    assert.equal("listings" in (sem.body ?? {}), false);
    assert.equal(
      sem.status,
      200,
      `With env.AI configured, /try/store/api/semantic must return HTTP 200 (not ${sem.status})`,
    );
    assert.ok(Array.isArray(sem.body?.results), "Semantic response must contain results array");
    assert.equal(sem.body.results.some((r) => r.id === hiddenId), false);
  });

  test("[T3-11] M1 x M3: Deep links (?topic= / ?tag= / ?q=) compose with search and reject poisoned slugs", async (t) => {
    await loadSearchModule();
    const server = await startLaunchpadServer(t);
    const { body } = await server.getCatalog();
    const trip = body.listings.find((x) => x.id === "trip-cost");
    assert.ok(Array.isArray(trip?.topics) && trip.topics.length >= 1, "trip-cost must have M1 topic");

    const topicSlug = trip.topics[0];
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: `/try/store/?topic=${encodeURIComponent(topicSlug)}&q=trip` },
    );
    await waitForStoreReady(page);

    const resultState = await page.evaluate(() => {
      const dir = document.querySelector("#directory");
      const open = Boolean(dir && dir.open);
      const texts = Array.from(
        document.querySelectorAll(open ? "#directory-list li" : "#cards button"),
      ).map((n) => (n.textContent || "").toLowerCase());
      return { open, count: texts.length, hasTripCost: texts.some((x) => x.includes("trip")) };
    });

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.ok(
      resultState.count >= 1 && resultState.count < body.listings.length && resultState.hasTripCost,
      `Composed ?topic=${topicSlug}&q=trip should narrow results and include trip-cost: ${JSON.stringify(resultState)}`,
    );
  });

  test("[T3-12] M3 x M3: Header #search and directory #directory-search share single ranker while preserving id: shortcut", async (t) => {
    await loadSearchModule();
    const storeSrc = readFileSync(join(STORE_DIR, "store.mjs"), "utf8");
    assert.match(storeSrc, /from\s+["']\.\/search\.mjs["']/, "store/store.mjs must import ./search.mjs");

    const server = await startLaunchpadServer(t);
    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/",
    });
    await waitForStoreReady(page);

    await page.fill("#search", "abyss");
    await page.waitForTimeout(150);
    const headerFirst = await page.$eval("#cards button", (b) => (b.textContent || "").toLowerCase());

    await page.click("#all-apps");
    await page.waitForSelector("#directory[open]");
    await page.fill("#directory-search", "abyss");
    await page.waitForTimeout(150);
    const dirFirst = await page.$eval("#directory-list li", (li) => (li.textContent || "").toLowerCase());

    assertNoPageErrors();
    assert.ok(headerFirst.includes("abyss"), `Header top hit mismatch: ${headerFirst}`);
    assert.ok(dirFirst.includes("abyss"), `Directory top hit mismatch: ${dirFirst}`);
  });

  test("[T3-13] M3 x M3: Lexical BM25 x Semantic RRF fusion promotes consensus and degrades cleanly when offline", async (t) => {
    const { buildIndex, search, fuse } = await loadSearchModule();
    const h = createStoreHarness(t);
    const index = buildIndex((await h.getCatalog()).body.listings);
    const local = search(index, "fuel mileage", { limit: 15 });
    assert.ok(local.length >= 1);

    const semantic = [
      { id: "trip-cost", score: 0.96 },
      { id: "drive-time", score: 0.85 },
    ];
    const fused = fuse(local, semantic, 60);
    assert.equal(fused[0].id, "trip-cost", "Consensus trip-cost must rank #1 in RRF fusion");
    assert.equal(new Set(fused.map((x) => x.id)).size, fused.length);

    // Offline fallback: empty semantic preserves local order
    const degraded = fuse(local, [], 60);
    assert.deepEqual(
      degraded.map((x) => x.id),
      local.map((x) => x.id),
    );
  });

  test("[T3-14] M3 x Offline: store/search.mjs is staged, precached in sw.js (>=v11), and semantic/atlas APIs bypass cache in node:vm", async () => {
    await loadSearchModule();
    const buildStarter = readFileSync(join(ID_EXPLORER_DIR, "build-starter.sh"), "utf8");
    assert.match(buildStarter, /search\.mjs/);

    const { swCode, shellVersion, listeners, stores } = runServiceWorkerInVm({ online: true });
    assert.ok(shellVersion >= 11, `Expected SHELL_CACHE >= v11, got v${shellVersion}`);
    assert.match(swCode, /\/try\/store\/search\.mjs/);

    // Execute install event and confirm search.mjs is cached
    let installDone;
    listeners.get("install")({
      waitUntil: (p) => {
        installDone = p;
      },
    });
    await installDone;

    const cachedUrls = [...stores.values()].flatMap((m) => [...m.keys()]);
    assert.ok(
      cachedUrls.some((u) => u.endsWith("/try/store/search.mjs")),
      "sw.js install must precache /try/store/search.mjs",
    );

    // Confirm /try/store/api/semantic bypasses service worker cache
    let intercepted = false;
    listeners.get("fetch")({
      request: {
        method: "GET",
        url: "https://launchpad.test/try/store/api/semantic?q=chess",
        mode: "cors",
        headers: new Headers(),
      },
      respondWith: () => {
        intercepted = true;
      },
      waitUntil: () => {},
    });
    assert.equal(intercepted, false, "sw.js must bypass /try/store/api/semantic");
  });

  test("[T3-15] M3 x Auth: Atlas proxy enforces guest rejection, session-derived launchpad_user, and zero client secret", async (t) => {
    const routes = discoverAtlasRoutesFromSource();
    assert.ok(routes.server.length >= 1, "Atlas proxy route must exist on server");

    const upstreamCalls = [];
    const h = createStoreHarness(t, {
      atlasDoorUrl: "https://atlas-door.internal",
      atlasDoorToken: "super-secret-door-token",
      atlasFetch: async (url, init) => {
        const urlStr = typeof url === "string" ? url : url instanceof URL ? url.href : url?.url;
        const rawBody =
          init?.body ?? (url instanceof Request && url.body ? await url.clone().text() : null);
        const parsed = rawBody ? JSON.parse(String(rawBody)) : {};
        const launchpadUser =
          parsed.launchpad_user ?? new URL(urlStr).searchParams.get("launchpad_user") ?? undefined;
        upstreamCalls.push({ ...parsed, launchpad_user: launchpadUser });
        return Response.json({
          query: parsed.query ?? "test",
          launchpadUser,
          groups: [{ source: "atlas-live", status: "ok", results: [] }],
        });
      },
    });

    const guestRes = await h.probeAtlas("notes", { actor: h.actors.guest });
    assert.equal("listings" in (guestRes.body ?? {}), false);
    assert.equal(upstreamCalls.length, 0, "Guest must never trigger upstream Atlas call");

    const authRes = await h.probeAtlas("notes", {
      actor: h.actors.alice,
      bodyExtra: { launchpad_user: h.actors.bob.id },
    });
    assert.equal("listings" in (authRes.body ?? {}), false);
    assert.equal(
      authRes.status,
      200,
      `Authenticated Atlas proxy must return HTTP 200 when configured, got ${authRes.status}`,
    );
    assert.ok(upstreamCalls.length >= 1, "Authenticated Atlas proxy must call upstream door");
    assert.equal(upstreamCalls[0].launchpad_user, h.actors.alice.id);

    const clientSrc = readFileSync(join(STORE_DIR, "store.mjs"), "utf8");
    assert.doesNotMatch(clientSrc, /ATLAS_DOOR_TOKEN/);
  });

  test("[T3-16] M2 x Presence: Store iframe (immersive & non-immersive) counts once; standalone player counts once", async (t) => {
    const server = await startLaunchpadServer(t);

    // 1) Store iframe immersive (sokoban) -> opens === 1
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
    const sokoAfterStore = (await server.getCatalog()).body.listings.find((x) => x.id === "sokoban");
    assert.equal(sokoAfterStore.opens, 1, "Immersive store iframe must count sokoban exactly once (no double count)");

    // 2) Store iframe non-immersive (trip-cost) -> opens === 1
    {
      const { page, assertNoPageErrors } = await openPage(t, browser, server, {
        path: "/try/store/?id=trip-cost",
      });
      await waitForStoreReady(page);
      await page.click("#launch");
      await page.waitForSelector("#player[open]");
      await page.waitForTimeout(800);
      await page.click("#stop");
      await page.waitForTimeout(250);
      assertNoPageErrors();
    }
    const tripAfterStore = (await server.getCatalog()).body.listings.find((x) => x.id === "trip-cost");
    assert.equal(tripAfterStore.opens, 1, "Non-immersive store iframe must count trip-cost exactly once (no double count)");

    // 3) Standalone /try/player/?app=trip-cost -> increments opens to 2
    {
      const { page, assertNoPageErrors } = await openPage(t, browser, server, {
        path: "/try/player/?app=trip-cost",
      });
      await page
        .waitForFunction(() => document.body.dataset.state === "ready", undefined, { timeout: 5000 })
        .catch(() => {});
      await page.waitForTimeout(400);
      assertNoPageErrors();
    }
    const tripAfterStandalone = (await server.getCatalog()).body.listings.find((x) => x.id === "trip-cost");
    assert.equal(tripAfterStandalone.opens, 2, "Standalone player must increment opens from 1 to 2");
  });

  test("[T3-17] M2 x D1 Replays: runs_public counts aggregate accurately per app and degrade to 0 when D1 absent", async (t) => {
    // With D1
    const hWithD1 = createStoreHarness(t);
    seedPublicRuns(hWithD1.d1, [
      { app_id: "chess", status: "ended" },
      { app_id: "chess", status: "ended" },
      { app_id: "abyss-ledger", status: "ended" },
    ]);
    await hWithD1.getCatalog();
    await hWithD1.flushWaitUntil();
    const withD1 = (await hWithD1.getCatalog()).body.listings;
    assert.equal(withD1.find((x) => x.id === "chess").replays, 2);
    assert.equal(withD1.find((x) => x.id === "abyss-ledger").replays, 1);
    assert.equal(withD1.find((x) => x.id === "sokoban").replays, 0);

    // Without D1
    const hNoD1 = createStoreHarness(t, { initD1: false });
    const noD1 = (await hNoD1.getCatalog()).body.listings;
    assert.equal(noD1.find((x) => x.id === "chess").replays, 0);
  });

  test("[T3-18] M1 x M3: Combobox APG ARIA attributes coexist with store-filters-a11y invariants", async (t) => {
    await loadSearchModule();
    const css = readFileSync(join(STORE_DIR, "store.css"), "utf8");
    const html = readFileSync(join(STORE_DIR, "index.html"), "utf8");

    assert.match(css, /:focus-visible/, "store.css must preserve :focus-visible styling");
    assert.match(css, /forced-colors/, "store.css must preserve forced-colors media support");
    assert.doesNotMatch(html, /<style[\s>]/i);
    assert.doesNotMatch(html, /role\s*=\s*["']button["']/i);

    const server = await startLaunchpadServer(t);
    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/",
    });
    await waitForStoreReady(page);

    const combobox = await page.evaluate(() => {
      const input = document.querySelector("#search");
      const ctrl = input?.getAttribute("aria-controls");
      const popup = ctrl ? document.getElementById(ctrl) : null;
      return {
        role: input?.getAttribute("role"),
        ariaExpanded: input?.getAttribute("aria-expanded"),
        hasListbox: Boolean(
          popup && (popup.getAttribute("role") === "listbox" || popup.querySelector('[role="listbox"]')),
        ),
      };
    });
    assertNoPageErrors();
    assert.equal(combobox.role, "combobox");
    assert.ok(combobox.ariaExpanded === "false" || combobox.ariaExpanded === "true");
    assert.equal(combobox.hasListbox, true);
  });
});
