import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import test from "node:test";
import { hasArcadeControls } from "../super/arcade-games.mjs";

const PKG_DIR = resolve(import.meta.dirname, "..");

async function extractStoreCategorizer() {
  const src = readFileSync(resolve(PKG_DIR, "store/store.mjs"), "utf8");
  const startMarker = "// BEGIN_CATEGORY_TREE_HELPERS";
  const endMarker = "// END_CATEGORY_TREE_HELPERS";
  const start = src.indexOf(startMarker);
  const end = src.indexOf(endMarker, start);
  assert.ok(start >= 0 && end > start, "Expected CATEGORY_TREE helper markers in store/store.mjs");

  const raceTitlesMatch = src.match(/const RACE_TITLES = (\[[\s\S]*?\]);/);
  assert.ok(raceTitlesMatch, "Expected RACE_TITLES in store/store.mjs");
  const recommendableMatch = src.match(/function recommendable\(x\) \{[\s\S]*?\n\}/);
  assert.ok(recommendableMatch, "Expected recommendable() in store/store.mjs");
  const racingMatch = src.match(/function racing\(x\) \{[\s\S]*?\n\}/);
  assert.ok(racingMatch, "Expected racing() in store/store.mjs");
  const categoryMatch = src.match(/function category\(x\) \{[\s\S]*?\n\}/);
  assert.ok(categoryMatch, "Expected category() in store/store.mjs");
  const groupMatch = src.match(/function categoryGroup\(x\) \{[\s\S]*?\n\}/);
  assert.ok(groupMatch, "Expected categoryGroup() in store/store.mjs");
  const isGameCatMatch = src.match(/function isGameCategory\(x\) \{[\s\S]*?\n\}/);
  assert.ok(isGameCatMatch, "Expected isGameCategory() in store/store.mjs");

  const gameMatch = src.match(/function isGame\(x\) \{[\s\S]*?\n\}/);
  assert.ok(gameMatch);
  const code = `
    ${src.slice(start, end)}
    const RACE_TITLES = ${raceTitlesMatch[1]};
    ${recommendableMatch[0]}
    ${racingMatch[0]}
    ${categoryMatch[0]}
    ${groupMatch[0]}
    ${isGameCatMatch[0]}
    ${gameMatch[0]}
    export { isGame, CATEGORY_TREE, FIXTURE_APP_IDS, HOSTED_GAME_IDS, LEGACY_GAME_GENRES, category, categoryGroup, isGameCategory, recommendable };
  `;
  const mod = await import("data:text/javascript;base64," + Buffer.from(code).toString("base64"));
  return { src, ...mod };
}

test("oracle: store.mjs derives Games from packaged.json category without stale hardcoded ID list", async () => {
  const { src, HOSTED_GAME_IDS, LEGACY_GAME_GENRES, category, categoryGroup, isGameCategory } = await extractStoreCategorizer();
  const packaged = JSON.parse(readFileSync(resolve(PKG_DIR, "src/packaged.json"), "utf8"));
  const fixtures = new Set(["burrow", "colony", "cells", "orbit"]);

  // Only non-packaged hosted titles remain in HOSTED_GAME_IDS.
  assert.deepEqual([...HOSTED_GAME_IDS].sort(), ["driftline", "garden", "signal-loom"]);

  // Every packaged category === "game" entry (except explicit Examples & Fixtures) maps into the Games group.
  const games = packaged.filter((entry) => entry.category === "game");
  assert.ok(games.length >= 223, `Expected >=223 packaged games, got ${games.length}`);
  for (const game of games) {
    const item = { ...game, namespace: "id" };
    if (fixtures.has(game.id)) {
      assert.equal(category(item), "Examples & Fixtures", `Misclassified fixture ${game.id}`);
      assert.equal(isGameCategory(item), false, `Fixture ${game.id} must not be game`);
    } else {
      assert.equal(categoryGroup(item), "Games", `Misclassified ${game.id} -> ${category(item)}`);
      assert.equal(isGameCategory(item), true, `${game.id} must satisfy isGameCategory`);
    }
  }

  // Every packaged game primaryGenre is covered by LEGACY_GAME_GENRES (incl. the 14 previously missing genres).
  const gameGenres = [...new Set(games.map((entry) => entry.primaryGenre).filter(Boolean))].sort();
  const missingGenres = gameGenres.filter((genre) => !LEGACY_GAME_GENRES.has(genre));
  assert.deepEqual(missingGenres, [], `Game primaryGenres missing from LEGACY_GAME_GENRES: ${missingGenres.join(", ")}`);
  for (const genre of [
    "deduction", "tactics", "programming", "deckbuilder", "bbs-door",
    "precision-platformer", "incremental", "mmorpg", "economy",
    "bullet-heaven", "casual", "falling-sand", "beat-em-up", "stealth-puzzle",
  ]) {
    assert.ok(LEGACY_GAME_GENRES.has(genre), `Expected ${genre} in LEGACY_GAME_GENRES`);
    assert.equal(
      categoryGroup({ id: `cached-${genre}`, namespace: "id", primaryGenre: genre }),
      "Games",
      `Legacy entry with primaryGenre=${genre} should map into Games group`,
    );
  }

  for (const genre of ["arena", "shmup"]) {
    assert.equal(category({ id: `cached-${genre}`, namespace: "id", primaryGenre: genre }), "Arcade & Action");
  }

  // Flagship games resolve into Games group and specific game categories.
  for (const id of [
    "missile-command", "defender-scroll", "bomber-arena", "centipede-trail",
    "chomper-maze", "gauntlet-crawl", "hex-tactics", "horde-survival",
    "joust-flap", "lunar-lander", "rogue-fov-dungeon", "snake-arena",
    "sonar-hunt", "stunt-bike-trials", "tempest-tunnel", "sudoku",
  ]) {
    const entry = packaged.find((x) => x.id === id);
    assert.ok(entry, `Missing ${id} in packaged.json`);
    assert.equal(categoryGroup({ ...entry, namespace: "id" }), "Games", `${id} must be in Games group`);
    assert.equal(isGameCategory({ ...entry, namespace: "id" }), true, `${id} must satisfy isGameCategory`);
  }

  // Codenames is a two-team word deduction game and classifies under Games.
  const codenames = packaged.find((x) => x.id === "codenames");
  assert.ok(codenames && codenames.category === "game");
  assert.equal(categoryGroup({ ...codenames, namespace: "id" }), "Games");
  assert.equal(isGameCategory({ ...codenames, namespace: "id" }), true);

  // Genuine utility entries like calc-basic and dice-notation-lab remain non-Games (even if cached copy omits category).
  const calcBasic = packaged.find((x) => x.id === "calc-basic");
  assert.ok(calcBasic && calcBasic.category === "utility");
  assert.equal(categoryGroup({ ...calcBasic, namespace: "id" }), "Tools");
  assert.equal(isGameCategory({ ...calcBasic, namespace: "id" }), false);

  const diceLab = packaged.find((x) => x.id === "dice-notation-lab");
  assert.ok(diceLab && diceLab.category === "utility" && diceLab.primaryGenre === "dice");
  assert.equal(categoryGroup({ ...diceLab, namespace: "id" }), "Tools");
  assert.equal(isGameCategory({ ...diceLab, namespace: "id" }), false);
  const { category: _omitted, ...diceLabNoCategory } = diceLab;
  assert.equal(categoryGroup({ ...diceLabNoCategory, namespace: "id" }), "Tools");

  // Real dice games still classify as Games even when legacy category is omitted.
  const farkle = packaged.find((x) => x.id === "farkle");
  assert.ok(farkle && farkle.category === "game" && farkle.primaryGenre === "dice");
  const { category: _farkleCat, ...farkleNoCategory } = farkle;
  assert.equal(categoryGroup({ ...farkleNoCategory, namespace: "id" }), "Games");
  assert.equal(category({ ...farkleNoCategory, namespace: "id" }), "Tabletop & Cards");

  // Namespace and racing() oracle parity with store/store.mjs.
  assert.equal(category({ id: "missing-ns", category: "game" }), "Community");
  assert.equal(category({ id: "evil-ns", namespace: "evil", category: "game" }), "Community");
  // RACE_TITLES entry without category/primaryGenre exercises racing() directly.
  assert.equal(
    category({ id: "summit-circuit", namespace: "id", launch: "/try/player/?app=summit-circuit" }),
    "Arcade & Action",
  );
  assert.equal(
    categoryGroup({ id: "summit-circuit", namespace: "id", launch: "/try/player/?app=summit-circuit" }),
    "Games",
  );
  // Racing genre takes precedence over non-game IDs.
  assert.equal(
    category({ id: "notes-wall", namespace: "id", category: "game", primaryGenre: "racing", launch: "/try/player/?app=notes-wall" }),
    "Arcade & Action",
  );
  assert.equal(
    category({ id: "custom-viewer", namespace: "id", category: "utility" }),
    "Viewers & Media",
  );
  assert.equal(
    categoryGroup({ id: "custom-viewer", namespace: "id", category: "utility" }),
    "Viewers",
  );

  // Hostile x.id values never throw TypeError.
  for (const hostileId of [null, undefined, 123]) {
    assert.equal(category({ id: hostileId, namespace: "id", category: "utility" }), "Tools");
  }

  // Legacy cached entries missing category fall back cleanly via primaryGenre.
  assert.equal(categoryGroup({ id: "cached-arcade", namespace: "id", primaryGenre: "arcade" }), "Games");
  assert.equal(category({ id: "cached-arcade", namespace: "id", primaryGenre: "arcade" }), "Arcade & Action");
  assert.equal(categoryGroup({ id: "cached-tool", namespace: "id", primaryGenre: "calculator" }), "Tools");
  assert.equal(categoryGroup({ id: "cached-explicit-tool", namespace: "id", category: "utility", primaryGenre: "arcade" }), "Tools");

  // Store card/directory badge rendering surfaces progression, replay overlay, and tier.
  assert.ok(src.includes("function appendCardBadges("), "Expected appendCardBadges helper in store.mjs");
  assert.ok(src.includes('x.hasProgression === true'), "Expected Progression badge check");
  assert.ok(src.includes('x.hasReplayOverlay === true'), "Expected Replay badge check");
  assert.ok(src.includes('x.qualityTier === "arcade"'), "Expected Arcade tier badge check");
});

test("oracle: playable examples belong to both shelves, without treating runtime samples as games", async () => {
  const { category, isGame } = await extractStoreCategorizer();
  const packaged = JSON.parse(readFileSync(resolve(PKG_DIR, "src/packaged.json"), "utf8"));
  for (const id of ["burrow", "cells", "colony", "orbit"]) {
    const item = { ...packaged.find(x => x.id === id), namespace: "id", kind: "app" };
    assert.equal(category(item), "Examples & Fixtures", id);
    assert.equal(isGame(item), true, id);
    for (const kind of ["fixture-subset", "platform", "cartridge-machine"])
      assert.equal(isGame({ ...item, kind }), false, id);
    assert.equal(isGame({ ...item, hidden: true }), false, id);
    assert.equal(isGame({ ...item, namespace: "other" }), false, id);
  }
});

test("oracle: super/arcade-games.mjs covers all packaged games while rejecting CLI and unknown terminals", () => {
  const packaged = JSON.parse(readFileSync(resolve(PKG_DIR, "src/packaged.json"), "utf8"));
  const games = packaged.filter((entry) => entry.category === "game");
  const missing = games.filter((entry) => !hasArcadeControls(entry)).map((entry) => entry.id);
  assert.deepEqual(missing, [], `Games missing from arcade-games.mjs: ${missing.join(", ")}`);

  for (const id of [
    "missile-command", "tetromino-well", "street-brawler", "gauntlet-crawl",
    "horde-survival", "joust-flap", "pinball-table", "vector-tank",
    "bloodline-ascent", "diplomacy-at-dawn", "deck-delver",
    "apex-chrono", "beat-cascade", "citadel-duel",
    "combo-forge", "hyperfold-maze", "starfall-barrage",
  ]) {
    assert.equal(hasArcadeControls({ id, surface: "text" }), true, `${id} should pass hasArcadeControls`);
    assert.equal(hasArcadeControls({ id, mode: "cli" }), false, `${id} in cli mode must fail`);
  }
  assert.equal(hasArcadeControls({ id: "unregistered-terminal", surface: "text" }), false);
});

test("oracle: #32083 cartridge-machine and fixture-subset entries are never classified as Games or recommendable", async () => {
  const { category, categoryGroup, isGameCategory, recommendable } = await extractStoreCategorizer();

  for (const entry of [
    {
      id: "chip-8",
      namespace: "id",
      kind: "cartridge-machine",
      category: "game",
      primaryGenre: "arcade",
      launch: "/try/system/chip8/",
    },
    {
      id: "summit-circuit",
      namespace: "id",
      kind: "cartridge-machine",
      category: "game",
      primaryGenre: "racing",
      launch: "/try/system/wasm4/",
    },
  ]) {
    assert.equal(category(entry), "Cartridge machines", `${entry.id} must classify as Cartridge machines`);
    assert.notEqual(categoryGroup(entry), "Games", `${entry.id} must not classify as Games`);
    assert.equal(isGameCategory(entry), false, `${entry.id} must not satisfy isGameCategory`);
    assert.equal(recommendable(entry), false, `${entry.id} must not be recommendable`);
  }

  for (const entry of [
    {
      id: "flock-roc",
      namespace: "id",
      kind: "fixture-subset",
      category: "game",
      primaryGenre: "arcade",
      launch: "/try/platforms/?platform=flock-roc",
    },
    {
      id: "summit-circuit",
      namespace: "id",
      kind: "fixture-subset",
      category: "game",
      primaryGenre: "racing",
      launch: "/try/platforms/?platform=example",
    },
  ]) {
    assert.equal(category(entry), "Examples & Fixtures", `${entry.id} must classify as Examples & Fixtures`);
    assert.notEqual(categoryGroup(entry), "Games", `${entry.id} must not classify as Games`);
    assert.equal(isGameCategory(entry), false, `${entry.id} must not satisfy isGameCategory`);
    assert.equal(recommendable(entry), false, `${entry.id} must not be recommendable`);
  }
});
