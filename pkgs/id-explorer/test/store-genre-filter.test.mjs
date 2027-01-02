import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(new URL(".", import.meta.url));
const storeDir = resolve(here, "../store");
const storeSrc = readFileSync(resolve(storeDir, "store.mjs"), "utf8");
const indexHtml = readFileSync(resolve(storeDir, "index.html"), "utf8");
const storeCss = readFileSync(resolve(storeDir, "store.css"), "utf8");

const startMarker = "// BEGIN_GENRE_FILTER_HELPERS";
const endMarker = "// END_GENRE_FILTER_HELPERS";
const start = storeSrc.indexOf(startMarker);
const end = storeSrc.indexOf(endMarker, start);
assert.ok(start >= 0 && end > start, "missing genre filter helper markers in store/store.mjs");
const helperCode =
  storeSrc.slice(start, end) +
  "\nexport { collectGenreCounts, genreDisplayLabel, matchesGenreFilter, parseGenreParam };";
const genre = await import("data:text/javascript;base64," + Buffer.from(helperCode).toString("base64"));

test("oracle: collectGenreCounts deduplicates per listing, sorts ascending, skips hidden and invalid slugs", () => {
  assert.deepEqual(genre.collectGenreCounts(null), []);
  assert.deepEqual(genre.collectGenreCounts([]), []);

  const items = [
    { id: "a", primaryGenre: "arcade", genres: ["arcade", "arcade", "action"] },
    { id: "b", primaryGenre: "puzzle", genres: ["puzzle", "logic", "action"] },
    { id: "c", primaryGenre: "dev-tool", genres: ["dev-tool", "productivity"] },
    { id: "d", hidden: true, primaryGenre: "arcade", genres: ["secret-genre"] },
    {
      id: "e",
      primaryGenre: "__proto__",
      genres: [
        "constructor",
        "prototype",
        "toString",
        "valueOf",
        "hasOwnProperty",
        "UPPERCASE",
        "../bad",
        "a--b",
        "-lead",
        "trail-",
        "a".repeat(33),
        "",
        42,
        null,
        "rpg",
      ],
    },
    null,
    undefined,
    "not-an-object",
  ];

  assert.deepEqual(genre.collectGenreCounts(items), [
    { slug: "action", count: 2 },
    { slug: "arcade", count: 1 },
    { slug: "dev-tool", count: 1 },
    { slug: "logic", count: 1 },
    { slug: "productivity", count: 1 },
    { slug: "puzzle", count: 1 },
    { slug: "rpg", count: 1 },
  ]);
});

test("oracle (PBT): collectGenreCounts invariants hold across duplicated/shuffled genre lists", () => {
  const pool = ["arcade", "puzzle", "rpg", "dev-tool", "mmorpg", "bbs-door", "beat-em-up"];
  let seed = 0x9e3779b9;
  const rand = n => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return (seed >>> 8) % n;
  };

  for (let trial = 0; trial < 200; trial++) {
    const count = rand(12);
    const items = [];
    for (let i = 0; i < count; i++) {
      const primary = pool[rand(pool.length)];
      const extraLen = rand(5);
      const genres = [primary];
      for (let j = 0; j < extraLen; j++) genres.push(pool[rand(pool.length)]);
      items.push({ id: `item-${i}`, primaryGenre: primary, genres, hidden: rand(5) === 0 });
    }
    const result = genre.collectGenreCounts(items);
    const duplicated = items.map(it => ({ ...it, genres: [...it.genres, ...it.genres, it.primaryGenre] }));
    assert.deepEqual(genre.collectGenreCounts(duplicated), result);
    const visibleCount = items.filter(it => !it.hidden).length;
    const slugs = result.map(r => r.slug);
    assert.deepEqual(slugs, [...slugs].sort());
    assert.equal(new Set(slugs).size, slugs.length);
    for (const row of result) {
      assert.ok(row.count >= 1 && row.count <= visibleCount);
    }
  }
});

test("oracle: matchesGenreFilter allows empty, matches primary/secondary genres, and fails closed on invalid slugs", () => {
  const item = { id: "sample", primaryGenre: "arcade", genres: ["arcade", "action", "roguelike"] };

  // Empty / unset matches all.
  assert.equal(genre.matchesGenreFilter(item, ""), true);
  assert.equal(genre.matchesGenreFilter(item, null), true);
  assert.equal(genre.matchesGenreFilter(item, undefined), true);
  assert.equal(genre.matchesGenreFilter({}, ""), true);

  // Matches primaryGenre and secondary genres.
  assert.equal(genre.matchesGenreFilter(item, "arcade"), true);
  assert.equal(genre.matchesGenreFilter(item, "action"), true);
  assert.equal(genre.matchesGenreFilter(item, "roguelike"), true);
  assert.equal(genre.matchesGenreFilter({ id: "primary-only", primaryGenre: "puzzle" }, "puzzle"), true);

  // Mismatch.
  assert.equal(genre.matchesGenreFilter(item, "puzzle"), false);
  assert.equal(genre.matchesGenreFilter({}, "arcade"), false);
  assert.equal(genre.matchesGenreFilter(null, "arcade"), false);
  assert.equal(genre.matchesGenreFilter(undefined, "arcade"), false);

  // Invalid / poisoned / oversized slugs fail closed.
  for (const badSlug of [
    "ARCADE",
    " arcade",
    "arcade ",
    "   ",
    "__proto__",
    "constructor",
    "prototype",
    "toString",
    "tostring",
    "valueOf",
    "hasOwnProperty",
    "../arcade",
    "a/b",
    "a--b",
    "-arcade",
    "arcade-",
    "a".repeat(33),
    42,
    {},
    ["arcade"],
  ]) {
    assert.equal(genre.matchesGenreFilter(item, badSlug), false, `badSlug=${JSON.stringify(badSlug)}`);
  }
});

test("oracle: parseGenreParam validates ?genre safely, lowercases/trims, and rejects traversal/proto/oversized values", () => {
  assert.equal(genre.parseGenreParam("?genre=arcade"), "arcade");
  assert.equal(genre.parseGenreParam("genre=dev-tool"), "dev-tool");
  assert.equal(genre.parseGenreParam("?id=sokoban&genre=%20Beat-Em-Up%20&tab=featured"), "beat-em-up");
  assert.equal(genre.parseGenreParam("?genre=" + "a".repeat(32)), "a".repeat(32));

  for (const badSearch of [
    "",
    null,
    undefined,
    "?id=sokoban",
    "?genre=",
    "?genre=%20%20",
    "?genre=../arcade",
    "?genre=a/b",
    "?genre=a%2Fb",
    "?genre=a--b",
    "?genre=-arcade",
    "?genre=arcade-",
    "?genre=foo%20bar",
    "?genre=foo_bar",
    "?genre=arcade%3Cscript%3E",
    "?genre=__proto__",
    "?genre=__PROTO__",
    "?genre=constructor",
    "?genre=prototype",
    "?genre=toString",
    "?genre=valueOf",
    "?genre=hasOwnProperty",
    "?genre=" + "a".repeat(33),
  ]) {
    assert.equal(genre.parseGenreParam(badSearch), "", `search=${JSON.stringify(badSearch)}`);
  }
});

test("oracle: genreDisplayLabel formats special acronyms and hyphenated slugs cleanly", () => {
  assert.equal(genre.genreDisplayLabel("dev-tool"), "Dev tool");
  assert.equal(genre.genreDisplayLabel("mmorpg"), "MMORPG");
  assert.equal(genre.genreDisplayLabel("rpg"), "RPG");
  assert.equal(genre.genreDisplayLabel("bbs-door"), "BBS door");
  assert.equal(genre.genreDisplayLabel("beat-em-up"), "Beat 'em up");
  assert.equal(genre.genreDisplayLabel("arcade"), "Arcade");
  assert.equal(genre.genreDisplayLabel("action-roguelike"), "Action roguelike");
  assert.equal(genre.genreDisplayLabel("push-your-luck"), "Push your luck");
  assert.equal(genre.genreDisplayLabel("  DEV-TOOL  "), "Dev tool");
  assert.equal(genre.genreDisplayLabel("__proto__"), "");
  assert.equal(genre.genreDisplayLabel("../bad"), "");
  assert.equal(genre.genreDisplayLabel(""), "");
  assert.equal(genre.genreDisplayLabel(null), "");
});

test("oracle: store genre filter markup, button chips, CSS focus/forced-colors, and zero inline <style>", () => {
  // Zero inline <style> tags or runtime <style> injection.
  for (const [name, content] of [["store/index.html", indexHtml], ["store/store.mjs", storeSrc]]) {
    assert.equal(/<style[\s>]/i.test(content), false, `inline <style> found in ${name}`);
    assert.equal(/createElement\s*\(\s*['"`]style['"`]\s*\)/i.test(content), false, `runtime <style> injection in ${name}`);
  }

  // #directory-genre markup sits right next to #directory-category with required label and default option.
  assert.ok(
    /<select\s+id="directory-category"[^>]*>[\s\S]*?<\/select>\s*<select\s+id="directory-genre"\s+aria-label="Filter by genre">\s*<option\s+value="">All genres<\/option>\s*<\/select>/.test(indexHtml),
    "#directory-genre select with aria-label and All genres option must follow #directory-category",
  );

  // Wiring checks in store.mjs.
  assert.ok(storeSrc.includes("collectGenreCounts(entries())"), "directory genre options must use collectGenreCounts(entries())");
  assert.ok(storeSrc.includes("matchesGenreFilter(x, genre)"), "filteredDirectoryRows must apply matchesGenreFilter");
  assert.ok(storeSrc.includes("matchesGenreFilter(x, activeGenre)"), "browse() must apply matchesGenreFilter");
  assert.ok(storeSrc.includes("parseGenreParam(location.search)"), "start() must parse ?genre with parseGenreParam");
  assert.ok(storeSrc.includes('url.searchParams.set("genre",genre)'), "directoryAddress must sync genre query param");
  assert.ok(storeSrc.includes('url.searchParams.set("genre",activeGenre)'), "show() must preserve active genre query param");

  // Detail pane renders clickable <button type="button"> .genre-chip elements via button() helper.
  assert.ok(
    /button\(\s*genreDisplayLabel\(g\)\s*,\s*\(\)\s*=>\s*filterByGenre\(g\)\s*,\s*""\s*,\s*"meta-chip genre-chip"\s*\)/.test(storeSrc),
    "detail pane must render genre chips as clickable buttons via button()",
  );
  assert.ok(storeSrc.includes("chip.dataset.genre = g"), "genre chips must expose data-genre attribute");
  assert.ok(storeSrc.includes('chip.setAttribute("aria-pressed", String(activeGenre === g))'), "genre chips must expose aria-pressed");

  // CSS rules in store.css.
  assert.ok(storeCss.includes("#directory-genre"), "#directory-genre CSS missing");
  assert.ok(storeCss.includes(".genre-chip"), ".genre-chip CSS missing");
  assert.ok(storeCss.includes(".genre-chip:focus-visible"), ".genre-chip:focus-visible CSS missing");
  assert.ok(storeCss.includes("#directory-genre:focus-visible"), "#directory-genre:focus-visible CSS missing");
  assert.ok(storeCss.includes('.genre-chip[aria-pressed="true"]'), ".genre-chip[aria-pressed=true] CSS missing");
  assert.ok(storeCss.includes("@media (forced-colors: active)"), "forced-colors media query missing");
});

test("regression: small card hover-GIF 404 restores static screenshot instead of removing image", async () => {
  const artStart = storeSrc.indexOf("// BEGIN_GENRE_ARTWORK_HELPERS");
  const artEnd = storeSrc.indexOf("// END_GENRE_ARTWORK_HELPERS", artStart);
  assert.ok(artStart >= 0 && artEnd > artStart, "missing genre artwork helper markers in store/store.mjs");
  const artCode = storeSrc.slice(artStart, artEnd) + "\nexport { bindArtworkMediaFallback };";
  const artHelpers = await import("data:text/javascript;base64," + Buffer.from(artCode).toString("base64"));

  const listeners = new Map();
  const art = {
    addEventListener(type, fn) { listeners.set(type, fn); },
  };
  let removed = false;
  const image = {
    isConnected: true,
    src: "",
    onerror: null,
    remove() { removed = true; this.isConnected = false; },
  };
  const screenshotUrl = "/try/store/screenshots/pacifism.png";
  const demoGifUrl = "/try/store/demos/pacifism.gif";

  artHelpers.bindArtworkMediaFallback(art, image, {
    small: true,
    mediaChain: [screenshotUrl],
    screenshotUrl,
    demoGifUrl,
  });
  assert.equal(image.src, screenshotUrl);

  // Hover swaps to demo GIF
  listeners.get("mouseenter")();
  assert.equal(image.src, demoGifUrl);

  // Demo GIF 404s -> must restore static screenshot and NOT remove the image
  image.onerror();
  assert.equal(removed, false, "404 on hover GIF must not remove working static screenshot");
  assert.equal(image.isConnected, true);
  assert.equal(image.src, screenshotUrl);

  // Subsequent hovers must not swap back to the broken GIF
  listeners.get("mouseleave")();
  listeners.get("mouseenter")();
  assert.equal(image.src, screenshotUrl);
});
