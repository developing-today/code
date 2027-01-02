import test from "node:test";
import assert from "node:assert/strict";

import {
  CLI_RENDER_TIERS,
  CLI_ASSET_FALLBACK_CHAIN,
  resolveCliRenderTier,
  resolveCliAssetSource,
  resolveCliUnicodeTile,
} from "../player/club/cli-sprites.mjs";
import {
  renderDosTextGrid,
  buildDosFrameSpec,
} from "../player/club/grid-canvas.mjs";

test("CLI_RENDER_TIERS and CLI_ASSET_FALLBACK_CHAIN follow documented priority order", () => {
  assert.deepEqual(CLI_RENDER_TIERS, ["dos-canvas", "kitty", "unicode-tiles", "ascii"]);
  assert.deepEqual(CLI_ASSET_FALLBACK_CHAIN, ["graph-asset", "cli-sprites", "unicode-tiles", "ascii"]);
});

test("resolveCliRenderTier negotiates web, kitty, unicode-tiles, and ascii tiers", () => {
  assert.equal(resolveCliRenderTier({ platform: "web", canvas: true }), "dos-canvas");
  assert.equal(resolveCliRenderTier({ platform: "web" }), "dos-canvas");
  assert.equal(resolveCliRenderTier({ terminal: true, kitty: true }), "kitty");
  assert.equal(resolveCliRenderTier({ ssh: true, term: "xterm-kitty" }), "kitty");
  assert.equal(resolveCliRenderTier({ terminal: true, termProgram: "WezTerm" }), "kitty");
  assert.equal(resolveCliRenderTier({ terminal: true, term: "xterm-256color" }), "unicode-tiles");
  assert.equal(resolveCliRenderTier({ ssh: true, lang: "en_US.UTF-8" }), "unicode-tiles");
  assert.equal(resolveCliRenderTier({ terminal: true, term: "dumb" }), "ascii");
  assert.equal(resolveCliRenderTier({ platform: "web", asciiOnly: true }), "ascii");
  assert.equal(resolveCliRenderTier({ preferredTier: "dos-canvas", canvas: false, kitty: true }), "kitty");
  assert.equal(resolveCliRenderTier({ preferredTier: "kitty", kitty: false, unicode: true }), "unicode-tiles");
  assert.equal(resolveCliRenderTier({ preferredTier: "kitty", kitty: false, unicode: false }), "ascii");
  assert.equal(resolveCliRenderTier({}), "ascii");
});

test("resolveCliAssetSource applies graph-asset -> cli-sprites -> unicode-tiles -> ascii fallback chain", () => {
  const withGraph = resolveCliAssetSource({
    platform: "web",
    id: "rogue-fov-dungeon",
    graphAssetUrl: "https://example.com/tiles/dungeon.png",
  });
  assert.equal(withGraph.tier, "dos-canvas");
  assert.equal(withGraph.source, "graph-asset");
  assert.equal(withGraph.graphAssetUrl, "https://example.com/tiles/dungeon.png");

  const withSprites = resolveCliAssetSource({
    platform: "web",
    id: "sokoban",
    gameType: "sokoban",
    graphAssetUrl: "javascript:alert(1)",
  });
  assert.equal(withSprites.tier, "dos-canvas");
  assert.equal(withSprites.source, "cli-sprites");
  assert.equal(withSprites.graphAssetUrl, null);

  const withoutSprites = resolveCliAssetSource({
    platform: "web",
    gameType: "unknown-type",
    hasSpriteBank: false,
  });
  assert.equal(withoutSprites.source, "unicode-tiles");

  const unicodeTerminal = resolveCliAssetSource({
    terminal: true,
    term: "xterm-256color",
    gameType: "roguelike",
    graphAssetUrl: "https://example.com/tiles/dungeon.svg",
  });
  assert.equal(unicodeTerminal.tier, "unicode-tiles");
  assert.equal(unicodeTerminal.source, "unicode-tiles");

  const asciiCompat = resolveCliAssetSource({
    terminal: true,
    term: "dumb",
    gameType: "roguelike",
    graphAssetUrl: "https://example.com/tiles/dungeon.png",
  });
  assert.equal(asciiCompat.tier, "ascii");
  assert.equal(asciiCompat.source, "ascii");
  assert.equal(asciiCompat.graphAssetUrl, null);
});

test("resolveCliUnicodeTile maps known tokens and falls back safely for unknown characters", () => {
  assert.deepEqual(resolveCliUnicodeTile("@"), { glyph: "☺", fg: 226, ascii: "@" });
  assert.deepEqual(resolveCliUnicodeTile("#"), { glyph: "▓", fg: 244, ascii: "#" });
  const custom = resolveCliUnicodeTile("Z", "space-shooter");
  assert.equal(custom.glyph, "Z");
  assert.equal(custom.ascii, "Z");
  assert.equal(custom.fg, 51);
});

test("renderDosTextGrid renders Unicode box chrome with optional ANSI and pure ASCII compat mode", () => {
  const rows = [
    ["#", "#", "#", "#"],
    ["#", "@", ".", "#"],
    ["#", "$", " ", "#"],
    ["#", "#", "#", "#"],
  ];

  const asciiFrame = renderDosTextGrid(rows, { tier: "ascii", title: "D" });
  assert.match(asciiFrame, /^\+-* D -*\+\n/);
  assert.match(asciiFrame, /\|#@\.#\|/);
  assert.doesNotMatch(asciiFrame, /\x1b\[/);

  const unicodePlain = renderDosTextGrid(rows, { tier: "unicode-tiles", ansi: false, title: "R" });
  assert.match(unicodePlain, /^╔.* R .*╗\n/);
  assert.match(unicodePlain, /║▓☺·▓║/);
  assert.match(unicodePlain, /║▓♦ ▓║/);
  assert.doesNotMatch(unicodePlain, /\x1b\[/);

  const unicodeAnsi = renderDosTextGrid(rows, { tier: "unicode-tiles", ansi: true, title: "R" });
  assert.match(unicodeAnsi, /\x1b\[38;5;226m☺\x1b\[0m/);
});

test("buildDosFrameSpec includes DOS chrome, asset slot, action bar, and command input", () => {
  const rows = ["###", "#@#", "###"];
  const webSpec = buildDosFrameSpec("sokoban", rows, {
    env: { platform: "web", canvas: true },
    graphAssetUrl: "/assets/sokoban.gif",
    title: "Sokoban",
  });
  assert.equal(webSpec.tier, "dos-canvas");
  assert.equal(webSpec.assetSource, "graph-asset");
  assert.equal(webSpec.graphAssetUrl, "/assets/sokoban.gif");
  assert.equal(webSpec.chrome, "dos-bevel");
  assert.equal(webSpec.commandInput, true);
  assert.ok(Array.isArray(webSpec.actionBar) && webSpec.actionBar.length >= 4);
  assert.ok(webSpec.textFrame.includes("☺"));

  const asciiSpec = buildDosFrameSpec("sokoban", rows, {
    env: { terminal: true, term: "dumb" },
  });
  assert.equal(asciiSpec.tier, "ascii");
  assert.equal(asciiSpec.assetSource, "ascii");
  assert.equal(asciiSpec.chrome, "ascii-box");
  assert.ok(asciiSpec.textFrame.includes("#@#"));
});
