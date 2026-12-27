import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, describe, test } from "node:test";

import { GENRE_CATALOG as SRC_GENRE_CATALOG } from "../../src/store.mjs";
import { GENRE_CATALOG as PUBLISH_GENRE_CATALOG } from "../../store/publish.mjs";
import {
  ID_EXPLORER_DIR,
  ID_ROOT,
  REPO_ROOT,
  SLUG_RE,
  STORE_DIR,
  closeSharedBrowser,
  createStoreHarness,
  launchSharedBrowser,
  loadAppMetadataJson,
  loadPackagedSeedListings,
  openPage,
  startLaunchpadServer,
  waitForStoreReady,
} from "./harness.mjs";

function runSubprocess(cmd, args, cwd) {
  try {
    const stdout = execFileSync(cmd, args, {
      cwd,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
      timeout: 60_000,
    });
    return { status: 0, stdout, stderr: "" };
  } catch (err) {
    return {
      status: err.status ?? 1,
      stdout: String(err.stdout ?? ""),
      stderr: String(err.stderr ?? ""),
    };
  }
}

function parseAppTomlArrayField(tomlText, fieldName) {
  // Parse simple TOML [app] string array declarations (single or multi-line).
  const appBlockMatch = tomlText.match(/\[app\]([\s\S]*?)(?:\n\[[^\]]+\]|$)/);
  if (!appBlockMatch) return null;
  const block = appBlockMatch[1];
  const fieldRe = new RegExp(`^\\s*${fieldName}\\s*=\\s*\\[([\\s\\S]*?)\\]`, "m");
  const m = block.match(fieldRe);
  if (!m) return null;
  const values = [];
  for (const qm of m[1].matchAll(/"([^"]+)"|'([^']+)'/g)) {
    values.push(qm[1] ?? qm[2]);
  }
  return values;
}

describe("Tier 1 — M1 Taxonomy & Catalog Pages (Features #1–#4)", () => {
  let browser;

  before(async () => {
    browser = await launchSharedBrowser();
  });

  after(async () => {
    await closeSharedBrowser(browser);
  });

  // ---------------------------------------------------------------------------
  // Feature #1: Baseline Repair (5 tests)
  // ---------------------------------------------------------------------------
  test("[F01][T1] enrich_app_metadata.py --check exits 0 against checked-in app-metadata.json", () => {
    const res = runSubprocess(
      "python3",
      ["-I", join(ID_ROOT, "scripts/enrich_app_metadata.py"), "--check"],
      ID_EXPLORER_DIR,
    );
    assert.equal(
      res.status,
      0,
      `enrich_app_metadata.py --check failed (exit ${res.status}):\n${res.stdout}\n${res.stderr}`,
    );
  });

  test("[F01][T1] catalog.py --check exits 0 against checked-in packaged.json and run-support.json", () => {
    const res = runSubprocess(
      "python3",
      ["-I", join(ID_EXPLORER_DIR, "catalog.py"), "--check"],
      ID_EXPLORER_DIR,
    );
    assert.equal(
      res.status,
      0,
      `catalog.py --check failed (exit ${res.status}):\n${res.stdout}\n${res.stderr}`,
    );
  });

  test("[F01][T1] python unittest test_app_genres_and_icons.py exits 0 with zero failures", () => {
    const res = runSubprocess(
      "python3",
      ["-m", "unittest", "discover", "-s", "pkgs/id/scripts", "-p", "test_app_genres_and_icons.py"],
      REPO_ROOT,
    );
    assert.equal(
      res.status,
      0,
      `test_app_genres_and_icons.py failed (exit ${res.status}):\n${res.stdout}\n${res.stderr}`,
    );
  });

  test("[F01][T1] node --test test/store-discovery.test.mjs exits 0 with zero failures", () => {
    const res = runSubprocess(
      process.execPath,
      ["--test", "test/store-discovery.test.mjs"],
      ID_EXPLORER_DIR,
    );
    assert.equal(
      res.status,
      0,
      `test/store-discovery.test.mjs failed (exit ${res.status}):\n${res.stdout}\n${res.stderr}`,
    );
  });

  test("[F01][T1] metadata-to-API consistency: app-metadata.json, packaged.json, and GET /try/store/api agree on packaged IDs and additive taxonomy fields", async (t) => {
    const metadata = loadAppMetadataJson();
    const packaged = loadPackagedSeedListings();
    const h = createStoreHarness(t);
    const { status, body } = await h.getCatalog();
    assert.equal(status, 200);
    assert.ok(Array.isArray(body.listings));
    assert.ok(body.listings.length >= packaged.length, "API must include at least all packaged listings");

    const apiById = new Map(body.listings.map((x) => [x.id, x]));
    const packagedIds = new Set(packaged.map((x) => x.id));
    for (const id of Object.keys(metadata)) {
      assert.ok(packagedIds.has(id), `app-metadata.json id ${id} missing from packaged.json`);
      assert.ok(apiById.has(id), `app-metadata.json id ${id} missing from GET /try/store/api`);
    }
    for (const pkg of packaged) {
      const api = apiById.get(pkg.id);
      assert.ok(api, `packaged.json id ${pkg.id} missing from GET /try/store/api`);
      assert.equal(api.primaryGenre, pkg.primaryGenre, `primaryGenre mismatch for ${pkg.id}`);
      assert.ok(Array.isArray(api.topics), `API listing ${pkg.id} missing additive topics array`);
      assert.ok(Array.isArray(api.hosts), `API listing ${pkg.id} missing additive hosts array`);
    }
  });

  // ---------------------------------------------------------------------------
  // Feature #2: Richer Taxonomy (6 tests)
  // ---------------------------------------------------------------------------
  test("[F02][T1] GET /try/store/api exposes additive tags, topics, and hosts arrays on every packaged listing", async (t) => {
    const packaged = loadPackagedSeedListings();
    const h = createStoreHarness(t);
    const { status, body } = await h.getCatalog();
    assert.equal(status, 200);
    const apiById = new Map(body.listings.map((x) => [x.id, x]));

    for (const pkg of packaged) {
      const item = apiById.get(pkg.id);
      assert.ok(item, `Missing packaged listing ${pkg.id}`);
      assert.ok(Array.isArray(item.tags), `${pkg.id}.tags must be an array`);
      assert.ok(Array.isArray(item.topics), `${pkg.id}.topics must be an array`);
      assert.ok(Array.isArray(item.hosts), `${pkg.id}.hosts must be an array`);
    }
  });

  test("[F02][T1] host filler noise (cli, wasm, world) is removed from user-facing tags and represented in hosts", async (t) => {
    const packaged = loadPackagedSeedListings();
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    const apiById = new Map(body.listings.map((x) => [x.id, x]));

    const hostNoise = new Set(["cli", "wasm", "world"]);
    const noisyApps = [];
    let withNonEmptyHosts = 0;

    for (const pkg of packaged) {
      const item = apiById.get(pkg.id);
      assert.ok(Array.isArray(item?.tags), `${pkg.id} missing tags`);
      assert.ok(Array.isArray(item?.hosts), `${pkg.id} missing hosts`);
      const bad = item.tags.filter((tag) => hostNoise.has(tag));
      if (bad.length > 0) noisyApps.push(`${pkg.id}:[${bad.join(",")}]`);
      if (item.hosts.length > 0) withNonEmptyHosts += 1;
    }

    assert.equal(
      noisyApps.length,
      0,
      `Host noise (cli/wasm/world) still present in user-facing tags on ${noisyApps.length} apps (sample: ${noisyApps.slice(0, 5).join(", ")})`,
    );
    assert.ok(
      withNonEmptyHosts >= Math.floor(packaged.length * 0.8),
      `Expected >=80% of packaged apps to populate hosts facet, got ${withNonEmptyHosts}/${packaged.length}`,
    );
  });

  test("[F02][T1] utility and calculator apps carry diverse subject-area topics (>=5 distinct slugs; distinct domains get distinct topics)", async (t) => {
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    const apiById = new Map(body.listings.map((x) => [x.id, x]));

    const utilitySampleIds = [
      "trip-cost",
      "bill-split",
      "recipe-scaler",
      "paint-plan",
      "savings-goal",
      "power-cost",
      "reading-pace",
      "focus-blocks",
    ];
    const allTopics = new Set();
    let sampleWithTopics = 0;

    for (const item of body.listings) {
      if (Array.isArray(item.topics)) {
        for (const topic of item.topics) {
          assert.match(topic, SLUG_RE, `Invalid topic slug "${topic}" on ${item.id}`);
          allTopics.add(topic);
        }
      }
    }
    for (const id of utilitySampleIds) {
      const item = apiById.get(id);
      assert.ok(item, `Expected sample utility ${id}`);
      if (Array.isArray(item.topics) && item.topics.length > 0) sampleWithTopics += 1;
    }

    assert.ok(
      allTopics.size >= 5,
      `Expected >=5 distinct utility topic slugs across catalog, found ${allTopics.size}: [${[...allTopics].join(", ")}]`,
    );
    assert.ok(
      sampleWithTopics >= 6,
      `Expected >=6 of ${utilitySampleIds.length} sample utilities to have non-empty topics, got ${sampleWithTopics}`,
    );

    // Distinct domains (cooking vs finance vs home-diy) must not collapse into a single identical topic.
    const domainTopics = ["recipe-scaler", "savings-goal", "paint-plan"]
      .map((id) => (apiById.get(id)?.topics ?? []).slice().sort().join(","))
      .filter(Boolean);
    assert.ok(
      new Set(domainTopics).size >= 2,
      `Expected distinct topics across recipe-scaler, savings-goal, paint-plan; got ${JSON.stringify(domainTopics)}`,
    );
  });

  test("[F02][T1] filler genre 'indie' noise is substantially reduced (< 20 listings vs 44 baseline)", async (t) => {
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    const indieApps = body.listings.filter(
      (x) => Array.isArray(x.genres) && x.genres.includes("indie"),
    );
    assert.ok(
      indieApps.length < 20,
      `Expected filler genre "indie" reduced below 20 apps (baseline was 44), found ${indieApps.length}`,
    );
  });

  test("[F02][T1] existing primaryGenre, genres, and mechanics remain valid slugs with genres[0] === primaryGenre alongside additive M1 fields", async (t) => {
    const packaged = loadPackagedSeedListings();
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    const apiById = new Map(body.listings.map((x) => [x.id, x]));

    for (const pkg of packaged) {
      const item = apiById.get(pkg.id);
      assert.ok(item, `Missing ${pkg.id}`);
      assert.match(item.primaryGenre, SLUG_RE, `Invalid primaryGenre on ${pkg.id}`);
      assert.ok(Array.isArray(item.genres) && item.genres.length >= 1, `${pkg.id} genres empty`);
      assert.equal(item.genres[0], item.primaryGenre, `${pkg.id} genres[0] must equal primaryGenre`);
      assert.ok(Array.isArray(item.mechanics), `${pkg.id} mechanics must be array`);
      for (const m of item.mechanics) {
        assert.match(m, SLUG_RE, `Invalid mechanic slug "${m}" on ${pkg.id}`);
      }
      assert.ok(Array.isArray(item.topics), `${pkg.id} must also carry additive topics array`);
      assert.ok(Array.isArray(item.hosts), `${pkg.id} must also carry additive hosts array`);
    }
  });

  test("[F02][T1] manifest-first app.toml tags/topics declarations propagate into app-metadata.json and GET /try/store/api", async (t) => {
    const appsDir = join(ID_ROOT, "apps");
    const metadata = loadAppMetadataJson();
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    const apiById = new Map(body.listings.map((x) => [x.id, x]));

    let declaredCount = 0;
    for (const dirEntry of readdirSync(appsDir, { withFileTypes: true })) {
      if (!dirEntry.isDirectory()) continue;
      const tomlPath = join(appsDir, dirEntry.name, "app.toml");
      let raw;
      try {
        raw = readFileSync(tomlPath, "utf8");
      } catch {
        continue;
      }
      const idMatch = raw.match(/^\s*id\s*=\s*"([^"]+)"/m);
      const id = idMatch ? idMatch[1] : dirEntry.name;
      const manifestTags = parseAppTomlArrayField(raw, "tags");
      const manifestTopics = parseAppTomlArrayField(raw, "topics");
      if (manifestTags || manifestTopics) {
        declaredCount += 1;
        const meta = metadata[id];
        const api = apiById.get(id);
        assert.ok(meta, `Manifest app ${id} missing from app-metadata.json`);
        assert.ok(api, `Manifest app ${id} missing from GET /try/store/api`);
        if (manifestTags) {
          for (const tag of manifestTags) {
            assert.ok(
              Array.isArray(api.tags) && api.tags.includes(tag),
              `Manifest tag "${tag}" on ${id} did not propagate to /try/store/api`,
            );
          }
        }
        if (manifestTopics) {
          for (const topic of manifestTopics) {
            assert.ok(
              Array.isArray(api.topics) && api.topics.includes(topic),
              `Manifest topic "${topic}" on ${id} did not propagate to /try/store/api`,
            );
          }
        }
      }
    }

    // Also verify enrich_app_metadata.py honors manifest-first tags/topics (and metadata has topics/hosts).
    const enricherSrc = readFileSync(join(ID_ROOT, "scripts/enrich_app_metadata.py"), "utf8");
    const hasManifestTopicOrTagRead =
      declaredCount > 0 || (/"topics"/.test(enricherSrc) && /"hosts"/.test(enricherSrc));
    assert.ok(
      hasManifestTopicOrTagRead,
      "Expected manifest-first tags/topics support in app.toml / enrich_app_metadata.py",
    );
    const metaValues = Object.values(metadata);
    assert.ok(
      metaValues.some((m) => Array.isArray(m.topics) && m.topics.length > 0),
      "Expected app-metadata.json to contain populated topics arrays",
    );
  });

  // ---------------------------------------------------------------------------
  // Feature #3: Data-Driven Categories (5 tests)
  // ---------------------------------------------------------------------------
  test("[F03][T1] GET /try/store/api exposes non-empty string category on every listing with >5 distinct categories", async (t) => {
    const h = createStoreHarness(t);
    const { status, body } = await h.getCatalog();
    assert.equal(status, 200);
    const categories = new Set();
    for (const item of body.listings) {
      assert.equal(typeof item.category, "string", `${item.id} category must be a string`);
      assert.ok(item.category.trim().length > 0, `${item.id} category must be non-empty`);
      categories.add(item.category);
    }
    assert.ok(
      categories.size > 5,
      `Expected >5 data-driven categories in GET /try/store/api (old model had 5), found ${categories.size}: [${[...categories].join(", ")}]`,
    );
  });

  test("[F03][T1] headless Chromium #directory-category exposes >5 data-driven categories replacing hard-coded sections map", async (t) => {
    const storeClientSrc = readFileSync(join(STORE_DIR, "store.mjs"), "utf8");
    const hasLegacyHardcodedMap =
      storeClientSrc.includes("crew-calls irc phpbb") &&
      storeClientSrc.includes("atlas-notes bookmarks cal-personal");
    assert.equal(
      hasLegacyHardcodedMap,
      false,
      "store/store.mjs must replace the legacy hardcoded 5-bucket app-ID sections mapping with data-driven categories",
    );

    const server = await startLaunchpadServer(t);
    const { body } = await server.getCatalog();
    const apiCats = new Set(body.listings.map((x) => x.category).filter(Boolean));
    assert.ok(
      apiCats.size > 5,
      `Expected >5 data-driven API categories, found ${apiCats.size}`,
    );
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/" },
    );
    await waitForStoreReady(page);
    await page.click("#all-apps");
    await page.waitForSelector("#directory[open]");

    const options = await page.$$eval("#directory-category option", (els) =>
      els
        .map((o) => ({ value: o.value, label: (o.textContent || "").trim() }))
        .filter(
          (o) =>
            o.value !== "" &&
            o.value !== "copies" &&
            o.value !== "saved" &&
            !/saved/i.test(o.label),
        ),
    );

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.ok(
      options.length > 5,
      `Expected >5 data-driven categories in #directory-category (excluding All/Saved), found ${options.length}: ${JSON.stringify(options.map((o) => o.label))}`,
    );
  });

  test("[F03][T1] utilities and calculators are organized beyond a single flat 'Tools' bucket", async (t) => {
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    const apiById = new Map(body.listings.map((x) => [x.id, x]));

    const utilityIds = [
      "trip-cost",
      "recipe-scaler",
      "savings-goal",
      "paint-plan",
      "bill-split",
      "reading-pace",
      "focus-blocks",
      "power-cost",
    ];
    const utilityCategories = new Set(
      utilityIds.map((id) => apiById.get(id)?.category).filter(Boolean),
    );
    const utilityTopics = new Set(
      utilityIds.flatMap((id) => apiById.get(id)?.topics ?? []),
    );

    const server = await startLaunchpadServer(t);
    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/",
    });
    await waitForStoreReady(page);
    await page.click("#all-apps");
    await page.waitForSelector("#directory[open]");
    const dirOptions = await page.$$eval("#directory-category option", (els) =>
      els.map((o) => o.value).filter((v) => v !== "" && v !== "copies" && v !== "saved"),
    );
    assertNoPageErrors();

    assert.ok(
      utilityCategories.size >= 2 || (dirOptions.length > 5 && utilityTopics.size >= 3),
      `Expected utilities split beyond flat single bucket: API categories=${JSON.stringify([...utilityCategories])}, dirOptions=${dirOptions.length}, topics=${JSON.stringify([...utilityTopics])}`,
    );
  });

  test("[F03][T1] selecting a data-driven category in #directory-category filters #directory-list and updates URL ?category=", async (t) => {
    const server = await startLaunchpadServer(t);
    const { body } = await server.getCatalog();
    const apiCats = new Set(body.listings.map((x) => x.category).filter(Boolean));
    assert.ok(apiCats.size > 5, `Expected >5 data-driven API categories before directory filtering, found ${apiCats.size}`);

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/" },
    );
    await waitForStoreReady(page);
    await page.click("#all-apps");
    await page.waitForSelector("#directory[open]");

    const totalCount = await page.locator("#directory-list li").count();
    assert.ok(totalCount >= 100, `Expected full catalog in directory, got ${totalCount}`);

    const options = await page.$$eval("#directory-category option", (els) =>
      els
        .map((o) => ({ value: o.value, label: (o.textContent || "").trim() }))
        .filter(
          (o) =>
            o.value !== "" &&
            o.value !== "copies" &&
            o.value !== "saved" &&
            !/saved/i.test(o.label),
        ),
    );
    assert.ok(options.length > 5, `Expected >5 categories to test filtering, found ${options.length}`);

    const chosen = options[0];
    await page.selectOption("#directory-category", chosen.value);
    await page
      .waitForFunction(
        () => new URL(location.href).searchParams.has("category"),
        undefined,
        { timeout: 2000 },
      )
      .catch(() => {});
    const filteredCount = await page.locator("#directory-list li").count();
    const currentUrl = new URL(page.url());
    const urlCat = currentUrl.searchParams.get("category") || "";
    const expectedSlug = chosen.value.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.ok(
      filteredCount > 0 && filteredCount < totalCount,
      `Expected category "${chosen.value}" to filter between 1 and ${totalCount - 1}, got ${filteredCount}`,
    );
    assert.ok(
      urlCat === chosen.value || urlCat === expectedSlug,
      `Selecting category "${chosen.value}" should sync ?category= URL parameter (got "${urlCat}")`,
    );
  });

  test("[F03][T1] GENRE_CATALOG exported by src/store.mjs and store/publish.mjs are identical, valid, and deduplicated", () => {
    assert.ok(Array.isArray(SRC_GENRE_CATALOG) && SRC_GENRE_CATALOG.length > 0);
    assert.ok(Array.isArray(PUBLISH_GENRE_CATALOG) && PUBLISH_GENRE_CATALOG.length > 0);
    assert.deepEqual(
      [...SRC_GENRE_CATALOG].sort(),
      [...PUBLISH_GENRE_CATALOG].sort(),
      "src/store.mjs and store/publish.mjs GENRE_CATALOG exports must stay identical",
    );
    assert.equal(
      new Set(SRC_GENRE_CATALOG).size,
      SRC_GENRE_CATALOG.length,
      "GENRE_CATALOG must contain zero duplicates",
    );
    for (const slug of SRC_GENRE_CATALOG) {
      assert.match(slug, SLUG_RE, `Invalid GENRE_CATALOG slug: ${slug}`);
    }

    // Deduplication check: both files must NOT independently hardcode the full literal array.
    const srcStoreText = readFileSync(join(ID_EXPLORER_DIR, "src/store.mjs"), "utf8");
    const pubStoreText = readFileSync(join(ID_EXPLORER_DIR, "store/publish.mjs"), "utf8");
    const literalRe = /const\s+GENRE_CATALOG\s*=\s*(?:Object\.freeze\s*\(\s*)?\[/;
    const duplicatedInBoth = literalRe.test(srcStoreText) && literalRe.test(pubStoreText);
    assert.equal(
      duplicatedInBoth,
      false,
      "GENRE_CATALOG is still duplicated verbatim as a literal array in both src/store.mjs and store/publish.mjs",
    );
  });

  // ---------------------------------------------------------------------------
  // Feature #4: Catalog Page UX (5 tests)
  // ---------------------------------------------------------------------------
  test("[F04][T1] detail page (#detail) renders clickable tag chips for listings with tags", async (t) => {
    const server = await startLaunchpadServer(t);
    const { body } = await server.getCatalog();
    const target = body.listings.find(
      (x) => x.id === "abyss-ledger" || (Array.isArray(x.tags) && x.tags.length > 0),
    );
    assert.ok(target, "Expected a listing with tags");
    assert.ok(
      Array.isArray(target.tags) && target.tags.length > 0,
      `${target.id} must have non-empty tags`,
    );

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: `/try/store/?id=${encodeURIComponent(target.id)}` },
    );
    await waitForStoreReady(page);

    const cleanTags = target.tags.filter((tag) => !["cli", "wasm", "world"].includes(tag));
    assert.ok(cleanTags.length > 0, `${target.id} must have non-host user tags`);

    const matchedChips = await page.evaluate((tags) => {
      const NON_CHIP_IDS = new Set([
        "launch", "download", "bookmark", "add-collection",
        "view-publisher", "follow", "feature", "hide-release", "assign",
      ]);
      const nodes = Array.from(document.querySelectorAll("#detail button, #detail a"));
      return nodes
        .filter((el) => {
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
          const dt = el.dataset?.tag || "";
          const txt = (el.textContent || "").trim().toLowerCase();
          return tags.some(
            (slug) =>
              dt === slug ||
              href.includes(`tag=${encodeURIComponent(slug)}`) ||
              txt.includes(slug) ||
              txt.includes(slug.replace(/-/g, " ")),
          );
        })
        .map((el) => (el.textContent || "").trim());
    }, cleanTags);

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.ok(
      matchedChips.length >= 1,
      `Expected clickable tag chips inside #detail for ${target.id} (tags: ${cleanTags.join(", ")}), found none`,
    );
  });

  test("[F04][T1] detail page (#detail) renders clickable topic chips for utility listings with topics (trip-cost)", async (t) => {
    const server = await startLaunchpadServer(t);
    const { body } = await server.getCatalog();
    const tripCost = body.listings.find((x) => x.id === "trip-cost");
    assert.ok(tripCost, "trip-cost listing must exist");
    assert.ok(
      Array.isArray(tripCost.topics) && tripCost.topics.length > 0,
      "trip-cost must have non-empty M1 topics array",
    );

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/?id=trip-cost" },
    );
    await waitForStoreReady(page);

    const matchedTopicChips = await page.evaluate((topics) => {
      const NON_CHIP_IDS = new Set([
        "launch", "download", "bookmark", "add-collection",
        "view-publisher", "follow", "feature", "hide-release", "assign",
      ]);
      const nodes = Array.from(document.querySelectorAll("#detail button, #detail a"));
      return nodes
        .filter((el) => {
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
          const dt = el.dataset?.topic || "";
          const txt = (el.textContent || "").trim().toLowerCase();
          return topics.some(
            (slug) =>
              dt === slug ||
              href.includes(`topic=${encodeURIComponent(slug)}`) ||
              txt.includes(slug) ||
              txt.includes(slug.replace(/-/g, " ")),
          );
        })
        .map((el) => (el.textContent || "").trim());
    }, tripCost.topics);

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.ok(
      matchedTopicChips.length >= 1,
      `Expected clickable topic chip(s) in #detail for trip-cost (topics: ${tripCost.topics.join(", ")}), found none`,
    );
  });

  test("[F04][T1] detail page (#detail) renders clickable mechanic chips without truncating to 3 non-clickable spans (abyss-ledger)", async (t) => {
    const server = await startLaunchpadServer(t);
    const { body } = await server.getCatalog();
    const abyss = body.listings.find((x) => x.id === "abyss-ledger");
    assert.ok(abyss && Array.isArray(abyss.mechanics) && abyss.mechanics.length > 3);

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/?id=abyss-ledger" },
    );
    await waitForStoreReady(page);

    const clickableMechanics = await page.evaluate((mechanics) => {
      const NON_CHIP_IDS = new Set([
        "launch", "download", "bookmark", "add-collection",
        "view-publisher", "follow", "feature", "hide-release", "assign",
      ]);
      const nodes = Array.from(document.querySelectorAll("#detail button, #detail a"));
      return nodes
        .filter((el) => {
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
          const dm = el.dataset?.mechanic || "";
          const txt = (el.textContent || "").trim().toLowerCase();
          return mechanics.some(
            (slug) =>
              dm === slug ||
              href.includes(`mechanic=${encodeURIComponent(slug)}`) ||
              (href.includes("mechanic=") && (txt.includes(slug) || txt.includes(slug.replace(/-/g, " ")))) ||
              txt.includes(slug) ||
              txt.includes(slug.replace(/-/g, " ")),
          );
        })
        .map((el) => (el.textContent || "").trim());
    }, abyss.mechanics);

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.ok(
      clickableMechanics.length >= 4,
      `Expected >=4 clickable mechanic chips on abyss-ledger (has ${abyss.mechanics.length} mechanics; baseline truncated to 3 non-clickable spans), found ${clickableMechanics.length}`,
    );
  });

  test("[F04][T1] clicking a tag or topic chip on #detail filters catalog/directory and updates URL with ?tag= or ?topic=", async (t) => {
    const server = await startLaunchpadServer(t);
    const { body } = await server.getCatalog();
    const tripCost = body.listings.find((x) => x.id === "trip-cost");
    assert.ok(tripCost);
    const targetTopics = Array.isArray(tripCost.topics) ? tripCost.topics : [];
    const targetTags = Array.isArray(tripCost.tags)
      ? tripCost.tags.filter((x) => !["cli", "wasm", "world"].includes(x))
      : [];
    assert.ok(
      targetTopics.length > 0 || targetTags.length > 0,
      "trip-cost must have M1 topics or cleaned tags",
    );

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/?id=trip-cost" },
    );
    await waitForStoreReady(page);
    const totalListings = body.listings.length;

    const clickedKind = await page.evaluate(({ topics, tags }) => {
      const NON_CHIP_IDS = new Set([
        "launch", "download", "bookmark", "add-collection",
        "view-publisher", "follow", "feature", "hide-release", "assign",
      ]);
      const nodes = Array.from(document.querySelectorAll("#detail button, #detail a")).filter((el) => {
        const href = el.getAttribute("href") || "";
        return !(
          el.dataset?.genre ||
          el.classList?.contains("genre-chip") ||
          NON_CHIP_IDS.has(el.id) ||
          el.closest(".actions, .social, .names") ||
          href.includes("alias=") ||
          href.includes("namespace=")
        );
      });
      // Pass 1: prefer explicit data-topic / data-tag or ?topic= / ?tag= hrefs
      for (const el of nodes) {
        const dt = el.dataset?.topic || "";
        const href = el.getAttribute("href") || "";
        for (const slug of topics) {
          if (dt === slug || href.includes(`topic=${encodeURIComponent(slug)}`)) {
            el.click();
            return { kind: "topic", slug };
          }
        }
      }
      for (const el of nodes) {
        const dt = el.dataset?.tag || "";
        const href = el.getAttribute("href") || "";
        for (const slug of tags) {
          if (dt === slug || href.includes(`tag=${encodeURIComponent(slug)}`)) {
            el.click();
            return { kind: "tag", slug };
          }
        }
      }
      // Pass 2: fallback to text matching on remaining non-action chips
      for (const el of nodes) {
        const txt = (el.textContent || "").trim().toLowerCase();
        for (const slug of topics) {
          if (txt.includes(slug) || txt.includes(slug.replace(/-/g, " "))) {
            el.click();
            return { kind: "topic", slug };
          }
        }
      }
      for (const el of nodes) {
        const txt = (el.textContent || "").trim().toLowerCase();
        for (const slug of tags) {
          if (txt.includes(slug) || txt.includes(slug.replace(/-/g, " "))) {
            el.click();
            return { kind: "tag", slug };
          }
        }
      }
      return null;
    }, { topics: targetTopics, tags: targetTags });

    assert.ok(clickedKind, "Expected a clickable topic or tag chip inside #detail on trip-cost");

    await page
      .waitForFunction(
        () => {
          const sp = new URL(location.href).searchParams;
          return sp.has("tag") || sp.has("topic");
        },
        undefined,
        { timeout: 2000 },
      )
      .catch(() => {});
    const afterState = await page.evaluate(() => {
      const dir = document.querySelector("#directory");
      const dirOpen = Boolean(dir && dir.open);
      const count = dirOpen
        ? document.querySelectorAll("#directory-list li").length
        : document.querySelectorAll("#cards button").length;
      return { dirOpen, count, href: location.href };
    });

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.ok(
      afterState.count > 0 && afterState.count < totalListings,
      `Clicking ${clickedKind.kind} chip "${clickedKind.slug}" must filter results (got ${afterState.count}/${totalListings})`,
    );
    const url = new URL(afterState.href);
    assert.ok(
      url.searchParams.get(clickedKind.kind) === clickedKind.slug ||
        url.searchParams.has("tag") ||
        url.searchParams.has("topic"),
      `Expected URL to reflect clicked ${clickedKind.kind}="${clickedKind.slug}", got ${afterState.href}`,
    );
  });

  test("[F04][T1] ?tag=<slug> and ?topic=<slug> deep links filter catalog/directory on initial load to matching apps", async (t) => {
    const server = await startLaunchpadServer(t);
    const { body } = await server.getCatalog();

    // Find a real topic slug and a real cleaned tag slug from the API.
    const topicCounts = new Map();
    const tagCounts = new Map();
    for (const x of body.listings) {
      if (Array.isArray(x.topics)) {
        for (const tp of x.topics) topicCounts.set(tp, (topicCounts.get(tp) ?? 0) + 1);
      }
      if (Array.isArray(x.tags)) {
        for (const tg of x.tags) {
          if (!["cli", "wasm", "world"].includes(tg)) {
            tagCounts.set(tg, (tagCounts.get(tg) ?? 0) + 1);
          }
        }
      }
    }
    const topicEntry = [...topicCounts.entries()].find(([, n]) => n >= 1 && n < body.listings.length);
    const tagEntry = [...tagCounts.entries()].find(([, n]) => n >= 1 && n < body.listings.length);
    assert.ok(topicEntry, "Expected at least one selective M1 topic slug in catalog API");
    assert.ok(tagEntry, "Expected at least one selective M1 tag slug in catalog API");

    // Verify ?topic= deep link
    {
      const [topicSlug, expectedCount] = topicEntry;
      const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
        t,
        browser,
        server,
        { path: `/try/store/?topic=${encodeURIComponent(topicSlug)}` },
      );
      await waitForStoreReady(page);
      const state = await page.evaluate(() => {
        const dir = document.querySelector("#directory");
        const dirOpen = Boolean(dir && dir.open);
        const count = dirOpen
          ? document.querySelectorAll("#directory-list li").length
          : document.querySelectorAll("#cards button").length;
        return { dirOpen, count };
      });
      assertNoExternalRequests();
      assertNoPageErrors();
      assert.ok(
        state.count > 0 && state.count <= expectedCount && state.count < body.listings.length,
        `?topic=${topicSlug} should filter results to <=${expectedCount} matching apps, got ${state.count}/${body.listings.length}`,
      );
    }

    // Verify ?tag= deep link
    {
      const [tagSlug, expectedCount] = tagEntry;
      const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
        t,
        browser,
        server,
        { path: `/try/store/?tag=${encodeURIComponent(tagSlug)}` },
      );
      await waitForStoreReady(page);
      const state = await page.evaluate(() => {
        const dir = document.querySelector("#directory");
        const dirOpen = Boolean(dir && dir.open);
        const count = dirOpen
          ? document.querySelectorAll("#directory-list li").length
          : document.querySelectorAll("#cards button").length;
        return { dirOpen, count };
      });
      assertNoExternalRequests();
      assertNoPageErrors();
      assert.ok(
        state.count > 0 && state.count <= expectedCount && state.count < body.listings.length,
        `?tag=${tagSlug} should filter results to <=${expectedCount} matching apps, got ${state.count}/${body.listings.length}`,
      );
    }
  });
});
