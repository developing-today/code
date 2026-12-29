// Tier 2 — Boundary & Corner Cases: Milestone M3 (CLI Default Sprites & Renderers, F11–F16).
// Validates zero/negative/NaN dimensions, roundRect-only write-only fillStyle canvas,
// malformed inputs, responsive zero-#132245 invariants, tilePalette schema, playhouse bounds,
// malformed cart-runner JSON, touch/view unmapped fallback + small radar, and id-sprites animations.

import test from "node:test";
import assert from "node:assert/strict";

import { createGridCanvas, tilePalette } from "../../player/club/grid-canvas.mjs";
import { draw as drawPlayhouse } from "../../player/club/playhouse.mjs";
import { createTouch, touchScreen, touchBoards } from "../../player/touch/view.mjs";
import { art, palettes } from "../../../id/packages/id-sprites/web/art.mjs";

import { CLI_FRAMES, TOUCH_FIXTURES } from "./helpers/fixtures.mjs";
import {
  makeFakeDom,
  makeFullCanvasCtx,
  makeRecorderCtx,
  assertDrawPixelSpriteContract,
  countTouchSpriteRects,
} from "./helpers/doubles.mjs";
import { loadCliSprites } from "./helpers/dynamic-modules.mjs";

// 1. drawPixelSprite invalid/degenerate geometry & null sprite -> safe no-op
test("T2-M3-1: drawPixelSprite safely no-ops on zero/negative dimensions, NaN/Infinity coords, and null/empty sprite", async () => {
  const { resolveCliSprite, drawPixelSprite } = await loadCliSprites();
  const sprite = resolveCliSprite("roguelike", "@");
  assert.ok(sprite);

  const badCases = [
    [sprite, 0, 0, 0, 16],
    [sprite, 0, 0, 16, 0],
    [sprite, 0, 0, -10, 16],
    [sprite, 0, 0, 16, -5],
    [sprite, NaN, 0, 16, 16],
    [sprite, 0, Infinity, 16, 16],
    [sprite, 0, 0, NaN, 16],
    [null, 0, 0, 16, 16],
    [undefined, 0, 0, 16, 16],
    [{ matrix: [], palette: {} }, 0, 0, 16, 16],
  ];

  for (const [sp, x, y, w, h] of badCases) {
    const rec = makeFullCanvasCtx();
    assert.doesNotThrow(() => drawPixelSprite(rec.c, sp, x, y, w, h));
    assert.equal(rec.fillRects.length, 0, "degenerate call must not emit fillRect");
    assert.equal(rec.roundRects.length, 0, "degenerate call must not emit roundRect");
    rec.balanced();
  }
});

// 2. drawPixelSprite on strict roundRect-only canvas with write-only fillStyle
test("T2-M3-2: drawPixelSprite on strict roundRect-only write-only fillStyle canvas enforces RLE, area, colors, and [x,x+w]x[y,y+h] bounds", async () => {
  const { CLI_SPRITE_LIBRARY, drawPixelSprite } = await loadCliSprites();

  for (const [name, sprite] of Object.entries(CLI_SPRITE_LIBRARY).slice(0, 24)) {
    assertDrawPixelSpriteContract(drawPixelSprite, { name, ...sprite }, 12, 18, 24, 24, true);
  }
});

// 3. resolveCliGameType & resolveCliSprite malformed inputs
test("T2-M3-3: resolveCliGameType and resolveCliSprite handle null/undefined/empty/malformed inputs safely", async () => {
  const { resolveCliGameType, resolveCliSprite } = await loadCliSprites();

  for (const badId of [null, undefined, "", 123, {}, []]) {
    assert.equal(resolveCliGameType(badId, null, null), "generic-cli");
  }
  for (const badTok of [null, undefined, "", "   ", "\u{1F984}", "LONG_UNKNOWN_TOKEN"]) {
    assert.equal(resolveCliSprite("roguelike", badTok), null);
    assert.equal(resolveCliSprite(null, badTok), null);
    assert.equal(resolveCliSprite("not-a-type", badTok), null);
  }
});

// 4. grid-canvas.mjs zero #132245 invariant across desktop (1440x900) and narrow soft-keyboard (390x420)
test("T2-M3-4: grid-canvas.mjs enforces zero #132245 fill invariant across desktop and narrow soft-keyboard viewports on all 9 games", async t => {
  await loadCliSprites();
  const games = [
    ["rogue-fov-dungeon", CLI_FRAMES["rogue-fov-dungeon"]],
    ["snake-arena", CLI_FRAMES["snake-arena"]],
    ["sokoban", CLI_FRAMES["sokoban"]],
    ["bomber-arena", CLI_FRAMES["bomber-arena"]],
    ["defender-scroll", CLI_FRAMES["defender-scroll"]],
    ["sonar-hunt", CLI_FRAMES["sonar-hunt"]],
    ["lunar-lander", CLI_FRAMES["lunar-lander"]],
    ["tempest-tunnel", CLI_FRAMES["tempest-tunnel"]],
    ["cart-runner", CLI_FRAMES["cart-runner-json"]],
  ];

  for (const [vw, vh] of [[1440, 900], [390, 420]]) {
    const dom = makeFakeDom({ viewportWidth: vw, viewportHeight: vh });
    const restore = dom.installGlobals();
    try {
      for (const [id, frame] of games) {
        const draw = createGridCanvas(id, () => {});
        const pre = dom.document.createElement("pre");
        dom.body.append(pre);
        const ok = draw(pre, frame, null, true);
        assert.equal(ok, true, `grid-canvas must render ${id} at ${vw}x${vh}`);
        const canvas = pre.querySelector("canvas");
        assert.ok(canvas && canvas._ctxRec);
        const bad = canvas._ctxRec.fills.filter(c => String(c).toLowerCase() === "#132245");
        assert.equal(bad.length, 0, `forbidden #132245 fill in ${id} at ${vw}x${vh}`);
      }
    } finally {
      restore();
    }
  }
});

// 5. tilePalette() frozen schema invariants
test("T2-M3-5: tilePalette() preserves all frozen schema invariants across sokoban and generic grids", () => {
  assert.equal(tilePalette("", "sokoban").empty, true);
  assert.equal(tilePalette("", "sokoban").bg, "transparent");
  assert.equal(tilePalette(" ", "unknown-grid").empty, true);
  assert.equal(tilePalette("   ", "unknown-grid").bg, "transparent");
  assert.equal(tilePalette(".", "unknown-grid").empty, true);
  assert.equal(tilePalette("0", "2048-like").empty, true);

  const sokoGoal = tilePalette(".", "sokoban");
  assert.equal(sokoGoal.goal, true);
  assert.notEqual(sokoGoal.empty, true);

  const sokoCrateOnGoal = tilePalette("*", "sokoban");
  assert.equal(sokoCrateOnGoal.crate, true);
  assert.equal(sokoCrateOnGoal.goal, true);

  const sokoPlayerOnGoal = tilePalette("+", "sokoban");
  assert.equal(sokoPlayerOnGoal.goal, true);
  assert.equal(sokoPlayerOnGoal.glyph, "@");
});

// 6. playhouse.mjs unknown theme fallback to dusk & strict 480x288 sprite bounds
test("T2-M3-6: playhouse.mjs falls back to dusk on unknown theme, keeps r===0 sprite rects strictly inside 480x288, and deck shadows within 292px", async () => {
  await loadCliSprites();
  const lines = CLI_FRAMES["bomber-arena"].split("\n");

  const duskCanvas = { midwayFigures: [] };
  const duskRec = makeRecorderCtx(duskCanvas);
  drawPlayhouse(duskRec.c, "bomber-arena", lines, { tiles: "dusk" });
  duskRec.balanced();

  const unknownRec = makeRecorderCtx({ midwayFigures: [] });
  drawPlayhouse(unknownRec.c, "bomber-arena", lines, { tiles: "nonexistent-theme" });
  unknownRec.balanced();

  assert.deepEqual([...unknownRec.colors].sort(), [...duskRec.colors].sort(), "unknown theme must fall back to dusk");

  const cellW = duskCanvas.midwayFigures.find(f => f.kind === "cell")?.w ?? 26;
  const spriteRects = duskRec.roundRects.filter(
    r => r.r === 0 && !(r.x === 0 && r.y === 0 && r.w === 480 && r.h === 288),
  );
  assert.ok(spriteRects.length >= 10, `T2-M3-6: expected >= 10 r===0 pixel-sprite roundRects in bomber-arena, got ${spriteRects.length}`);

  for (const r of duskRec.roundRects) {
    assert.ok(r.x >= 0 && r.y >= 0, `roundRect x/y must be >= 0 (got ${r.x},${r.y})`);
    assert.ok(r.w > 0 && r.h > 0, `roundRect w/h must be > 0 (got ${r.w},${r.h})`);
    assert.ok(r.x + r.w <= 480 + 1e-6, `roundRect exceeds 480 width (${r.x + r.w})`);
    // Sprite pixels (r === 0) stay strictly within [0..288]; existing deck() drop shadow (r === 12, y+3) reaches up to 291px.
    const maxBottom = r.r === 0 ? 288 : 292;
    assert.ok(r.y + r.h <= maxBottom + 1e-6, `roundRect (r=${r.r}) exceeds ${maxBottom} height (${r.y + r.h})`);
    assert.ok(r.r >= 0 && r.r <= Math.min(r.w, r.h) / 2 + 1e-6, `roundRect radius out of range: ${r.r}`);
  }
  for (const r of spriteRects) {
    assert.ok(r.w <= cellW + 1e-6 && r.h < cellW * 0.5, `sprite pixel rect must be sub-tile (${r.w}x${r.h} vs cell ${cellW})`);
  }
});

// 7. playhouse.mjs returns null on empty / prose-only lines
test("T2-M3-7: playhouse.mjs returns null cleanly on empty or prose-only lines without throwing", async () => {
  await loadCliSprites();
  for (const badLines of [[], [""], ["Just some prose text without a board.", "Score: 100"]]) {
    const rec = makeRecorderCtx({ midwayFigures: [] });
    const res = drawPlayhouse(rec.c, "bomber-arena", badLines, { tiles: "dusk" });
    assert.equal(res, null, `expected null for non-board lines: ${JSON.stringify(badLines)}`);
    rec.balanced();
  }
});

// 8. cart-runner malformed JSON / truncated rows resilience
test("T2-M3-8: grid-canvas.mjs handles malformed cart-runner JSON and truncated rows without throwing", async t => {
  await loadCliSprites();
  const dom = makeFakeDom();
  dom.installGlobals(t);

  const draw = createGridCanvas("cart-runner", () => {});
  for (const badInput of ["{not-json", JSON.stringify({ kind: "screen", rows: [] }), "", "CART 0"]) {
    const pre = dom.document.createElement("pre");
    dom.body.append(pre);
    assert.doesNotThrow(() => draw(pre, badInput, null, true));
  }
});

// 9. touch/view.mjs unmapped glyph icon fallback & small: true radar minimap (vector-tank)
test("T2-M3-9: touch/view.mjs renders hero sprite + falls back safely for unmapped glyphs and renders small: true radar minimap in vector-tank", async t => {
  await loadCliSprites();
  const dom = makeFakeDom({ viewportWidth: 420, viewportHeight: 800 });
  dom.installGlobals(t);

  // Unmapped glyph in horde-survival board
  const horde = createTouch("horde-survival", { send() {} });
  const s1 = dom.document.createElement("div");
  dom.body.append(s1);
  const customRecords = {
    ...TOUCH_FIXTURES["horde-survival"].records,
    board: [".....", ".@.\u2605.", "....."],
  };
  const customBoards = touchBoards(touchScreen("horde-survival", customRecords, TOUCH_FIXTURES["horde-survival"].text));
  assert.doesNotThrow(() => horde.paint(s1, customRecords, TOUCH_FIXTURES["horde-survival"].text));
  const hordeCanvas = s1.querySelector("canvas");
  assert.ok(hordeCanvas, "expected horde-survival touch canvas");
  const heroSpriteRects = countTouchSpriteRects(hordeCanvas, customBoards[0]);
  assert.ok(heroSpriteRects >= 6, `T2-M3-9: expected >= 6 hero sprite rects on horde-survival canvas (got ${heroSpriteRects})`);
  assert.ok(
    hordeCanvas._ctxRec.texts.some(tx => tx.text.includes("\u2605")),
    "T2-M3-9: unmapped glyph \\u2605 must safely fall back to fillText icon rendering",
  );
  horde.stop();

  // vector-tank dual boards: main view + small: true radar minimap
  const tank = createTouch("vector-tank", { send() {} });
  const s2 = dom.document.createElement("div");
  dom.body.append(s2);
  const fix = TOUCH_FIXTURES["vector-tank"];
  tank.paint(s2, fix.records, fix.text);
  const canvases = s2.querySelectorAll("canvas");
  assert.equal(canvases.length, 2, "vector-tank must render both main view and small radar canvases");
  assert.ok(canvases[1]._ctxRec.calls.length > 0, "small radar minimap canvas must be drawn");
  tank.stop();
});

// 10. id-sprites animated frames & palette/timing invariants
test("T2-M3-10: id-sprites/web/art.mjs enforces animated frame deltas, grove palette membership, and ms bounds [20, 10000]", () => {
  assert.ok(art.length > 345, `F16: expected > 345 sprites after adding CLI archetypes (got ${art.length})`);
  const groveSet = new Set(["", ...palettes.grove]);

  for (const sprite of art) {
    assert.equal(sprite.width, 24);
    assert.equal(sprite.height, 24);
    for (const frame of sprite.frames) {
      assert.ok(Number.isInteger(frame.ms) && frame.ms >= 20 && frame.ms <= 10000, `${sprite.name} invalid ms ${frame.ms}`);
      assert.equal(frame.pixels.length, 576);
      for (const px of frame.pixels) {
        assert.ok(groveSet.has(px), `${sprite.name} contains color "${px}" outside palettes.grove`);
      }
    }
    if (sprite.frames.length > 1) {
      const f0 = sprite.frames[0].pixels.join(",");
      const differs = sprite.frames.slice(1).some(f => f.pixels.join(",") !== f0);
      assert.equal(differs, true, `animated sprite "${sprite.name}" must differ from frame 0`);
    }
  }
});
