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

  const LEGACY_GAME_GENRES = new Set(new Function(`return ${legacyMatch[1]};`)());
  const sectionEntries = new Function(`return ${sectionsMatch[1]};`)();
  const sections = new Map();
  for (const [label, names] of sectionEntries) {
    for (const id of names.split(/\s+/).filter(Boolean)) {
      sections.set(id, label);
    }
  }

  function category(x) {
    if (x.namespace && x.namespace !== "id") return "Community";
    if (x.kind === "platform") return "Platforms";
    const mapped = sections.get(x.id);
    if (mapped) return mapped;
    if (x.category === "game" || x.category === "simulation") return "Games";
    if (x.category === "social") return "Social";
    if (x.category == null && LEGACY_GAME_GENRES.has(x.primaryGenre)) return "Games";
    return x.id.endsWith("-viewer") ? "Viewers" : "Tools";
  }

  return { src, sections, LEGACY_GAME_GENRES, category };
}

test("oracle: store.mjs derives Games from packaged.json category without stale hardcoded ID list", () => {
  const { src, sections, category } = extractStoreCategorizer();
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

  // Utility entries like codenames are no longer forced into Games by a hardcoded list.
  const codenames = packaged.find((x) => x.id === "codenames");
  assert.ok(codenames && codenames.category === "utility");
  assert.equal(category({ ...codenames, namespace: "id" }), "Tools");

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
