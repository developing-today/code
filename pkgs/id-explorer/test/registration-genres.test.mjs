import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import {
  GENRE_CATALOG,
  discoverCatalog,
  discoverManifest,
  genreFallbackIcon,
  isValidGenreSlug,
  manifest,
  normalizeRegistrationGenres,
  storeActor,
  storeResponse,
} from "../src/store.mjs";
import { GENRE_CATALOG as PUBLISH_GENRE_CATALOG } from "../store/publish.mjs";
import { parseArgs, runCli } from "../scripts/launchpad-publish.mjs";
import { catalogDb } from "./catalog-db.mjs";

const here = fileURLToPath(new URL(".", import.meta.url));
const storeUiSource = readFileSync(resolve(here, "../store/store.mjs"), "utf8");
const publishUiSource = readFileSync(resolve(here, "../store/publish.mjs"), "utf8");

const artStart = storeUiSource.indexOf("// BEGIN_GENRE_ARTWORK_HELPERS");
const artEnd = storeUiSource.indexOf("// END_GENRE_ARTWORK_HELPERS", artStart);
assert.ok(artStart >= 0 && artEnd > artStart, "missing genre artwork helper markers in store/store.mjs");
const artHelperCode = storeUiSource.slice(artStart, artEnd) +
  "\nexport { isSafeTryIconUrl, resolvePrimaryGenreSlug, genreFallbackIconUrl, artworkIconCandidates, appendArtworkIconChain };";
const artHelpers = await import("data:text/javascript;base64," + Buffer.from(artHelperCode).toString("base64"));

const baseListing = {
  namespace: "g-genres",
  name: "sample-app",
  title: "Sample App",
  description: "Registration genre validation fixture",
  version: "1.0.0",
  kind: "app",
  platforms: ["Web"],
  topology: "local",
};

test("oracle: GENRE_CATALOG is sorted, canonical, excludes default, and matches store/publish.mjs", () => {
  assert.ok(GENRE_CATALOG.length >= 40);
  assert.deepEqual(GENRE_CATALOG, [...GENRE_CATALOG].sort());
  assert.equal(new Set(GENRE_CATALOG).size, GENRE_CATALOG.length);
  assert.equal(GENRE_CATALOG.includes("default"), false);
  for (const slug of GENRE_CATALOG) {
    assert.equal(isValidGenreSlug(slug), true, `invalid catalog slug: ${slug}`);
    assert.equal(genreFallbackIcon(slug), `/try/store/cabinet-icons/genres/${slug}.svg`);
  }
  assert.deepEqual(PUBLISH_GENRE_CATALOG, GENRE_CATALOG);
});

test("oracle: manifest() rejects missing, empty, uppercase/invalid, prototype-poisoned primaryGenre and malformed genres with HTTP 400", () => {
  for (const badPrimary of [
    undefined,
    null,
    "",
    "   ",
    42,
    {},
    ["arcade"],
    "ARCADE",
    "Puzzle",
    "dev_tool",
    "dev--tool",
    "-arcade",
    "arcade-",
    "a/b",
    "../arcade",
    "a b",
    "a".repeat(33),
    "__proto__",
    "constructor",
    "prototype",
    "toString",
    "valueOf",
    "hasOwnProperty",
  ]) {
    assert.throws(
      () => manifest({ ...baseListing, primaryGenre: badPrimary }),
      err => err.status === 400 && err.message === "Choose a primary genre",
      `primaryGenre=${JSON.stringify(badPrimary)}`,
    );
  }

  for (const badGenres of [
    "arcade",
    123,
    {},
    ["ARCADE"],
    ["valid", ""],
    ["valid", "__proto__"],
    ["valid", "constructor"],
    ["valid", "bad/slug"],
    ["valid", "a".repeat(33)],
    ["g1", "g2", "g3", "g4", "g5", "g6", "g7", "g8", "g9"],
  ]) {
    assert.throws(
      () => manifest({ ...baseListing, primaryGenre: "arcade", genres: badGenres }),
      err => err.status === 400,
      `genres=${JSON.stringify(badGenres)}`,
    );
  }

  // 8 distinct extras not containing primaryGenre would produce 9 total -> rejected.
  assert.throws(
    () => manifest({
      ...baseListing,
      primaryGenre: "arcade",
      genres: ["action", "puzzle", "board", "card", "dice", "rpg", "sandbox", "strategy"],
    }),
    err => err.status === 400,
  );
});

test("oracle: manifest() deduplicates genres, guarantees genres[0] === primaryGenre, and genreFallbackIcon fails closed to default.svg", () => {
  const onlyPrimary = manifest({ ...baseListing, primaryGenre: "puzzle" });
  assert.equal(onlyPrimary.primaryGenre, "puzzle");
  assert.deepEqual(onlyPrimary.genres, ["puzzle"]);

  const deduped = manifest({
    ...baseListing,
    primaryGenre: "  puzzle  ",
    genres: ["logic", "puzzle", "strategy", "logic", "board"],
  });
  assert.equal(deduped.primaryGenre, "puzzle");
  assert.deepEqual(deduped.genres, ["puzzle", "logic", "strategy", "board"]);
  assert.equal(deduped.genres[0], deduped.primaryGenre);
  assert.ok(deduped.genres.length >= 1 && deduped.genres.length <= 8);

  const customValid = normalizeRegistrationGenres("custom-genre", ["arcade", "custom-genre"]);
  assert.equal(customValid.primaryGenre, "custom-genre");
  assert.deepEqual(customValid.genres, ["custom-genre", "arcade"]);
  assert.equal(genreFallbackIcon("custom-genre"), "/try/store/cabinet-icons/genres/default.svg");
  assert.equal(genreFallbackIcon("__proto__"), "/try/store/cabinet-icons/genres/default.svg");
  assert.equal(genreFallbackIcon("../secret"), "/try/store/cabinet-icons/genres/default.svg");
  assert.equal(genreFallbackIcon(""), "/try/store/cabinet-icons/genres/default.svg");
});

test("oracle: discoverManifest() validates optional app.primary_genre and app.genres and fails closed on bad slugs", () => {
  const base = {
    app: { id: "genre-test-app", name: "Genre Test", version: "0.1.0", description: "Test" },
    program: { kind: "roc-world" },
    platforms: { supported: ["roc-world"] },
  };
  const valid = discoverManifest({
    ...base,
    app: { ...base.app, primary_genre: "tactics", genres: ["strategy", "tactics"] },
  });
  assert.equal(valid.primaryGenre, "tactics");
  assert.deepEqual(valid.genres, ["tactics", "strategy"]);
  assert.equal(valid.genreFallbackIcon, "/try/store/cabinet-icons/genres/tactics.svg");

  for (const badApp of [
    { primary_genre: "TACTICS" },
    { primary_genre: "__proto__" },
    { primary_genre: "" },
    { genres: [] },
    { genres: "tactics" },
    { genres: ["tactics", "tactics"] },
    { genres: ["BAD"] },
    { genres: ["g1", "g2", "g3", "g4", "g5", "g6", "g7", "g8", "g9"] },
  ]) {
    assert.throws(
      () => discoverManifest({ ...base, app: { ...base.app, ...badApp } }),
      err => err.status === 400,
      JSON.stringify(badApp),
    );
  }
});

test("oracle: discoverCatalog() and storeResponse() guarantee every seed listing has valid primaryGenre, genres[0] === primaryGenre, and safe icon URLs", async t => {
  const full = discoverCatalog({ includeWorldOnly: true, includeFixtures: true });
  assert.ok(full.apps.length >= 360, `expected full catalog >=360 entries, got ${full.apps.length}`);
  for (const entry of full.apps) {
    assert.ok(isValidGenreSlug(entry.primaryGenre), `${entry.id}.primaryGenre=${entry.primaryGenre}`);
    assert.ok(Array.isArray(entry.genres) && entry.genres.length >= 1, `${entry.id}.genres empty`);
    assert.equal(entry.genres[0], entry.primaryGenre, `${entry.id}.genres[0] !== primaryGenre`);
    assert.ok(entry.genres.every(isValidGenreSlug), `${entry.id}.genres contains invalid slug`);
    assert.equal(new Set(entry.genres).size, entry.genres.length, `${entry.id}.genres contains duplicates`);
    assert.ok(entry.genreFallbackIcon.startsWith("/try/store/cabinet-icons/genres/"), `${entry.id}.genreFallbackIcon`);
    assert.ok(entry.cabinetIcon.startsWith("/try/store/cabinet-icons/"), `${entry.id}.cabinetIcon`);
  }

  const db = catalogDb();
  t.after(db.close);
  const actor = await storeActor("issuer/subject", "owner@example.org", "owner@example.org");
  const res = await storeResponse(new Request("https://id.test/try/store/api"), db, actor);
  assert.equal(res.status, 200);
  const { listings } = await res.json();
  for (const id of ["flight", "crew-calls", "signal-loom", "table-workshop", "peers", "graph", "web-wasm", "garden", "driftline", "super"]) {
    const item = listings.find(x => x.id === id);
    assert.ok(item, `missing seed ${id}`);
    assert.ok(isValidGenreSlug(item.primaryGenre), `${id}.primaryGenre`);
    assert.equal(item.genres[0], item.primaryGenre, `${id}.genres[0]`);
    assert.ok(item.cabinetIcon.startsWith("/try/store/cabinet-icons/"), `${id}.cabinetIcon`);
  }
  for (const item of listings) {
    assert.ok(isValidGenreSlug(item.primaryGenre), `seed ${item.id}.primaryGenre`);
    assert.ok(Array.isArray(item.genres) && item.genres.length >= 1, `seed ${item.id}.genres`);
    assert.equal(item.genres[0], item.primaryGenre, `seed ${item.id}.genres[0]`);
  }
});

test("oracle: store artwork fallback chain goes cabinetIcon -> genre SVG -> default.svg -> glyph and rejects unsafe icon URLs", () => {
  const genreSet = new Set(GENRE_CATALOG);
  const makeNode = (tag, textContent, className) => {
    const children = [];
    const node = {
      tag,
      textContent,
      className,
      children,
      removed: false,
      src: "",
      onerror: null,
      append(...nodes) { children.push(...nodes); },
      remove() { node.removed = true; },
    };
    return node;
  };

  // Full chain: cabinetIcon -> genres/puzzle.svg -> genres/default.svg -> glyph <b>
  const art1 = makeNode("div");
  artHelpers.appendArtworkIconChain(
    art1,
    { id: "signal-loom", title: "Signal Loom", primaryGenre: "puzzle", cabinetIcon: "/try/store/cabinet-icons/signal-loom.svg" },
    "S",
    makeNode,
    genreSet,
  );
  const img1 = art1.children[0];
  assert.equal(img1.src, "/try/store/cabinet-icons/signal-loom.svg");
  img1.onerror();
  assert.equal(img1.src, "/try/store/cabinet-icons/genres/puzzle.svg");
  img1.onerror();
  assert.equal(img1.src, "/try/store/cabinet-icons/genres/default.svg");
  img1.onerror();
  assert.equal(img1.removed, true);
  assert.equal(art1.children[1].tag, "b");
  assert.equal(art1.children[1].textContent, "S");

  // Unsafe cabinetIcon values are skipped; invalid/poisoned primaryGenre falls back to default.svg
  for (const unsafeUrl of [
    "https://evil.test/icon.svg",
    "//evil.test/icon.svg",
    "javascript:alert(1)",
    "data:image/svg+xml,<svg/>",
    "/try/../secret.svg",
    "/try/store/icon.svg?x=1",
    "/try/store\\icon.svg",
  ]) {
    assert.equal(artHelpers.isSafeTryIconUrl(unsafeUrl), false, unsafeUrl);
    const urls = artHelpers.artworkIconCandidates({ primaryGenre: "__proto__", cabinetIcon: unsafeUrl }, genreSet);
    assert.deepEqual(urls, ["/try/store/cabinet-icons/genres/default.svg"]);
  }

  // Deduplication when cabinetIcon already equals the genre fallback icon
  const dedupedUrls = artHelpers.artworkIconCandidates(
    { primaryGenre: "arcade", cabinetIcon: "/try/store/cabinet-icons/genres/arcade.svg" },
    genreSet,
  );
  assert.deepEqual(dedupedUrls, [
    "/try/store/cabinet-icons/genres/arcade.svg",
    "/try/store/cabinet-icons/genres/default.svg",
  ]);

  // Hidden items go straight to glyph with no image requests
  const hiddenArt = makeNode("div");
  artHelpers.appendArtworkIconChain(
    hiddenArt,
    { id: "secret", hidden: true, primaryGenre: "arcade", cabinetIcon: "/try/store/cabinet-icons/secret.svg" },
    "H",
    makeNode,
    genreSet,
  );
  assert.equal(hiddenArt.children.length, 1);
  assert.equal(hiddenArt.children[0].tag, "b");
  assert.equal(hiddenArt.children[0].textContent, "H");

  // Zero inline <style> tags or runtime <style> injection in publish.mjs and store.mjs
  for (const [name, src] of [["store/publish.mjs", publishUiSource], ["store/store.mjs", storeUiSource]]) {
    assert.equal(/<style[\s>]/i.test(src), false, `inline <style> in ${name}`);
    assert.equal(/createElement\s*\(\s*['"`]style['"`]\s*\)/i.test(src), false, `style injection in ${name}`);
  }
});

test("oracle: launchpad-publish CLI parses and enforces strict --primary-genre and --genres flags (#3352)", async () => {
  for (const badArgv of [
    ["publish", "--manifest=m.json", "--file=a.wasm", "--primary-genre=ARCADE"],
    ["publish", "--manifest=m.json", "--file=a.wasm", "--primary-genre=__proto__"],
    ["publish", "--manifest=m.json", "--file=a.wasm", "--genres=arcade,BAD"],
    ["publish", "--manifest=m.json", "--file=a.wasm", "--genres=a,b,c,d,e,f,g,h,i"],
    ["releases", "--id=abc", "--primary-genre=arcade"],
  ]) {
    assert.throws(() => parseArgs(badArgv), err => err.exitCode === 2, JSON.stringify(badArgv));
  }

  const dir = mkdtempSync(join(tmpdir(), "launchpad-genre-cli-"));
  try {
    const manifestPath = join(dir, "manifest.json");
    const filePath = join(dir, "app.wasm");
    writeFileSync(manifestPath, JSON.stringify({ ...baseListing, namespace: "u-" + "a".repeat(64) }));
    writeFileSync(filePath, new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]));
    const plan = await runCli(
      ["publish", "--manifest", manifestPath, "--file", filePath, "--primary-genre", "puzzle", "--genres", "logic,puzzle,strategy", "--dry-run"],
      { stdout: () => {} },
    );
    assert.equal(plan.listing.primaryGenre, "puzzle");
    assert.deepEqual(plan.listing.genres, ["puzzle", "logic", "strategy"]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
