import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import test from "node:test";
import { hasArcadeControls } from "../super/arcade-games.mjs";

const PKG_DIR = resolve(import.meta.dirname, "..");

function extractStoreCategorizer() {
  const src = readFileSync(resolve(PKG_DIR, "store/store.mjs"), "utf8");
  const legacyMatch = src.match(/const LEGACY_GAME_GENRES = new Set\((\[[\s\S]*?\])\);/);
  assert.ok(legacyMatch, "Expected LEGACY_GAME_GENRES set in store/store.mjs");
  const sectionsMatch = src.match(/const sections = new Map\((\[[\s\S]*?\])\.flatMap/);
  assert.ok(sectionsMatch, "Expected sections map in store/store.mjs");
  const raceTitlesMatch = src.match(/const RACE_TITLES = (\[[\s\S]*?\]);/);
  assert.ok(raceTitlesMatch, "Expected RACE_TITLES in store/store.mjs");
  const recommendableMatch = src.match(/function recommendable\(x\) \{[\s\S]*?\n\}/);
  assert.ok(recommendableMatch, "Expected recommendable() in store/store.mjs");
  const racingMatch = src.match(/function racing\(x\) \{[\s\S]*?\n\}/);
  assert.ok(racingMatch, "Expected racing() in store/store.mjs");
  const categoryMatch = src.match(/function category\(x\) \{[\s\S]*?\n\}/);
  assert.ok(categoryMatch, "Expected category() in store/store.mjs");

  const gameMatch = src.match(/function isGame\(x\) \{[\s\S]*?\n\}/);
  assert.ok(gameMatch, "Expected isGame() in store/store.mjs");
  const factory = new Function(
    `const LEGACY_GAME_GENRES = new Set(${legacyMatch[1]});
     const sections = new Map(${sectionsMatch[1]}.flatMap(([label, names]) => names.split(" ").map(id => [id, label])));
     const RACE_TITLES = ${raceTitlesMatch[1]};
     ${recommendableMatch[0]}
     ${racingMatch[0]}
     ${categoryMatch[0]}
     ${gameMatch[0]}
     return { sections, LEGACY_GAME_GENRES, category, isGame, recommendable };`,
  );

  return { src, ...factory() };
}

test("oracle: store.mjs derives Games from packaged.json category without stale hardcoded ID list", () => {
  const { src, sections, LEGACY_GAME_GENRES, category } = extractStoreCategorizer();
  const packaged = JSON.parse(readFileSync(resolve(PKG_DIR, "src/packaged.json"), "utf8"));
  const fixtures = new Set(["burrow", "colony", "cells", "orbit"]);

  // Only non-packaged hosted titles stay in sections["Games"].
  const hardcodedGames = [...sections.entries()].filter(([, label]) => label === "Games").map(([id]) => id).sort();
  assert.deepEqual(hardcodedGames, ["driftline", "garden", "signal-loom"]);

  // Every packaged category === "game" entry (except explicit Examples & Fixtures) maps to "Games".
  const games = packaged.filter((entry) => entry.category === "game");
  assert.ok(games.length >= 223, `Expected >=223 packaged games, got ${games.length}`);
  for (const game of games) {
    const expected = fixtures.has(game.id) ? "Examples & Fixtures" : "Games";
    assert.equal(category({ ...game, namespace: "id" }), expected, `Misclassified ${game.id}`);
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
      category({ id: `cached-${genre}`, namespace: "id", primaryGenre: genre }),
      "Games",
      `Legacy entry with primaryGenre=${genre} should map to Games`,
    );
  }

  // Flagship games that were missing from the old 190-ID hardcoded list now resolve as Games.
  for (const id of [
    "missile-command", "defender-scroll", "bomber-arena", "centipede-trail",
    "chomper-maze", "gauntlet-crawl", "hex-tactics", "horde-survival",
    "joust-flap", "lunar-lander", "rogue-fov-dungeon", "snake-arena",
    "sonar-hunt", "stunt-bike-trials", "tempest-tunnel", "sudoku",
  ]) {
    const entry = packaged.find((x) => x.id === id);
    assert.ok(entry, `Missing ${id} in packaged.json`);
    assert.equal(category({ ...entry, namespace: "id" }), "Games", `${id} must be Games`);
  }

  // Utility entries like codenames and dice-notation-lab remain Tools (even if cached copy omits category).
  const codenames = packaged.find((x) => x.id === "codenames");
  assert.ok(codenames && codenames.category === "utility");
  assert.equal(category({ ...codenames, namespace: "id" }), "Tools");

  const diceLab = packaged.find((x) => x.id === "dice-notation-lab");
  assert.ok(diceLab && diceLab.category === "utility" && diceLab.primaryGenre === "dice");
  assert.equal(category({ ...diceLab, namespace: "id" }), "Tools");
  const { category: _omitted, ...diceLabNoCategory } = diceLab;
  assert.equal(category({ ...diceLabNoCategory, namespace: "id" }), "Tools");

  // Real dice games still classify as Games even when legacy category is omitted.
  const farkle = packaged.find((x) => x.id === "farkle");
  assert.ok(farkle && farkle.category === "game" && farkle.primaryGenre === "dice");
  const { category: _farkleCat, ...farkleNoCategory } = farkle;
  assert.equal(category({ ...farkleNoCategory, namespace: "id" }), "Games");

  // Namespace and racing() oracle parity with store/store.mjs.
  assert.equal(category({ id: "missing-ns", category: "game" }), "Community");
  assert.equal(category({ id: "evil-ns", namespace: "evil", category: "game" }), "Community");
  // RACE_TITLES entry without category/primaryGenre exercises racing() directly (no fallback shadow).
  assert.equal(
    category({ id: "summit-circuit", namespace: "id", launch: "/try/player/?app=summit-circuit" }),
    "Games",
  );
  // Racing genre on a non-Games section ID verifies racing(x) executes before sections.get(x.id).
  assert.equal(
    category({ id: "notes-wall", namespace: "id", category: "game", primaryGenre: "racing", launch: "/try/player/?app=notes-wall" }),
    "Games",
  );
  assert.equal(
    category({ id: "custom-viewer", namespace: "id", category: "utility" }),
    "Viewers",
  );

  // Hostile x.id values never throw TypeError.
  for (const hostileId of [null, undefined, 123]) {
    assert.equal(category({ id: hostileId, namespace: "id", category: "utility" }), "Tools");
  }

  // Legacy cached entries missing category fall back cleanly via primaryGenre.
  assert.equal(category({ id: "cached-arcade", namespace: "id", primaryGenre: "arcade" }), "Games");
  assert.equal(category({ id: "cached-tool", namespace: "id", primaryGenre: "calculator" }), "Tools");
  assert.equal(category({ id: "cached-explicit-tool", namespace: "id", category: "utility", primaryGenre: "arcade" }), "Tools");

  // Store card/directory badge rendering surfaces progression, replay overlay, and tier.
  assert.ok(src.includes("function appendCardBadges("), "Expected appendCardBadges helper in store.mjs");
  assert.ok(src.includes('x.hasProgression === true'), "Expected Progression badge check");
  assert.ok(src.includes('x.hasReplayOverlay === true'), "Expected Replay badge check");
  assert.ok(src.includes('x.qualityTier === "arcade"'), "Expected Arcade tier badge check");
});

test("oracle: playable examples belong to both shelves, without treating runtime samples as games", () => {
  const { category, isGame } = extractStoreCategorizer();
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
  ]) {
    assert.equal(hasArcadeControls({ id, surface: "text" }), true, `${id} should pass hasArcadeControls`);
    assert.equal(hasArcadeControls({ id, mode: "cli" }), false, `${id} in cli mode must fail`);
  }
  assert.equal(hasArcadeControls({ id: "unregistered-terminal", surface: "text" }), false);
});

test("oracle: #32083 cartridge-machine and fixture-subset entries are never classified as Games or recommendable", () => {
  const { category, recommendable } = extractStoreCategorizer();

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
    assert.notEqual(category(entry), "Games", `${entry.id} must not classify as Games`);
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
    assert.notEqual(category(entry), "Games", `${entry.id} must not classify as Games`);
    assert.equal(recommendable(entry), false, `${entry.id} must not be recommendable`);
  }
});
