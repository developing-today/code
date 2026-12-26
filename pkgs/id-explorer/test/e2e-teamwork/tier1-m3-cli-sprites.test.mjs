// Tier 1 — Feature Coverage: Milestone M3 (Default Sprites for CLI-Style Game Types, F11–F16).
// Dynamically imports player/club/cli-sprites.mjs so tests load cleanly before M3 lands
// and fail loudly with descriptive contract errors until implemented.

import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";

import {
  createGridCanvas,
  tilePalette,
  extractTextGrid,
  computeGridLayout,
} from "../../player/club/grid-canvas.mjs";
import { draw as drawPlayhouse } from "../../player/club/playhouse.mjs";
import { createTouch, touchScreen, touchBoards } from "../../player/touch/view.mjs";
import { catalogVersion, catalogSprite } from "../../src/sprite-catalog.mjs";
import { art, palettes } from "../../../id/packages/id-sprites/web/art.mjs";

import { CLI_FRAMES, TOUCH_FIXTURES } from "./helpers/fixtures.mjs";
import {
  makeFakeDom,
  makeRecorderCtx,
  assertDrawPixelSpriteContract,
  countGridSpriteRects,
  countPlayhouseSpriteRects,
  countTouchSpriteRects,
} from "./helpers/doubles.mjs";
import { loadCliSprites } from "./helpers/dynamic-modules.mjs";
import { ID_EXPLORER_DIR } from "./helpers/browser-server.mjs";

const EXPECTED_16_GAME_TYPES = [
  "roguelike",
  "snake",
  "sokoban",
  "space-shooter",
  "maze-arcade",
  "bomber",
  "centipede",
  "tower-defense",
  "platformer-runner",
  "tetromino",
  "artillery-tank",
  "submarine-sonar",
  "lander",
  "minesweeper-logic",
  "horde-brawler",
  "sim-sandbox",
];

const ARCHETYPE_SAMPLES = [
  ["rogue-fov-dungeon", "roguelike", ["@", "#", "$", "r", ">"]],
  ["snake-arena", "snake", ["@", "o", "R", "*"]],
  ["sokoban", "sokoban", ["@", "$", ".", "*", "#"]],
  ["defender-scroll", "space-shooter", [">", "L", "H", "^", "*"]],
  ["chomper-maze", "maze-arcade", ["@", "#", "G", "g", "O", "."]],
  ["bomber-arena", "bomber", ["P", "R", "+", "#"]],
  ["centipede-trail", "centipede", ["@", "H", "o", "#", "|"]],
  ["tower-defense-grid", "tower-defense", ["T", "E", "S", "G", "#"]],
  ["cart-runner", "platformer-runner", ["@", "*", "#", "=", "!"]],
  ["tetromino-well", "tetromino", ["@", "#", ":", "I", "T", "O"]],
  ["artillery-wind", "artillery-tank", ["P", "C", "*", "#", "1"]],
  ["sonar-hunt", "submarine-sonar", ["~", "+", "^", "*"]],
  ["lunar-lander", "lander", ["V", "=", "^", "_", "*"]],
  ["minesweeper", "minesweeper-logic", ["#", "F", "*", "?", "1"]],
  ["horde-survival", "horde-brawler", ["@", "b", "z", "B", "*"]],
  ["sand-factory", "sim-sandbox", ["@", "#", "*", "s", "~", "F", "C", "L"]],
];

// --- F11: player/club/cli-sprites.mjs contracts ---

test("T1-F11-1: CLI_GAME_TYPES is frozen with exact 16 IDs and CLI_SPRITE_LIBRARY is frozen with valid rectangular matrices & palettes", async () => {
  const { CLI_GAME_TYPES, CLI_SPRITE_LIBRARY } = await loadCliSprites();

  assert.ok(Object.isFrozen(CLI_GAME_TYPES), "CLI_GAME_TYPES must be frozen");
  assert.equal(CLI_GAME_TYPES.length, 16, "CLI_GAME_TYPES must declare exactly 16 game types");
  assert.deepEqual([...CLI_GAME_TYPES].sort(), [...EXPECTED_16_GAME_TYPES].sort());

  assert.ok(Object.isFrozen(CLI_SPRITE_LIBRARY), "CLI_SPRITE_LIBRARY must be frozen");
  const names = Object.keys(CLI_SPRITE_LIBRARY);
  assert.ok(names.length >= 32, `CLI_SPRITE_LIBRARY must provide rich sprite coverage (got ${names.length})`);

  for (const name of names) {
    const entry = CLI_SPRITE_LIBRARY[name];
    assert.ok(Array.isArray(entry?.matrix) && entry.matrix.length >= 6, `sprite "${name}" needs non-empty matrix`);
    const width = entry.matrix[0].length;
    assert.ok(width >= 6, `sprite "${name}" needs width >= 6`);
    assert.ok(entry.palette && typeof entry.palette === "object", `sprite "${name}" needs palette object`);
    let paintedPixels = 0;
    for (const row of entry.matrix) {
      assert.equal(typeof row, "string");
      assert.equal(row.length, width, `sprite "${name}" matrix must be rectangular`);
      for (const ch of row) {
        if (ch === "." || ch === " " || ch === "_") continue;
        const col = entry.palette[ch];
        assert.ok(typeof col === "string" && col.length >= 3, `sprite "${name}" missing palette color for char "${ch}"`);
        paintedPixels++;
      }
    }
    assert.ok(paintedPixels > 0, `sprite "${name}" must paint at least one non-transparent pixel`);
  }
});

test("T1-F11-2: resolveCliGameType maps representative IDs across all 16 archetypes and falls back to generic-cli", async () => {
  const { resolveCliGameType } = await loadCliSprites();

  for (const [gameId, expectedType] of ARCHETYPE_SAMPLES) {
    const actual = resolveCliGameType(gameId);
    assert.equal(actual, expectedType, `resolveCliGameType("${gameId}") must return "${expectedType}", got "${actual}"`);
  }
  assert.equal(resolveCliGameType("totally-unknown-cli-app-999"), "generic-cli");
});

test("T1-F11-3: resolveCliSprite resolves core tokens across all 16 archetypes and returns null for unknown tokens", async () => {
  const { resolveCliSprite } = await loadCliSprites();

  for (const [, gameType, tokens] of ARCHETYPE_SAMPLES) {
    let resolvedCount = 0;
    for (const tok of tokens) {
      const sprite = resolveCliSprite(gameType, tok);
      if (sprite !== null) {
        assert.ok(typeof sprite.name === "string" && sprite.name.length > 0);
        assert.ok(Array.isArray(sprite.matrix) && sprite.matrix.length > 0);
        assert.ok(sprite.palette && typeof sprite.palette === "object");
        resolvedCount++;
      }
    }
    assert.ok(resolvedCount >= 2, `archetype "${gameType}" must resolve core sprites (resolved ${resolvedCount} of ${tokens.join(",")})`);
  }

  assert.equal(resolveCliSprite("roguelike", "\u2603"), null, "unmapped token must return null");
  assert.equal(resolveCliSprite("generic-cli", ""), null, "empty token must return null");
});

test("T1-F11-4: drawPixelSprite renders run-length-merged pixels with full area & palette colors on both fillRect and roundRect-only canvases", async () => {
  const { resolveCliSprite, drawPixelSprite } = await loadCliSprites();
  const sprite = resolveCliSprite("roguelike", "@");
  assert.ok(sprite, "expected roguelike hero sprite");

  const syntheticRle = {
    name: "synthetic-rle",
    matrix: [
      "AAAA....",
      ".BBBB...",
      "CCCCCCCC",
      "........",
      "AA..BB..",
      "........",
      "..CCCC..",
      "........",
    ],
    palette: { A: "#ff5566", B: "#55dd88", C: "#66aaff" },
  };

  for (const sp of [sprite, syntheticRle]) {
    assertDrawPixelSpriteContract(drawPixelSprite, sp, 10, 20, 48, 48, false);
    assertDrawPixelSpriteContract(drawPixelSprite, sp, 16, 24, 48, 48, true);
  }
});

// --- F12: grid-canvas.mjs CLI sprites + 5 missing extractors ---

test("T1-F12-1: grid-canvas.mjs renders rogue-fov-dungeon, snake-arena, sokoban, bomber-arena with CLI pixel sprites, preserving tilePalette and zero #132245", async t => {
  await loadCliSprites();
  const dom = makeFakeDom({ viewportWidth: 1280, viewportHeight: 800 });
  dom.installGlobals(t);

  for (const id of ["rogue-fov-dungeon", "snake-arena", "sokoban", "bomber-arena"]) {
    const draw = createGridCanvas(id, () => {});
    assert.equal(typeof draw, "function", `createGridCanvas("${id}") must return a renderer`);
    const pre = dom.document.createElement("pre");
    dom.body.append(pre);
    const ok = draw(pre, CLI_FRAMES[id], null, true);
    assert.equal(ok, true, `grid-canvas draw() must succeed for ${id}`);

    const canvas = pre.querySelector("canvas");
    assert.ok(canvas && canvas._ctxRec, `expected canvas inside <pre> for ${id}`);
    const rec = canvas._ctxRec;
    const grid = extractTextGrid(CLI_FRAMES[id], null);
    assert.ok(grid, `expected extractTextGrid for ${id}`);
    const cell = computeGridLayout({
      cols: grid.rows[0].length,
      rows: grid.rows.length,
      containerWidth: 480,
      viewportWidth: 1280,
      viewportHeight: 800,
    }).cell;
    const spriteRects = countGridSpriteRects(rec, cell);
    assert.ok(
      spriteRects >= 10,
      `F12: expected >= 10 sub-tile pixel-sprite rects for ${id} (cell=${cell}, got ${spriteRects})`,
    );
    const hasForbiddenNavy = rec.fills.some(f => String(f).toLowerCase() === "#132245");
    assert.equal(hasForbiddenNavy, false, `F12: ${id} must NEVER fill with forbidden #132245`);
  }

  // tilePalette() frozen schema preservation
  assert.equal(tilePalette("", "sokoban").empty, true);
  assert.equal(tilePalette(" ", "sokoban").bg, "transparent");
  assert.equal(tilePalette(".", "sokoban").goal, true);
  assert.equal(tilePalette("*", "sokoban").crate, true);
  assert.equal(tilePalette("*", "sokoban").goal, true);
  assert.equal(tilePalette("+", "sokoban").glyph, "@");
});

test("T1-F12-2: grid-canvas.mjs extracts and renders all 5 newly added extractors (defender-scroll, sonar-hunt, lunar-lander, tempest-tunnel, cart-runner JSON & text)", async t => {
  await loadCliSprites();
  const dom = makeFakeDom({ viewportWidth: 1280, viewportHeight: 800 });
  dom.installGlobals(t);

  const cases = [
    ["defender-scroll", CLI_FRAMES["defender-scroll"]],
    ["sonar-hunt", CLI_FRAMES["sonar-hunt"]],
    ["lunar-lander", CLI_FRAMES["lunar-lander"]],
    ["tempest-tunnel", CLI_FRAMES["tempest-tunnel"]],
    ["cart-runner", CLI_FRAMES["cart-runner-json"]],
    ["cart-runner", CLI_FRAMES["cart-runner-text"]],
  ];

  for (const [id, frame] of cases) {
    const draw = createGridCanvas(id, () => {});
    assert.equal(typeof draw, "function");
    const pre = dom.document.createElement("pre");
    dom.body.append(pre);
    const ok = draw(pre, frame, null, true);
    assert.equal(ok, true, `F12: createGridCanvas("${id}") must extract and draw authentic frame`);
    const canvas = pre.querySelector("canvas");
    assert.ok(canvas && canvas._ctxRec, `F12: ${id} must mount rendered canvas`);
    const rec = canvas._ctxRec;
    const grid = extractTextGrid(frame, null);
    const cell = grid
      ? computeGridLayout({
        cols: grid.rows[0].length,
        rows: grid.rows.length,
        containerWidth: 480,
        viewportWidth: 1280,
        viewportHeight: 800,
      }).cell
      : 0;
    const spriteRects = countGridSpriteRects(rec, cell);
    assert.ok(
      spriteRects >= 6,
      `F12: ${id} must draw >= 6 sub-tile pixel-sprite rects (cell=${cell}, got ${spriteRects})`,
    );
    assert.equal(
      rec.fills.some(f => String(f).toLowerCase() === "#132245"),
      false,
      `F12: ${id} must satisfy zero-#132245 fill invariant`,
    );
  }
});

// --- F13: playhouse.mjs defaultBoard() CLI sprites & theme differentiation ---

test("T1-F13: playhouse.mjs defaultBoard() renders CLI games with pixel sprites on roundRect-only canvas while preserving dusk/mint/ember themes & hitboxes", async () => {
  await loadCliSprites();

  const games = [
    "bomber-arena",
    "centipede-trail",
    "berzerk-rooms",
    "cave-copter",
    "tower-defense-grid",
    "artillery-wind",
    "minesweeper",
    "pipe-puzzle",
  ];

  for (const id of games) {
    const lines = CLI_FRAMES[id].split("\n");
    const themeSignatures = new Set();

    for (const theme of ["dusk", "mint", "ember"]) {
      const fakeCanvas = { midwayFigures: [] };
      const rec = makeRecorderCtx(fakeCanvas);
      const range = drawPlayhouse(rec.c, id, lines, { tiles: theme });
      assert.ok(Array.isArray(range) && range.length === 2, `playhouse.draw must return [first,last] for ${id}/${theme}`);
      rec.balanced();

      // Must register cell hitboxes for tap.mjs
      const cellFig = fakeCanvas.midwayFigures.find(f => f.kind === "cell");
      assert.ok(
        cellFig,
        `F13: playhouse defaultBoard must preserve figure("cell", ...) hitboxes for ${id}`,
      );
      const spriteRects = countPlayhouseSpriteRects(rec, cellFig.w);
      assert.ok(
        spriteRects >= 6,
        `F13: expected >= 6 sub-tile r===0 pixel-sprite roundRects for ${id}/${theme} (cellW=${cellFig.w}, got ${spriteRects})`,
      );
      themeSignatures.add([...rec.colors].sort().join(","));
    }

    assert.equal(
      themeSignatures.size,
      3,
      `F13: ${id} must produce 3 distinct color sets across dusk, mint, and ember themes`,
    );
  }
});

// --- F14: touch/view.mjs drawTiles() pixel sprites + safe icon fallback ---

test("T1-F14: touch/view.mjs drawTiles() renders pixel sprites across touch/arcade & touch/puzzles games with safe icon fallback", async t => {
  await loadCliSprites();
  const dom = makeFakeDom({ viewportWidth: 420, viewportHeight: 800 });
  dom.installGlobals(t);

  const ids = [
    "horde-survival",
    "gauntlet-crawl",
    "twinstick-arena",
    "tetromino-well",
    "vaultbreak",
    "ant-colony-sim",
    "vector-tank",
    "gravity-slalom",
  ];

  for (const id of ids) {
    const touch = createTouch(id, { send() {} });
    assert.ok(touch, `createTouch("${id}") must return a touch controller`);
    const surface = dom.document.createElement("div");
    dom.body.append(surface);
    const fix = TOUCH_FIXTURES[id];
    const screen = touchScreen(id, fix.records, fix.text);
    const boards = touchBoards(screen);
    assert.ok(boards.length >= 1, `expected at least 1 tiles board for ${id}`);
    touch.paint(surface, fix.records, fix.text);

    const canvases = surface.querySelectorAll("canvas");
    assert.ok(canvases.length >= boards.length, `expected canvas for touch game ${id}`);
    let totalSpriteRects = 0;
    for (let i = 0; i < boards.length; i++) {
      totalSpriteRects += countTouchSpriteRects(canvases[i], boards[i]);
    }
    assert.ok(
      totalSpriteRects >= 6,
      `F14: expected >= 6 sub-tile pixel-sprite rects on touch canvas for ${id} (got ${totalSpriteRects})`,
    );
    touch.stop();
  }
});

// --- F15: build-starter.sh, midway-browser.sh & browser harness copy lists ---

test("T1-F15: build-starter.sh, midway-browser.sh, and browser test copy lists stage cli-sprites.mjs cleanly", async () => {
  await loadCliSprites();

  const buildStarter = readFileSync(path.join(ID_EXPLORER_DIR, "build-starter.sh"), "utf8");
  assert.match(buildStarter, /cli-sprites/, "F15: build-starter.sh must stage player/club/cli-sprites.mjs");

  const midwayBrowser = readFileSync(path.join(ID_EXPLORER_DIR, "test", "midway-browser.sh"), "utf8");
  assert.match(midwayBrowser, /cli-sprites/, "F15: test/midway-browser.sh must stage cli-sprites.mjs");

  const harnessFiles = [
    "wire-browser.mjs",
    "puzzle-controls-browser.mjs",
    "mobile-board-browser.mjs",
    "flight-touch-browser.mjs",
    "grid-decks-browser.mjs",
    "abyss-cabinet-browser.mjs",
    "flight-cabinet-browser.mjs",
  ];
  for (const f of harnessFiles) {
    const src = readFileSync(path.join(ID_EXPLORER_DIR, "test", f), "utf8");
    assert.match(src, /cli-sprites\.mjs/, `F15: test/${f} copies grid-canvas.mjs so it must also copy cli-sprites.mjs`);
  }
});

// --- F16: id-sprites 24x24 stock catalog + sprite-catalog.mjs catalogVersion ---

test("T1-F16: id-sprites/web/art.mjs adds valid 24x24 CLI archetype stock sprites and sprite-catalog.mjs bumps catalogVersion", async () => {
  assert.ok(
    art.length > 345,
    `F16: id-sprites/web/art.mjs must add new CLI archetype 24x24 stock sprites (expected > 345, got ${art.length})`,
  );
  assert.notEqual(
    catalogVersion,
    "id-sprites-2026-12-13-v1",
    `F16: src/sprite-catalog.mjs catalogVersion must be bumped from "id-sprites-2026-12-13-v1"`,
  );

  const validColors = new Set(["", ...palettes.grove]);
  const seen = new Set();
  for (const s of art) {
    assert.ok(!seen.has(s.name), `duplicate sprite name "${s.name}"`);
    seen.add(s.name);
    assert.match(s.name, /^[a-z]+\/[a-z0-9-]+$/);
    assert.match(s.slot, /^[a-z0-9-]+$/);
    assert.equal(s.width, 24);
    assert.equal(s.height, 24);
    assert.ok(Array.isArray(s.frames) && s.frames.length >= 1);
    for (const f of s.frames) {
      assert.ok(Number.isInteger(f.ms) && f.ms >= 20 && f.ms <= 10000);
      assert.equal(f.pixels.length, 576);
      assert.ok(f.pixels.some(Boolean));
      for (const px of f.pixels) assert.ok(validColors.has(px), `invalid color "${px}" in ${s.name}`);
    }
  }

  // Verify catalogSprite() resolves one of the newly added sprites (tail of art)
  const newest = art[art.length - 1];
  const loaded = await catalogSprite(newest.name);
  assert.ok(loaded, `catalogSprite("${newest.name}") must resolve newly added stock sprite`);
  assert.equal(loaded.name, newest.name);
  assert.equal(loaded.width, 24);
  assert.equal(loaded.height, 24);
});
