import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { after, before, describe, test } from "node:test";

import {
  ID_EXPLORER_DIR,
  ID_ROOT,
  PROTO_KEYS,
  SLUG_RE,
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
      timeout: 30_000,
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

describe("Tier 2 — M1 Boundaries, Corner Cases & Robustness (Features #1–#4)", () => {
  let browser;

  before(async () => {
    browser = await launchSharedBrowser();
  });

  after(async () => {
    await closeSharedBrowser(browser);
  });

  // ---------------------------------------------------------------------------
  // Feature #1 Boundaries (5 tests)
  // ---------------------------------------------------------------------------
  test("[F01][T2] enrich_app_metadata.py rejects unknown CLI flag with non-zero exit (#3352 contract)", () => {
    const res = runSubprocess(
      "python3",
      ["-I", join(ID_ROOT, "scripts/enrich_app_metadata.py"), "--unknown-flag-xyz"],
      ID_EXPLORER_DIR,
    );
    assert.notEqual(res.status, 0, "Unknown CLI flag must exit non-zero");
  });

  test("[F01][T2] enrich_app_metadata.py rejects conflicting --write --check flags with non-zero exit", () => {
    const res = runSubprocess(
      "python3",
      ["-I", join(ID_ROOT, "scripts/enrich_app_metadata.py"), "--write", "--check"],
      ID_EXPLORER_DIR,
    );
    assert.notEqual(res.status, 0, "Mutually exclusive flags must exit non-zero");
  });

  test("[F01][T2] catalog.py rejects unknown flag and missing mode flag with non-zero exit", () => {
    const unknown = runSubprocess(
      "python3",
      ["-I", join(ID_EXPLORER_DIR, "catalog.py"), "--bogus-arg"],
      ID_EXPLORER_DIR,
    );
    const missing = runSubprocess(
      "python3",
      ["-I", join(ID_EXPLORER_DIR, "catalog.py")],
      ID_EXPLORER_DIR,
    );
    assert.notEqual(unknown.status, 0, "catalog.py must reject unknown flags");
    assert.notEqual(missing.status, 0, "catalog.py must require --check or --write");
  });

  test("[F01][T2] GET /try/store/api?discovery=1 returns valid schema with zero duplicate app IDs", async (t) => {
    const h = createStoreHarness(t);
    const { status, body } = await h.getCatalog(h.actors.alice, "discovery=1");
    assert.equal(status, 200);
    assert.equal(body.schema, "id.store-discovery/v1");
    const items = body.apps ?? body.listings ?? [];
    assert.ok(Array.isArray(items) && items.length >= 380);
    const ids = items.map((x) => x.id);
    assert.equal(new Set(ids).size, ids.length, "Discovery catalog must contain zero duplicate IDs");
  });

  test("[F01][T2] every packaged listing cabinetIcon resolves to an existing SVG file on disk", () => {
    const metadata = loadAppMetadataJson();
    const packaged = loadPackagedSeedListings();
    const missing = [];
    for (const pkg of packaged) {
      const icon = pkg.cabinetIcon || metadata[pkg.id]?.cabinetIcon;
      if (!icon || !icon.startsWith("/try/store/")) {
        missing.push(`${pkg.id}:invalid(${icon})`);
        continue;
      }
      const diskPath = join(ID_EXPLORER_DIR, icon.slice("/try/".length));
      if (!existsSync(diskPath)) missing.push(`${pkg.id}:${diskPath}`);
    }
    assert.deepEqual(
      missing.slice(0, 10),
      [],
      `Missing cabinetIcon SVG assets (${missing.length} total): ${missing.slice(0, 5).join(", ")}`,
    );
  });

  // ---------------------------------------------------------------------------
  // Feature #2 Boundaries (5 tests)
  // ---------------------------------------------------------------------------
  test("[F02][T2] all tags, topics, and hosts slugs across GET /try/store/api match strict slug grammar with zero duplicates or prototype keys", async (t) => {
    const packaged = loadPackagedSeedListings();
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    const apiById = new Map(body.listings.map((x) => [x.id, x]));

    for (const pkg of packaged) {
      const item = apiById.get(pkg.id);
      assert.ok(Array.isArray(item.topics), `${pkg.id} missing topics array`);
      assert.ok(Array.isArray(item.hosts), `${pkg.id} missing hosts array`);
      for (const field of ["tags", "topics", "hosts", "genres"]) {
        const arr = item[field];
        assert.ok(Array.isArray(arr), `${pkg.id}.${field} must be an array`);
        assert.equal(new Set(arr).size, arr.length, `${pkg.id}.${field} must have zero duplicates`);
        for (const slug of arr) {
          assert.equal(typeof slug, "string");
          assert.match(slug, SLUG_RE, `${pkg.id}.${field} invalid slug: "${slug}"`);
          assert.equal(PROTO_KEYS.has(slug), false, `${pkg.id}.${field} must not contain proto key "${slug}"`);
        }
      }
    }
  });

  test("[F02][T2] non-utility game listings expose clean array types for topics/hosts without null/undefined entries", async (t) => {
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    for (const gameId of ["chess", "sokoban", "abyss-ledger"]) {
      const item = body.listings.find((x) => x.id === gameId);
      assert.ok(item, `Missing game ${gameId}`);
      assert.ok(Array.isArray(item.topics), `${gameId}.topics must be an array (empty or populated)`);
      assert.ok(Array.isArray(item.hosts), `${gameId}.hosts must be an array`);
      assert.ok(Array.isArray(item.tags), `${gameId}.tags must be an array`);
      for (const v of [...item.topics, ...item.hosts, ...item.tags]) {
        assert.equal(typeof v, "string");
        assert.ok(v.length > 0);
      }
    }
  });

  test("[F02][T2] publish manifest rejects malformed primaryGenre, prototype-pollution genre keys, and invalid genre arrays with HTTP 400", async (t) => {
    const h = createStoreHarness(t);
    const badPayloads = [
      { primaryGenre: "" },
      { primaryGenre: "__proto__" },
      { primaryGenre: "UPPERCASE" },
      { primaryGenre: "has spaces" },
      { primaryGenre: "../escape" },
      { primaryGenre: "puzzle", genres: "not-an-array" },
      { primaryGenre: "puzzle", genres: ["constructor"] },
    ];
    for (const override of badPayloads) {
      const res = await h.publishApp(override, h.actors.alice);
      assert.equal(
        res.status,
        400,
        `Expected HTTP 400 for malformed taxonomy payload ${JSON.stringify(override)}, got ${res.status}`,
      );
    }
  });

  test("[F02][T2] GET /try/store/api?discovery=1&host=invalid-host fails cleanly without HTTP 500", async (t) => {
    const h = createStoreHarness(t);
    const res = await h.getCatalog(h.actors.alice, "discovery=1&host=invalid-nonexistent-host");
    assert.ok(
      res.status === 400 || (res.status === 200 && Array.isArray(res.body.apps ?? res.body.listings)),
      `Invalid host filter should return 400 or valid empty discovery response (never 500), got ${res.status}`,
    );
    assert.notEqual(res.status, 500);
  });

  test("[F02][T2] GET /try/store/api listings have no uppercase, whitespace-padded, or empty strings in taxonomy arrays", async (t) => {
    const packaged = loadPackagedSeedListings();
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    const apiById = new Map(body.listings.map((x) => [x.id, x]));

    for (const pkg of packaged) {
      const item = apiById.get(pkg.id);
      assert.ok(Array.isArray(item.topics), `${pkg.id} missing topics`);
      assert.ok(Array.isArray(item.hosts), `${pkg.id} missing hosts`);
      for (const field of ["tags", "topics", "hosts", "genres", "mechanics"]) {
        const arr = item[field];
        if (!Array.isArray(arr)) continue;
        for (const s of arr) {
          assert.equal(s, s.trim().toLowerCase(), `${pkg.id}.${field} contains non-normalized value "${s}"`);
          assert.ok(s.length > 0 && s.length <= 48, `${pkg.id}.${field} invalid length for "${s}"`);
        }
      }
    }
  });

  // ---------------------------------------------------------------------------
  // Feature #3 Boundaries (5 tests)
  // ---------------------------------------------------------------------------
  test("[F03][T2] unknown ?category=nonexistent-cat-xyz deep link loads cleanly with zero page errors", async (t) => {
    const server = await startLaunchpadServer(t);
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/?category=nonexistent-cat-xyz" },
    );
    await waitForStoreReady(page, { allowEmpty: true });
    assertNoExternalRequests();
    assertNoPageErrors();
    const bodyText = await page.textContent("body");
    assert.doesNotMatch(bodyText || "", /\bNaN\b|\bundefined\b/);
  });

  test("[F03][T2] poisoned ?category=__proto__ and ?category=constructor deep links do not throw or pollute prototypes", async (t) => {
    const server = await startLaunchpadServer(t);
    for (const bad of ["__proto__", "constructor", "toString"]) {
      const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
        t,
        browser,
        server,
        { path: `/try/store/?category=${encodeURIComponent(bad)}` },
      );
      await waitForStoreReady(page, { allowEmpty: true });
      const polluted = await page.evaluate(() => ({}.polluted !== undefined));
      assertNoExternalRequests();
      assertNoPageErrors();
      assert.equal(polluted, false);
    }
  });

  test("[F03][T2] every data-driven category in #directory-category filters to >=1 listing (no dead empty categories)", async (t) => {
    const server = await startLaunchpadServer(t);
    const { body } = await server.getCatalog();
    const apiCats = new Set(body.listings.map((x) => x.category).filter(Boolean));
    assert.ok(apiCats.size > 5, `Expected >5 data-driven API categories, found ${apiCats.size}`);

    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/",
    });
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
    assert.ok(options.length > 5, `Expected >5 data-driven categories, found ${options.length}`);

    for (const opt of options) {
      await page.selectOption("#directory-category", opt.value);
      const count = await page.locator("#directory-list li").count();
      assert.ok(
        count >= 1,
        `Category "${opt.label}" (${opt.value}) rendered 0 listings (dead category)`,
      );
    }
    assertNoPageErrors();
  });

  test("[F03][T2] #directory-reset clears active category filter and restores full directory count", async (t) => {
    const server = await startLaunchpadServer(t);
    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/",
    });
    await waitForStoreReady(page);
    await page.click("#all-apps");
    await page.waitForSelector("#directory[open]");

    const total = await page.locator("#directory-list li").count();
    const firstVal = await page.$$eval(
      "#directory-category option",
      (els) => els.find((o) => o.value && o.value !== "copies" && o.value !== "saved")?.value || "",
    );
    assert.ok(firstVal);

    await page.selectOption("#directory-category", firstVal);
    const filtered = await page.locator("#directory-list li").count();
    assert.ok(filtered > 0 && filtered < total);

    await page.click("#directory-reset");
    const restored = await page.locator("#directory-list li").count();
    assertNoPageErrors();
    assert.equal(restored, total, "#directory-reset must restore full directory count");
  });

  test("[F03][T2] category distribution covers all listings with zero undefined/null/blank values and >5 categories", async (t) => {
    const h = createStoreHarness(t);
    const { body } = await h.getCatalog();
    const cats = new Set();
    for (const item of body.listings) {
      assert.equal(typeof item.category, "string");
      const trimmed = item.category.trim();
      assert.ok(trimmed.length > 0 && trimmed !== "undefined" && trimmed !== "null");
      cats.add(trimmed);
    }
    assert.ok(cats.size > 5, `Expected >5 distinct categories across catalog, got ${cats.size}`);
  });

  // ---------------------------------------------------------------------------
  // Feature #4 Boundaries (5 tests)
  // ---------------------------------------------------------------------------
  test("[F04][T2] poisoned ?tag=__proto__&topic=../bad deep links fail closed with zero page errors", async (t) => {
    const server = await startLaunchpadServer(t);
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/?tag=__proto__&topic=../bad" },
    );
    await waitForStoreReady(page, { allowEmpty: true });

    const polluted = await page.evaluate(() => ({}.polluted !== undefined));
    assertNoExternalRequests();
    assertNoPageErrors();
    assert.equal(polluted, false);
  });

  test("[F04][T2] ?tag=nonexistent-slug-99999 deep link handles zero/unknown tag gracefully without crashing", async (t) => {
    const server = await startLaunchpadServer(t);
    const { body } = await server.getCatalog();
    // Ensure M1 taxonomy is present so this tests real tag deep-link handling rather than main ignoring ?tag=.
    assert.ok(
      body.listings.some((x) => Array.isArray(x.topics) && x.topics.length > 0),
      "M1 taxonomy must be present to validate ?tag= boundary handling",
    );

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/?tag=nonexistent-slug-99999" },
    );
    await waitForStoreReady(page, { allowEmpty: true });
    const bodyText = await page.textContent("body");
    assertNoExternalRequests();
    assertNoPageErrors();
    assert.doesNotMatch(bodyText || "", /\bNaN\b|\bundefined\b/);
  });

  test("[F04][T2] #directory exposes tag and/or topic filter controls that narrow results and reset via #directory-reset", async (t) => {
    const server = await startLaunchpadServer(t);
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/" },
    );
    await waitForStoreReady(page);
    await page.click("#all-apps");
    await page.waitForSelector("#directory[open]");

    const total = await page.locator("#directory-list li").count();
    const filterInfo = await page.evaluate(() => {
      const dir = document.querySelector("#directory");
      const selects = Array.from(dir.querySelectorAll("select")).filter((s) =>
        /tag|topic/i.test(`${s.id} ${s.getAttribute("aria-label") || ""} ${s.name || ""}`),
      );
      const chipBtns = Array.from(dir.querySelectorAll("button[data-tag], button[data-topic]"));
      return {
        selectIds: selects.map((s) => ({
          id: s.id,
          firstValue: Array.from(s.options).find((o) => o.value)?.value || "",
        })),
        chipCount: chipBtns.length,
      };
    });

    assert.ok(
      filterInfo.selectIds.some((s) => s.firstValue) || filterInfo.chipCount > 0,
      "Expected tag or topic filter control inside #directory",
    );

    if (filterInfo.selectIds.some((s) => s.firstValue)) {
      const target = filterInfo.selectIds.find((s) => s.firstValue);
      await page.selectOption(`#${target.id}`, target.firstValue);
    } else {
      await page.locator("#directory button[data-tag], #directory button[data-topic]").first().click();
    }
    await page.waitForTimeout(100);
    const narrowed = await page.locator("#directory-list li").count();
    assert.ok(narrowed > 0 && narrowed < total, `Expected narrowed list (1..${total - 1}), got ${narrowed}`);

    await page.click("#directory-reset");
    await page.waitForTimeout(100);
    const restored = await page.locator("#directory-list li").count();
    assertNoExternalRequests();
    assertNoPageErrors();
    assert.equal(restored, total, "#directory-reset must clear tag/topic filters");
  });

  test("[F04][T2] switching between detail pages updates tag/topic/mechanic chips without leaking previous app's chips", async (t) => {
    const server = await startLaunchpadServer(t);
    const { body } = await server.getCatalog();
    const trip = body.listings.find((x) => x.id === "trip-cost");
    assert.ok(Array.isArray(trip?.topics) && trip.topics.length > 0, "trip-cost must have M1 topics");

    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/?id=trip-cost",
    });
    await waitForStoreReady(page);
    const tripChips = await page.$$eval("#detail button, #detail a", (els) =>
      els.map((e) => (e.textContent || "").trim().toLowerCase()),
    );

    await page.goto(`${server.baseUrl}/try/store/?id=chess`, { waitUntil: "domcontentloaded" });
    await waitForStoreReady(page);
    const chessChips = await page.$$eval("#detail button, #detail a", (els) =>
      els.map((e) => (e.textContent || "").trim().toLowerCase()),
    );

    assertNoPageErrors();
    // Verify trip-cost-only topic slugs don't leak onto chess.
    const chess = body.listings.find((x) => x.id === "chess");
    const chessTopics = new Set(chess?.topics ?? []);
    for (const tp of trip.topics) {
      if (!chessTopics.has(tp)) {
        assert.equal(
          chessChips.includes(tp),
          false,
          `trip-cost topic "${tp}" leaked onto chess detail chips`,
        );
      }
    }
    assert.ok(tripChips.length > 0 && chessChips.length > 0);
  });

  test("[F04][T2] XSS-like ?tag=<script>alert(1)</script> deep link is safely rejected without script execution", async (t) => {
    const server = await startLaunchpadServer(t);
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/?tag=%3Cscript%3Ewindow.__xss%3D1%3C%2Fscript%3E" },
    );
    await waitForStoreReady(page, { allowEmpty: true });

    const xssCheck = await page.evaluate(() => ({
      executed: Boolean(window.__xss),
      injectedScripts: Array.from(document.querySelectorAll("script")).filter((s) =>
        (s.textContent || "").includes("__xss"),
      ).length,
    }));

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.equal(xssCheck.executed, false);
    assert.equal(xssCheck.injectedScripts, 0);
  });
});
