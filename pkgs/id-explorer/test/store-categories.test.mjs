import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { GENRE_CATALOG as SRC_GENRE_CATALOG } from "../src/store.mjs";
import { GENRE_CATALOG as PUBLISH_GENRE_CATALOG } from "../store/publish.mjs";

const PKG_DIR = resolve(import.meta.dirname, "..");

async function loadStoreCategorizer() {
  const src = readFileSync(resolve(PKG_DIR, "store/store.mjs"), "utf8");
  const startMarker = "// BEGIN_CATEGORY_TREE_HELPERS";
  const endMarker = "// END_CATEGORY_TREE_HELPERS";
  const start = src.indexOf(startMarker);
  const end = src.indexOf(endMarker, start);
  assert.ok(start >= 0 && end > start, "Could not locate CATEGORY_TREE helper markers in store/store.mjs");
  const code =
    src.slice(start, end) +
    "\nexport { CATEGORY_TREE, FIXTURE_APP_IDS, HOSTED_GAME_IDS, LEGACY_CATEGORY_SLUG_ALIASES, LEGACY_GAME_GENRES, categoryNode, resolveDirectoryCategorySlug };";
  const mod = await import("data:text/javascript;base64," + Buffer.from(code).toString("base64"));
  const category = (x, isRacing = false) => mod.categoryNode(x, isRacing).label;
  const categoryGroup = (x, isRacing = false) => mod.categoryNode(x, isRacing).group;
  return { ...mod, src, category, categoryGroup };
}

test("oracle: CATEGORY_TREE has >5 unique categories and zero duplicate IDs or labels", async () => {
  const { CATEGORY_TREE, src } = await loadStoreCategorizer();
  assert.ok(CATEGORY_TREE.length > 10, `Expected >10 categories in CATEGORY_TREE, got ${CATEGORY_TREE.length}`);
  assert.equal(/const sections = new Map\(/.test(src), false, "Hardcoded sections Map must be replaced by CATEGORY_TREE");

  const ids = CATEGORY_TREE.map(n => n.id);
  const labels = CATEGORY_TREE.map(n => n.label);
  assert.equal(new Set(ids).size, ids.length, "Duplicate category node IDs");
  assert.equal(new Set(labels).size, labels.length, "Duplicate category node labels");
});

test("oracle: GENRE_CATALOG is deduplicated to a single canonical reference between src/store.mjs and store/publish.mjs", () => {
  assert.strictEqual(SRC_GENRE_CATALOG, PUBLISH_GENRE_CATALOG, "GENRE_CATALOG must be the exact same shared reference");
  const srcStore = readFileSync(resolve(PKG_DIR, "src/store.mjs"), "utf8");
  assert.match(srcStore, /import\s*\{\s*GENRE_CATALOG\s*\}\s*from\s*["']\.\.\/store\/publish\.mjs["']/);
});

test("oracle: CATEGORY_TREE classifies all packaged.json apps cleanly into >5 populated categories with backward-compatible coarse categories", async () => {
  const { CATEGORY_TREE, category, categoryGroup } = await loadStoreCategorizer();
  const packaged = JSON.parse(readFileSync(resolve(PKG_DIR, "src/packaged.json"), "utf8"));
  const byId = new Map(packaged.map(entry => [entry.id, entry]));

  // Coarse category values in packaged.json stay backward-compatible.
  const allowedCoarse = new Set(["game", "utility", "tool", "simulation", "social"]);
  for (const entry of packaged) {
    assert.ok(allowedCoarse.has(entry.category), `Unexpected coarse category "${entry.category}" for ${entry.id}`);
  }

  for (const id of ["burrow", "colony", "cells", "orbit"]) {
    const entry = byId.get(id);
    assert.ok(entry, `Expected ${id} in packaged.json`);
    assert.equal(category({ ...entry, namespace: "id" }), "Examples & Fixtures", `Expected ${id} under Examples & Fixtures`);
  }

  assert.equal(category({ ...byId.get("lounge"), namespace: "id" }), "Social", "Expected graduated lounge under Social");
  assert.equal(category({ ...byId.get("loan-debt-amortizer"), namespace: "id" }), "Finance & Money");
  assert.equal(category({ ...byId.get("paint-plan"), namespace: "id" }), "Home, Cooking & Travel");
  assert.equal(category({ ...byId.get("coffee-brew-ratio"), namespace: "id" }), "Home, Cooking & Travel");
  assert.equal(category({ ...byId.get("subnet-cidr"), namespace: "id" }), "Dev & Electronics");
  assert.equal(category({ ...byId.get("aquarium-stocking"), namespace: "id" }), "Home, Cooking & Travel");
  assert.equal(category({ ...byId.get("launchpad"), namespace: "id" }), "Notes & Productivity");

  for (const id of ["checklist", "obsidian", "notebook", "bookmarks"]) {
    const entry = byId.get(id);
    assert.ok(entry, `Expected flagship ${id} in packaged.json`);
    assert.equal(category({ ...entry, namespace: "id" }), "Notes & Productivity", `Expected flagship ${id} under Notes & Productivity`);
  }

  for (const id of ["chess", "shogi", "checkers"]) {
    const entry = byId.get(id);
    assert.ok(entry, `Expected tabletop game ${id} in packaged.json`);
    assert.equal(category({ ...entry, namespace: "id" }), "Tabletop & Cards");
    assert.equal(categoryGroup({ ...entry, namespace: "id" }), "Games");
  }
  assert.equal(category({ ...byId.get("sokoban"), namespace: "id" }), "Puzzle & Logic");
  assert.equal(category({ ...byId.get("echo-spire"), namespace: "id" }), "Arcade & Action");
  assert.equal(category({ ...byId.get("abyss-ledger"), namespace: "id" }), "Strategy & Roguelikes");
  assert.equal(category({ ...byId.get("falling-sand-lab"), namespace: "id" }), "Simulations & Sandboxes");
  assert.equal(category({ id: "driftline", namespace: "id", category: "game", primaryGenre: "arcade" }), "Arcade & Action");

  const validLabels = new Set(CATEGORY_TREE.map(n => n.label));
  const counts = new Map();
  for (const entry of packaged) {
    const cat = category({ ...entry, namespace: "id" });
    assert.ok(validLabels.has(cat), `Unexpected category "${cat}" for ${entry.id}`);
    counts.set(cat, (counts.get(cat) || 0) + 1);
  }
  assert.ok(counts.size >= 10, `Expected >=10 populated categories across packaged.json, got ${counts.size}: ${[...counts.keys()].join(", ")}`);
  // Ensure calculators/tools are genuinely split rather than dumped into generic "Tools".
  assert.equal(counts.get("Tools") || 0, 0, "Packaged utilities/tools should map into specific topic categories, not generic Tools");

  assert.equal(category({ id: "chip-8", namespace: "id", kind: "cartridge-machine" }), "Cartridge machines");
  assert.equal(category({ id: "wasm-4", namespace: "id", kind: "cartridge-machine" }), "Cartridge machines");
  assert.equal(category({ id: "flock-roc", namespace: "id", kind: "fixture-subset" }), "Examples & Fixtures");
  assert.equal(category({ id: "roc-world", namespace: "id", kind: "platform" }), "Platforms");
  assert.equal(category({ id: "third-party", namespace: "g-studio", category: "game" }), "Community");
});

test("oracle: legacy ?category=viewers and ?category=tools deep links resolve cleanly and reject hostile slugs", async () => {
  const { resolveDirectoryCategorySlug } = await loadStoreCategorizer();
  const options = [
    "Touch games",
    "Games",
    "Platforms",
    "Cartridge machines",
    "Examples & Fixtures",
    "Arcade & Action",
    "Puzzle & Logic",
    "Tabletop & Cards",
    "Simulations & Sandboxes",
    "Strategy & Roguelikes",
    "Social",
    "Viewers & Media",
    "Tools",
    "Finance & Money",
    "Home, Cooking & Travel",
    "Dev & Electronics",
    "Notes & Productivity",
    "Reference & Utilities",
    "Racing & sailing",
  ];
  assert.equal(resolveDirectoryCategorySlug("viewers", options), "Viewers & Media");
  assert.equal(resolveDirectoryCategorySlug("VIEWERS", options), "Viewers & Media");
  assert.equal(resolveDirectoryCategorySlug("viewers-media", options), "Viewers & Media");
  assert.equal(resolveDirectoryCategorySlug("tools", options), "Tools");
  assert.equal(resolveDirectoryCategorySlug("games", options), "Games");
  assert.equal(resolveDirectoryCategorySlug("finance-money", options), "Finance & Money");
  assert.equal(resolveDirectoryCategorySlug("finance", options), "Finance & Money");
  assert.equal(resolveDirectoryCategorySlug("home-everyday", options), "Home, Cooking & Travel");
  // When an aliased target isn't in availableOptions, fail closed to "".
  assert.equal(resolveDirectoryCategorySlug("viewers", ["Games", "Tools"]), "");
  assert.equal(resolveDirectoryCategorySlug("tools", ["Games"]), "");
  for (const bad of ["", null, undefined, "unknown", "__proto__", "constructor", "toString", "prototype"]) {
    assert.equal(resolveDirectoryCategorySlug(bad, options), "", `bad slug=${String(bad)}`);
  }
});

test("oracle: GET /try/store/api emits data-driven CATEGORY_TREE node IDs with 100% client parity", async (t) => {
  const { CATEGORY_TREE, categoryNode, src } = await loadStoreCategorizer();
  const { deriveDataDrivenCategory, storeActor, storeResponse } = await import("../src/store.mjs");
  const { catalogDb } = await import("./catalog-db.mjs");

  const startMarker = "// BEGIN_DISCOVERY_HELPERS";
  const endMarker = "// END_DISCOVERY_HELPERS";
  const start = src.indexOf(startMarker);
  const end = src.indexOf(endMarker, start);
  assert.ok(start >= 0 && end > start, "Could not locate DISCOVERY helper markers in store/store.mjs");
  const discMod = await import(
    "data:text/javascript;base64," +
      Buffer.from(src.slice(start, end) + "\nexport { racing };").toString("base64")
  );

  const db = catalogDb();
  t.after(db.close);
  const actor = await storeActor("parity-check", "parity@example.org", "parity@example.org");
  const res = await storeResponse(new Request("https://id.test/try/store/api"), db, actor);
  assert.equal(res.status, 200);
  const { listings } = await res.json();
  assert.ok(listings.length >= 380, `Expected >=380 listings, got ${listings.length}`);

  for (const id of ["citadel-duel", "starfall-barrage"]) {
    assert.equal(listings.find(row => row.id === id)?.category, "arcade-action", id);
  }
  const validNodeIds = new Set(CATEGORY_TREE.map(n => n.id));
  const distinctCategories = new Set();
  for (const listing of listings) {
    assert.equal(typeof listing.category, "string", `${listing.id}: missing category`);
    assert.ok(validNodeIds.has(listing.category), `${listing.id}: category "${listing.category}" not in CATEGORY_TREE`);
    distinctCategories.add(listing.category);

    const clientNode = categoryNode(listing, discMod.racing(listing));
    assert.equal(
      listing.category,
      clientNode.id,
      `${listing.id}: API category "${listing.category}" != client CATEGORY_TREE node "${clientNode.id}"`,
    );
    assert.equal(
      deriveDataDrivenCategory(listing),
      listing.category,
      `${listing.id}: deriveDataDrivenCategory must be idempotent`,
    );
  }
  assert.ok(
    distinctCategories.size >= 14,
    `Expected >=14 distinct data-driven API categories, got ${distinctCategories.size}: ${[...distinctCategories].join(", ")}`,
  );
  // Community-published listings without explicit category default to "community".
  assert.equal(deriveDataDrivenCategory({ id: "user-app", namespace: "u-123" }), "community");
});
