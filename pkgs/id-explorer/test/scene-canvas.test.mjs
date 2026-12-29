// Comprehensive tests for pkgs/id-explorer/player/scene-canvas.mjs
// Follows doc/agents/testing-doctrine.md: every test names its decidable oracle.
// Oracles:
//   1. Golden palette parity oracle: PALETTE_THEMES matches id-sprites/web/art.mjs verbatim.
//   2. Security / validation oracle: strict #RGB/#RRGGBB hex whitelist, zero CSS injection,
//      zero prototype pollution, zero unsafe DOM/CSS/eval sinks in source.
//   3. Multi-format normalization oracle: real star-swarm, girder-climb, bubble-keep,
//      ember-quest, and generic declarative records.scene shapes normalize accurately.
//   4. Atlas bounds oracle: 1..64 dim checks, exact pixel length, <= 256 sprite cap,
//      out-of-range palette indices map to transparent (0), ASCII & hex decoders work.
//   5. Renderer behavior oracle: mock Canvas2D records integer-snapped fillRect/drawImage
//      calls, balanced save()/restore(), imageSmoothingEnabled = false, flip/tint/flash/beam/
//      tilemap/particle/boss-HUD rendering, fallback silhouettes when sprites unregistered,
//      and safe no-op after dispose().
//   6. Viewport math oracle: DPR scaling clamped [1, 4], aspect-preserving centered letterbox,
//      integer-snapped draw rect strictly contained within canvas bounds.
//   7. PBT fuzz oracle: 500 deterministic pseudo-random untrusted/hostile payloads never throw,
//      never mutate Object.prototype, and strictly obey MAX_* caps.

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { palettes as idSpritePalettes } from "../../id/packages/id-sprites/web/art.mjs";
import {
  GROVE_PALETTE,
  MAX_ATLAS_SPRITES,
  MAX_BEAMS,
  MAX_BITMAP_CACHE,
  MAX_COORD,
  MAX_DPR,
  MAX_ENTITIES,
  MAX_LAYERS,
  MAX_PARTICLES,
  MAX_PROJECTILES,
  MAX_SCENE_BYTES,
  MAX_SPRITE_DIM,
  MAX_TILE_CELLS,
  PALETTE_THEMES,
  canRenderScene,
  computeViewport,
  createSceneRenderer,
  createSpriteAtlas,
  decodeAsciiPixels,
  normalizeScene,
  normalizeSpriteDef,
  renderSceneFrame,
  resolvePalette,
  snapInt,
  validateColor,
} from "../player/scene-canvas.mjs";

const MODULE_PATH = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../player/scene-canvas.mjs"
);

// --- Deterministic mock Canvas2D & PRNG helpers ------------------------------

function createMockContext(width = 320, height = 240) {
  const fills = [];
  const draws = [];
  const texts = [];
  let saveDepth = 0;
  let maxDepth = 0;
  let savedCount = 0;
  let restoredCount = 0;
  const ctx = {
    canvas: { width, height },
    fillStyle: "#000000",
    globalAlpha: 1,
    imageSmoothingEnabled: true,
    save() {
      saveDepth++;
      savedCount++;
      if (saveDepth > maxDepth) maxDepth = saveDepth;
    },
    restore() {
      saveDepth--;
      restoredCount++;
    },
    fillRect(x, y, w, h) {
      fills.push({
        x,
        y,
        w,
        h,
        color: this.fillStyle,
        alpha: this.globalAlpha,
      });
    },
    drawImage(src, x, y, w, h) {
      draws.push({ src, x, y, w, h, alpha: this.globalAlpha });
    },
    fillText(text, x, y) {
      texts.push({ text, x, y, color: this.fillStyle });
    },
  };
  return {
    ctx,
    fills,
    draws,
    texts,
    get saveDepth() {
      return saveDepth;
    },
    get savedCount() {
      return savedCount;
    },
    get restoredCount() {
      return restoredCount;
    },
    get maxDepth() {
      return maxDepth;
    },
  };
}

function createMockCanvas(width = 320, height = 240) {
  const mock = createMockContext(width, height);
  const canvas = {
    width,
    height,
    getContext(kind) {
      return kind === "2d" ? mock.ctx : null;
    },
  };
  mock.ctx.canvas = canvas;
  return { canvas, mock };
}

function createOffscreenFactory() {
  const created = [];
  return {
    created,
    factory(w, h) {
      const data = new Uint8ClampedArray(w * h * 4);
      let putCount = 0;
      const off = {
        width: w,
        height: h,
        get putCount() {
          return putCount;
        },
        get data() {
          return data;
        },
        getContext(kind) {
          if (kind !== "2d") return null;
          return {
            createImageData: (iw, ih) => ({ width: iw, height: ih, data: new Uint8ClampedArray(iw * ih * 4) }),
            putImageData: (img) => {
              data.set(img.data);
              putCount++;
            },
          };
        },
      };
      created.push(off);
      return off;
    },
  };
}

function makeRng(seed) {
  let state = seed >>> 0;
  return () => {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return (state >>> 0) / 0x100000000;
  };
}

// --- 1. Canonical Grove 33-color palette & theme parity oracle ---------------

test("Oracle: Grove palette and all 8 theme ramps match id-sprites/web/art.mjs verbatim", () => {
  assert.equal(GROVE_PALETTE.length, 33);
  assert.equal(GROVE_PALETTE[0], "");
  assert.deepEqual(Object.keys(PALETTE_THEMES).sort(), Object.keys(idSpritePalettes).sort());
  for (const [name, expectedColors] of Object.entries(idSpritePalettes)) {
    const actual = PALETTE_THEMES[name];
    assert.equal(actual.length, 33, `${name} must have 33 entries`);
    assert.equal(actual[0], "", `${name}[0] must be transparent`);
    assert.deepEqual(actual.slice(1), expectedColors, `${name} indices 1..32 must match art.mjs`);
  }
});

// --- 2. Color validation & palette security oracle ---------------------------

test("Oracle: validateColor accepts strict #RGB/#RRGGBB only and rejects CSS injection", () => {
  assert.equal(validateColor("#abc"), "#aabbcc");
  assert.equal(validateColor("#FF8837"), "#ff8837");
  assert.equal(validateColor("#000000"), "#000000");

  const hostile = [
    "",
    "red",
    "rgb(255,0,0)",
    "rgba(0,0,0,1)",
    "#1234",
    "#12345678",
    "#fff;background:url(javascript:alert(1))",
    "url(https://evil.test/x.svg)",
    " #112233",
    "#112233 ",
    "#ggg",
    "var(--bg)",
    null,
    undefined,
    12345,
    {},
    ["#fff"],
  ];
  for (const bad of hostile) {
    assert.equal(validateColor(bad, null), null, `must reject ${String(bad)}`);
  }
  assert.equal(validateColor("javascript:alert(1)", "#15182f"), "#15182f");
});

test("Oracle: resolvePalette forces index 0 transparent and ignores invalid/hostile entries", () => {
  const custom = resolvePalette([
    "#ff0000", // MUST stay "" transparent!
    "#0f0",
    "url(evil)",
    "#123456",
  ]);
  assert.equal(custom.length, 33);
  assert.equal(custom[0], "");
  assert.equal(custom[1], "#00ff00");
  assert.equal(custom[2], GROVE_PALETTE[2]); // fallback to canonical Grove
  assert.equal(custom[3], "#123456");
  assert.deepEqual(resolvePalette("ember"), [...PALETTE_THEMES.ember]);
  assert.deepEqual(resolvePalette("unknown-theme"), [...GROVE_PALETTE]);
  assert.deepEqual(resolvePalette(null), [...GROVE_PALETTE]);
});

test("Oracle: scene-canvas.mjs source contains zero unsafe DOM/CSS/eval sinks", () => {
  const src = fs.readFileSync(MODULE_PATH, "utf8");
  for (const forbidden of ["innerHTML", "outerHTML", "insertAdjacentHTML", "<style", "cssText", "eval(", "new Function", "document.write"]) {
    assert.equal(src.includes(forbidden), false, `source must not contain ${forbidden}`);
  }
});

// --- 3. Multi-format scene normalization oracle ------------------------------

test("Oracle: star-swarm records.scene envelope normalizes player, enemies, tractor beam, and boss HUD", () => {
  const rawEnvelope = JSON.stringify({
    score: 2450,
    wave: 4,
    scene: {
      w: 48,
      h: 22,
      stage: "boss",
      px: 24,
      dual: true,
      shield: true,
      entities: [
        { t: 0, x: 10, y: 4, hp: 1, s: 0, cap: false },
        { t: 1, x: 18, y: 6, hp: 1, s: 1, cap: false },
        { t: 2, x: 24, y: 8, hp: 2, s: 2, cap: true }, // tractor beam active
        { t: 3, x: 24, y: 3, hp: 6, s: 1, cap: false }, // Swarm Queen boss
      ],
    },
  });

  assert.equal(canRenderScene(rawEnvelope), true);
  const s = normalizeScene(rawEnvelope);
  assert.ok(s);
  assert.equal(s.meta.sourceFormat, "star-swarm");
  assert.equal(s.w, 48);
  assert.equal(s.h, 22);
  assert.equal(s.stage, "boss");
  assert.equal(s.starfield, true);
  assert.equal(s.hud.dual, true);
  assert.equal(s.hud.shield, true);
  assert.equal(s.hud.bossHp, 6);
  assert.equal(s.hud.bossMaxHp, 18); // 10 + wave(4) * 2
  assert.equal(s.hud.bossLabel, "SWARM QUEEN");

  const player = s.entities.find((e) => e.role === "player");
  assert.ok(player);
  assert.equal(player.kind, "dual-player");
  assert.equal(player.sprite, "star-swarm/dual-player");
  assert.equal(player.x, 24);
  assert.equal(player.y, 20);
  assert.equal(player.shield, true);

  const queen = s.entities.find((e) => e.kind === "queen");
  assert.ok(queen);
  assert.equal(queen.role, "boss");
  assert.equal(queen.angry, true); // 6 <= 18 * 0.5

  const flagship = s.entities.find((e) => e.kind === "flagship");
  assert.ok(flagship);
  assert.equal(flagship.captured, true);
  assert.equal(flagship.telegraph, 1);
  assert.equal(s.beams.length, 1, "tractor beam state=2 must emit a beam");
  assert.ok(Math.abs((s.beams[0].x + s.beams[0].w / 2) - (flagship.x + 0.9)) < 1e-6, "tractor beam must center on flagship");

  // Full vs damaged Queen HP bars (wave omitted => fallback 18)
  const queenFull = normalizeScene({
    w: 48,
    h: 22,
    px: 24,
    dual: false,
    entities: [{ t: 3, x: 22, y: 3, hp: 18, s: 0, cap: false }],
  });
  assert.equal(queenFull.hud.bossHp, 18);
  assert.equal(queenFull.hud.bossMaxHp, 18);
  const queenDamaged = normalizeScene({
    w: 48,
    h: 22,
    px: 24,
    dual: false,
    entities: [{ t: 3, x: 22, y: 3, hp: 15, s: 0, cap: false }],
  });
  assert.equal(queenDamaged.hud.bossHp, 15);
  assert.equal(queenDamaged.hud.bossMaxHp, 18);

  // Render frame via mock context
  const mock = createMockContext(480, 220);
  const stats = renderSceneFrame(mock.ctx, rawEnvelope, { tick: 3 });
  assert.equal(stats.rendered, true);
  assert.equal(stats.sourceFormat, "star-swarm");
  assert.equal(stats.entitiesDrawn, 5);
  assert.equal(stats.beamsDrawn, 1);
  assert.equal(stats.fallbacksUsed, 5);
  assert.equal(mock.ctx.imageSmoothingEnabled, false);
  assert.equal(mock.saveDepth, 0);
  assert.ok(mock.texts.some((t) => t.text === "SWARM QUEEN"));
});

test("Oracle: girder-climb, bubble-keep, and ember-quest real records.scene formats normalize cleanly", () => {
  // girder-climb Stage 1: facing '<' flips left, elevators [16, 10] MUST NOT spawn
  const girderStage1 = normalizeScene({
    w: 28,
    h: 23,
    stage: 1,
    loop: 1,
    player: { x: 10, y: 18, facing: "<", climbing: false, jumping: true, hammer: 5 },
    ape: { x: 14, y: 3, pound: 2 },
    captive: { x: 12, y: 2 },
    rivets: 6,
    elevators: [16, 10],
    hazards: [{ k: "barrel", x: 6, y: 12, d: 1 }, null, { k: "fireball", x: 19, y: 16, d: -1 }],
    hammers: [{ x: 4, y: 15 }, "bad"],
    sprites: "grove-8x8",
  });
  assert.equal(girderStage1.meta.sourceFormat, "girder-climb");
  assert.equal(girderStage1.hud.rivets, 6);
  assert.equal(girderStage1.hud.hammer, 5);
  const climberLeft = girderStage1.entities.find((e) => e.role === "player");
  assert.equal(climberLeft.dir, -1);
  assert.equal(climberLeft.flipX, true);
  assert.equal(girderStage1.entities.find((e) => e.kind === "ape").telegraph, 1);
  assert.equal(girderStage1.entities.filter((e) => e.kind === "elevator").length, 0, "Stage 1 must have 0 elevators");
  assert.equal(girderStage1.entities.filter((e) => e.role === "hazard").length, 2);
  assert.equal(girderStage1.entities.filter((e) => e.role === "pickup").length, 1);

  // girder-climb Stage 3: facing '>' faces right, elevators spawn at x=7 and x=18 (w=2)
  const girderStage3 = normalizeScene({
    w: 28,
    h: 23,
    stage: 3,
    loop: 1,
    player: { x: 5, y: 18, facing: ">", climbing: false, jumping: false, hammer: 0 },
    ape: { x: 14, y: 3, pound: 0 },
    captive: { x: 12, y: 2 },
    rivets: 0,
    elevators: [16, 10],
    hazards: [],
    hammers: [],
    sprites: "grove-8x8",
  });
  const climberRight = girderStage3.entities.find((e) => e.role === "player");
  assert.equal(climberRight.dir, 1);
  assert.equal(climberRight.flipX, false);
  const elevs = girderStage3.entities.filter((e) => e.kind === "elevator");
  assert.equal(elevs.length, 2);
  assert.equal(elevs[0].x, 7);
  assert.equal(elevs[0].y, 16);
  assert.equal(elevs[0].w, 2);
  assert.equal(elevs[1].x, 18);
  assert.equal(elevs[1].y, 10);
  assert.equal(elevs[1].w, 2);

  // bubble-keep: sp='normal' is ordinary blue #5bbaf8, Loop 1 boss HP is 6/6
  const bubble = normalizeScene({
    w: 28,
    h: 18,
    stage: 5,
    loop: 1,
    player: { x: 5, y: 17, dir: -1, air: 0 },
    boss: { hp: 6, x: 14, y: 6 },
    ghost: { on: 1, x: 22, y: 4 },
    bubbles: [
      { x: 9, y: 10, t: "", a: 0, sp: "normal" },
      { x: 11, y: 10, t: "", a: 0, sp: "lightning" },
      { x: 13, y: 10, t: "hopper", a: 1, sp: "normal" },
    ],
    enemies: [{ k: "hopper", x: 18, y: 12, a: 1, tg: 2 }],
    sprites: "grove-8x8",
  });
  assert.equal(bubble.meta.sourceFormat, "bubble-keep");
  assert.equal(bubble.theme, "dusk");
  assert.equal(bubble.hud.bossHp, 6);
  assert.equal(bubble.hud.bossMaxHp, 6);
  assert.equal(bubble.hud.bossLabel, "KING SLIME");
  assert.equal(bubble.projectiles.length, 3);
  assert.equal(bubble.projectiles[0].kind, "bubble");
  assert.equal(bubble.projectiles[0].color, "#5bbaf8", "sp:'normal' must render blue");
  assert.equal(bubble.projectiles[1].color, "#ffc94c", "special bubble must render gold");
  assert.equal(bubble.projectiles[2].color, "#ff7ca6", "angry bubble must render pink");
  assert.equal(bubble.entities.find((e) => e.kind === "ghost").telegraph, 1);
  assert.equal(bubble.entities.find((e) => e.kind === "hopper").angry, true);

  const bubbleLoop2 = normalizeScene({
    w: 28,
    h: 18,
    stage: 5,
    loop: 2,
    boss: { hp: 6, x: 14, y: 6 },
    ghost: { on: 0, x: 0, y: 0 },
    bubbles: [],
  });
  assert.equal(bubbleLoop2.hud.bossMaxHp, 8); // 6 + (2 - 1) * 2
  const bubbleExplicitMax = normalizeScene({
    w: 28,
    h: 18,
    stage: 5,
    loop: 1,
    boss: { hp: 6, max_hp: 10, x: 14, y: 6 },
    ghost: { on: 0, x: 0, y: 0 },
    bubbles: [],
  });
  assert.equal(bubbleExplicitMax.hud.bossMaxHp, 10);

  // ember-quest: projs [0]=pebble, [1]=ember; Warden HP 11/12; hero_slash keeps true pixel colors (flash=false)
  const ember = normalizeScene({
    quest: 1,
    scene: {
      room: 7,
      name: "Sanctum",
      zone: "dungeon",
      w: 20,
      h: 11,
      player: [9, 8, 3],
      shield: true,
      slash: true,
      enemies: [[4, 9, 3, 11], [0, 4, 5, 2]],
      projs: [[0, 10, 6], [1, 12, 7]],
    },
  });
  assert.equal(ember.meta.sourceFormat, "ember-quest");
  assert.equal(ember.theme, "ember");
  assert.equal(ember.room, 7);
  assert.equal(ember.hud.shield, true);
  assert.equal(ember.hud.slash, true);
  assert.equal(ember.hud.bossHp, 11);
  assert.equal(ember.hud.bossMaxHp, 12);
  assert.equal(ember.hud.bossLabel, "EMBER WARDEN");
  const emberHero = ember.entities.find((e) => e.role === "player");
  assert.equal(emberHero.sprite, "hero_slash");
  assert.equal(emberHero.flipX, true);
  assert.equal(emberHero.flash, false, "hero_slash must not wash out sprite pixels with flash tint");
  assert.equal(ember.projectiles.length, 2);
  assert.equal(ember.projectiles[0].kind, "pebble");
  assert.equal(ember.projectiles[1].kind, "ember");

  // Verify hero_slash renders its true colors via RLE runs
  const slashAtlas = createSpriteAtlas({ canvasFactory: null });
  slashAtlas.register({ name: "hero_slash", w: 2, h: 2, pixels: [17, 13, 11, 7] });
  const slashMock = createMockContext(200, 110);
  renderSceneFrame(slashMock.ctx, ember, { atlas: slashAtlas });
  const slashColors = new Set(slashMock.fills.map((f) => f.color));
  assert.ok(slashColors.has(PALETTE_THEMES.ember[17]));
  assert.ok(slashColors.has(PALETTE_THEMES.ember[13]));
  assert.ok(slashColors.has(PALETTE_THEMES.ember[11]));
  assert.ok(slashColors.has(PALETTE_THEMES.ember[7]));

  // Honor explicit boss_max_hp envelope override
  const emberExplicitMax = normalizeScene({
    quest: 2,
    boss_max_hp: 20,
    scene: {
      room: 7,
      w: 20,
      h: 11,
      player: [9, 8, 0],
      enemies: [[4, 9, 3, 14]],
      projs: [],
    },
  });
  assert.equal(emberExplicitMax.hud.bossMaxHp, 20);
});

// --- 4. Tilemap, multi-entity, flip/tint/beam/particle rendering oracle ------

test("Oracle: declarative tilemap + sprites + flip + tint + beams + particles + boss HP bar render cleanly", () => {
  const offscreen = createOffscreenFactory();
  const { canvas, mock } = createMockCanvas(320, 200);
  const renderer = createSceneRenderer(canvas, {
    atlasOpts: { canvasFactory: offscreen.factory },
  });

  // Register a 2x2 indexed sprite (top-left=11 red, top-right=0 clear, bottom=13 gold)
  assert.equal(
    renderer.registerSprite({
      name: "hero",
      width: 2,
      height: 2,
      pixels: [11, 0, 13, 13],
    }),
    true
  );

  // Register an ASCII ember-quest style 2x2 sprite ('0'=0 transparent, 'A'=17 green)
  assert.equal(
    renderer.registerSprite({
      name: "slime",
      w: 2,
      h: 2,
      data: "0AA0",
    }),
    true
  );

  const scene = {
    w: 16,
    h: 10,
    bg: "#101828",
    camera: { x: 0, y: 0 },
    layers: [
      {
        name: "walls",
        rows: [
          "################",
          "#              #",
          "#   ====       #",
          "#              #",
          "#      ~       #",
        ],
        tileColors: { "#": "#334455" },
      },
    ],
    entities: [
      { id: "p1", kind: "player", sprite: "hero", x: 3, y: 3, w: 2, h: 2, flipX: true, tint: "#ff00ff", shield: true },
      { id: "e1", kind: "slime", sprite: "slime", x: 8, y: 4, w: 2, h: 2, hp: 3, maxHp: 6, telegraph: 1 },
      { id: "e2", kind: "unregistered-golem", x: 11, y: 5, w: 2, h: 2, flash: true },
      { id: "b1", kind: "dragon", role: "boss", x: 6, y: 1, w: 3, h: 2, hp: 10, maxHp: 20 },
    ],
    projectiles: [{ kind: "bolt", x: 5, y: 3, color: "#fff191" }],
    beams: [{ x: 6, y: 3, w: 2, h: 4, color: "#35d6bd", alpha: 0.4, kind: "beam" }],
    particles: [
      { x: 4, y: 4, size: 0.5, color: "#ffc94c", shape: "spark" },
      { x: 7, y: 5, size: 1, color: "#abffee", shape: "ring" },
    ],
  };

  const stats = renderer.render(scene, { tick: 2 });
  assert.equal(stats.rendered, true);
  assert.equal(stats.tilesDrawn, 29);
  assert.equal(stats.entitiesDrawn, 4);
  assert.equal(stats.spritesUsed, 2, "hero and slime must use registered atlas bitmaps");
  assert.equal(stats.fallbacksUsed, 2, "unregistered-golem and dragon must use fallback geometry");
  assert.equal(stats.beamsDrawn, 1);
  assert.equal(stats.projectilesDrawn, 1);
  assert.equal(stats.particlesDrawn, 2);

  // Verify offscreen bitmap z-order (enemy drawn before player), flipping, and tinting
  assert.equal(offscreen.created.length, 2);
  const slimeOff = offscreen.created[0];
  const heroOff = offscreen.created[1];
  // Slime "0AA0" => top-left clear, top-right Grove[17] #6ab844 (106, 184, 68, 255)
  assert.equal(slimeOff.data[3], 0);
  assert.deepEqual([...slimeOff.data.slice(4, 8)], [106, 184, 68, 255]);
  // Hero [11, 0, 13, 13] with flipX => [0, 11, 13, 13] tinted #ff00ff
  assert.equal(heroOff.data[3], 0, "flipped top-left pixel must be transparent");
  assert.deepEqual([...heroOff.data.slice(4, 8)], [255, 0, 255, 255], "flipped top-right pixel must be tinted #ff00ff");

  // Verify every fillRect coordinate and size is an integer
  for (const rect of mock.fills) {
    assert.ok(Number.isInteger(rect.x), `non-integer x=${rect.x}`);
    assert.ok(Number.isInteger(rect.y), `non-integer y=${rect.y}`);
    assert.ok(Number.isInteger(rect.w), `non-integer w=${rect.w}`);
    assert.ok(Number.isInteger(rect.h), `non-integer h=${rect.h}`);
  }
  assert.equal(mock.saveDepth, 0);
  assert.equal(mock.savedCount, mock.restoredCount);
  assert.ok(mock.draws.length === 2);
  assert.ok(mock.texts.some((t) => t.text === "DRAGON"));

  // dispose() cleanup oracle
  renderer.dispose();
  assert.equal(renderer.disposed, true);
  assert.equal(renderer.atlas.size, 0);
  assert.equal(renderer.registerSprite({ name: "late", w: 1, h: 1, pixels: [1] }), false);
  const after = renderer.render(scene);
  assert.equal(after.rendered, false);
  assert.equal(after.disposed, true);
});

// --- 5. Sprite atlas bounds & RLE fallback oracle ----------------------------

test("Oracle: sprite atlas enforces 1..64 dims, exact pixel length, <= 256 cap, and safe RLE fallback", () => {
  assert.equal(normalizeSpriteDef({ name: "bad-w", w: 0, h: 4, pixels: [] }), null);
  assert.equal(normalizeSpriteDef({ name: "too-big", w: MAX_SPRITE_DIM + 1, h: 1, pixels: new Array(MAX_SPRITE_DIM + 1).fill(1) }), null);
  assert.equal(normalizeSpriteDef({ name: "mismatch", w: 4, h: 4, pixels: [1, 2, 3] }), null);
  assert.equal(normalizeSpriteDef({ name: "__proto__", w: 1, h: 1, pixels: [1] }), null);
  assert.equal(decodeAsciiPixels("012", 4), null);

  // Out-of-range palette indices map to transparent (0)
  const clamped = normalizeSpriteDef({ name: "clamp", w: 4, h: 1, pixels: [-5, 33, 12, NaN] });
  assert.deepEqual([...clamped.pixels], [0, 0, 12, 0]);

  // Hex color array validates through strict hex whitelist
  const hexSpr = normalizeSpriteDef({ name: "hex", w: 3, h: 1, pixels: ["#f00", "url(x)", ""] });
  assert.deepEqual(hexSpr.colors, ["#ff0000", "", ""]);

  // Atlas cap at 256 sprites
  const atlas = createSpriteAtlas({ canvasFactory: null });
  for (let i = 0; i < MAX_ATLAS_SPRITES + 20; i++) {
    const ok = atlas.register({ name: `s${i}`, w: 2, h: 1, pixels: [1, 2] });
    assert.equal(ok, i < MAX_ATLAS_SPRITES);
  }
  assert.equal(atlas.size, MAX_ATLAS_SPRITES);

  // Re-registering existing key succeeds and invalidates cache
  const bm1 = atlas.getBitmap("s0", GROVE_PALETTE);
  assert.ok(bm1 && Array.isArray(bm1.runs));
  assert.equal(bm1.runs.length, 2);
  assert.equal(atlas.register({ name: "s0", w: 2, h: 1, pixels: [11, 11] }), true);
  const bm2 = atlas.getBitmap("s0", GROVE_PALETTE);
  assert.equal(bm2.runs.length, 1, "identical adjacent pixels coalesce into 1 RLE run");
  assert.equal(bm2.runs[0].color, GROVE_PALETTE[11]);

  // Bitmap cache stays strictly bounded <= MAX_BITMAP_CACHE
  for (let i = 0; i < MAX_BITMAP_CACHE + 25; i++) {
    atlas.getBitmap(`s${i % 50}`, GROVE_PALETTE, { tint: `#${i.toString(16).padStart(6, "0").slice(-6)}` });
  }
  assert.ok(atlas.cacheSize <= MAX_BITMAP_CACHE);
});

test("Oracle: minimal mock context without OffscreenCanvas renders registered sprite via RLE runs", () => {
  const atlas = createSpriteAtlas({ canvasFactory: null });
  atlas.register({ name: "dot", w: 2, h: 2, pixels: [13, 13, 0, 11] });
  const mock = createMockContext(64, 64);
  const stats = renderSceneFrame(
    mock.ctx,
    { w: 4, h: 4, entities: [{ kind: "dot", x: 1, y: 1, w: 2, h: 2 }] },
    { atlas }
  );
  assert.equal(stats.rendered, true);
  assert.equal(stats.spritesUsed, 1);
  assert.equal(stats.fallbacksUsed, 0);
  assert.ok(mock.fills.some((r) => r.color === GROVE_PALETTE[13]));
  assert.ok(mock.fills.some((r) => r.color === GROVE_PALETTE[11]));
});

// --- 6. Viewport & DPR aspect-preserving letterbox math oracle ---------------

test("Oracle: computeViewport preserves aspect ratio, snaps integers, and clamps DPR", () => {
  const vpWide = computeViewport(1000, 400, 40, 20, 2);
  assert.equal(vpWide.dpr, 2);
  assert.equal(vpWide.scale, 20);
  assert.equal(vpWide.drawW, 800);
  assert.equal(vpWide.drawH, 400);
  assert.equal(vpWide.offsetX, 100);
  assert.equal(vpWide.offsetY, 0);

  const vpTall = computeViewport(300, 600, 20, 20, 99);
  assert.equal(vpTall.dpr, MAX_DPR);
  assert.equal(vpTall.scale, 15);
  assert.equal(vpTall.drawW, 300);
  assert.equal(vpTall.drawH, 300);
  assert.equal(vpTall.offsetX, 0);
  assert.equal(vpTall.offsetY, 150);

  const vpTiny = computeViewport(10, 10, 48, 24, 0.25);
  assert.equal(vpTiny.dpr, 1);
  assert.ok(vpTiny.offsetX >= 0 && vpTiny.offsetY >= 0);
  assert.ok(vpTiny.offsetX + vpTiny.drawW <= vpTiny.width);
  assert.ok(vpTiny.offsetY + vpTiny.drawH <= vpTiny.height);

  assert.equal(snapInt(-0), 0);
  assert.equal(Object.is(snapInt(-0), 0), true);
  assert.equal(snapInt(NaN), 0);
  assert.equal(snapInt(Infinity), 0);
  assert.equal(snapInt(12.6), 13);
});

// --- 7. Untrusted / hostile / PBT fuzz inputs oracle -------------------------

test("Oracle: hostile inputs (oversized JSON, __proto__, NaN/Infinity, 1000 entities) never throw and obey caps", () => {
  const rejected = [
    null,
    undefined,
    0,
    42,
    true,
    "",
    "{bad json",
    "[]",
    "null",
    "{}",
    { unrelated: true },
    { w: 10, h: 10, __proto__: { polluted: true } },
    JSON.stringify({ w: 48, h: 24, pad: "x".repeat(MAX_SCENE_BYTES + 10) }),
    JSON.stringify({ w: 48, h: 24, pad: "\u4e2d".repeat(Math.ceil(MAX_SCENE_BYTES / 2)) }), // >64 KiB UTF-8
  ];
  for (const bad of rejected) {
    // Note: JS object literal `{ __proto__: ... }` sets prototype rather than own key;
    // test explicit own-key __proto__ separately below.
    if (bad && typeof bad === "object" && Object.getPrototypeOf(bad) !== Object.prototype) continue;
    assert.equal(canRenderScene(bad), false, `expected reject for ${typeof bad}`);
    assert.equal(normalizeScene(bad), null);
  }

  // Prototype pollution via JSON string & own property
  const protoJson = '{"w":20,"h":10,"__proto__":{"pwned":true},"constructor":{"bad":1},"entities":[{"x":1,"y":2,"tint":"url(evil)"}]}';
  const safeFromJson = normalizeScene(protoJson);
  assert.ok(safeFromJson);
  assert.equal({}.pwned, undefined);
  assert.equal(safeFromJson.entities[0].tint, null);

  const ownProto = Object.create(null);
  ownProto.w = 20;
  ownProto.h = 10;
  Object.defineProperty(ownProto, "__proto__", { value: { pwned: true }, enumerable: true });
  assert.equal(normalizeScene(ownProto), null);
  assert.equal({}.pwned, undefined);

  // Extreme numeric clamping & hard collection caps
  const huge = {
    w: 999999,
    h: -50,
    bg: "rgb(1,2,3)",
    camera: { x: Infinity, y: -Infinity },
    entities: Array.from({ length: 1000 }, (_, i) => ({
      x: i % 2 === 0 ? 1e12 : -1e12,
      y: NaN,
      w: 999,
      h: -5,
      hp: Infinity,
      tint: "javascript:alert(1)",
    })),
    projectiles: Array.from({ length: 400 }, () => ({ x: 1, y: 1 })),
    beams: Array.from({ length: 200 }, () => ({ x: 0, y: 0, w: 1, h: 1 })),
    particles: Array.from({ length: 400 }, () => ({ x: 2, y: 2 })),
    layers: Array.from({ length: 20 }, () => ({
      w: 40,
      h: 40,
      cells: new Array(1600).fill(1),
    })),
  };

  const n = normalizeScene(huge);
  assert.ok(n);
  assert.equal(n.w, 256);
  assert.equal(n.h, 1);
  assert.equal(n.bg, GROVE_PALETTE[1]);
  assert.equal(n.camera.x, 0);
  assert.equal(n.camera.y, 0);
  assert.equal(n.entities.length, MAX_ENTITIES);
  assert.equal(n.projectiles.length, MAX_PROJECTILES);
  assert.equal(n.beams.length, MAX_BEAMS);
  assert.equal(n.particles.length, MAX_PARTICLES);
  assert.ok(n.layers.length <= MAX_LAYERS);
  assert.equal(n.layers.length, 3, "three 1600-cell layers exhaust the 4096-cell budget");
  const totalCells = n.layers.reduce((sum, l) => sum + l.cells.length, 0);
  assert.equal(totalCells, MAX_TILE_CELLS);
  assert.equal(n.entities[0].x, MAX_COORD);
  assert.equal(n.entities[1].x, -MAX_COORD);
  assert.equal(n.entities[0].y, 0);
  assert.equal(n.entities[0].tint, null);
  assert.ok(n.meta.droppedCount > 0);

  // Separate check: MAX_LAYERS cap with small layers that fit inside MAX_TILE_CELLS
  const manySmallLayers = normalizeScene({
    w: 4,
    h: 4,
    layers: Array.from({ length: 20 }, () => ({ w: 2, h: 2, cells: [1, 1, 1, 1] })),
  });
  assert.equal(manySmallLayers.layers.length, MAX_LAYERS);
  assert.equal(manySmallLayers.meta.droppedCount, 20 - MAX_LAYERS);
});

test("Oracle (PBT fuzz): 500 deterministic fuzzed payloads never throw, preserve invariants, and balance ctx save/restore", () => {
  const rng = makeRng(0x5c3e9a1b);
  const pick = (arr) => arr[Math.floor(rng() * arr.length)];
  const fuzzVals = [
    null,
    undefined,
    NaN,
    Infinity,
    -Infinity,
    0,
    -99999,
    99999,
    1.5,
    "",
    "abc",
    "#f0f",
    "#112233",
    "url(evil)",
    "__proto__",
    true,
    false,
    [],
    {},
  ];

  for (let i = 0; i < 500; i++) {
    const payload =
      i % 5 === 0
        ? JSON.stringify({ w: pick(fuzzVals), h: pick(fuzzVals), entities: [{ x: pick(fuzzVals), y: pick(fuzzVals) }] })
        : {
            w: Math.floor(rng() * 80) - 10,
            h: Math.floor(rng() * 80) - 10,
            stage: pick(fuzzVals),
            theme: pick(fuzzVals),
            bg: pick(fuzzVals),
            px: pick(fuzzVals),
            dual: pick([true, false, undefined]),
            room: pick([1, 7, undefined]),
            player: pick([[1, 2, 3], { x: pick(fuzzVals), y: pick(fuzzVals) }, null, "bad"]),
            entities: Array.from({ length: Math.floor(rng() * 20) }, () =>
              rng() < 0.2
                ? pick(fuzzVals)
                : {
                    kind: pick(fuzzVals),
                    t: pick(fuzzVals),
                    x: pick(fuzzVals),
                    y: pick(fuzzVals),
                    hp: pick(fuzzVals),
                    tint: pick(fuzzVals),
                    flip: pick([true, false, "x", "y", "xy", "bad"]),
                  }
            ),
            particles: Array.from({ length: Math.floor(rng() * 10) }, () => ({
              x: pick(fuzzVals),
              y: pick(fuzzVals),
              color: pick(fuzzVals),
              alpha: pick(fuzzVals),
              shape: pick(["square", "ring", "spark", "bad"]),
            })),
          };

    const norm = normalizeScene(payload);
    if (norm) {
      assert.ok(norm.w >= 1 && norm.w <= 256);
      assert.ok(norm.h >= 1 && norm.h <= 256);
      assert.equal(norm.palette.length, 33);
      assert.equal(norm.palette[0], "");
      assert.ok(norm.entities.length <= MAX_ENTITIES);
      assert.ok(norm.particles.length <= MAX_PARTICLES);
      assert.match(norm.bg, /^#[0-9a-f]{6}$/);

      const mock = createMockContext(240, 180);
      const res = renderSceneFrame(mock.ctx, norm, { tick: i });
      assert.equal(res.rendered, true);
      assert.equal(mock.saveDepth, 0);
      for (const rect of mock.fills) {
        assert.ok(Number.isFinite(rect.x) && Number.isFinite(rect.y));
        assert.ok(Number.isFinite(rect.w) && Number.isFinite(rect.h));
      }
    }
  }
  assert.equal({}.polluted, undefined);
});

// --- 8. Round 2 regression oracles (brand, DoS, errors, lifecycle, bounds) ---

test("Oracle (R2-1): unbranded valid:true objects cannot bypass normalizeScene or CSP/cap guards", () => {
  const forged = {
    valid: true,
    w: 20,
    h: 10,
    bg: "url(javascript:alert(1))",
    entities: Array.from({ length: 400 }, () => ({
      x: 1,
      y: 1,
      tint: "red;background:url(evil)",
    })),
  };
  const mock = createMockContext(200, 100);
  const res = renderSceneFrame(mock.ctx, forged, { tick: 1 });
  assert.equal(res.rendered, true);
  assert.equal(res.entitiesDrawn, MAX_ENTITIES, "forged valid:true must still obey MAX_ENTITIES");
  for (const fill of mock.fills) {
    assert.match(fill.color, /^#[0-9a-f]{6}$/, `non-hex fillStyle leaked: ${fill.color}`);
  }

  const minimalMock = createMockContext(100, 100);
  const minimalRes = renderSceneFrame(minimalMock.ctx, { valid: true });
  assert.equal(minimalRes.rendered, false);
  assert.equal(minimalRes.reason, "invalid_scene");
  assert.equal(minimalMock.saveDepth, 0);
});

// Observe the original input, including hole checks that never invoke get.
// Record violations outside the renderer because it catches input errors.
function withReadBudget(input, limit, allowed, run) {
  let reads = 0;
  let violation;
  function check(key) {
    if (++reads > limit || !allowed(key)) {
      violation = "unexpected input access " + String(key) + " at read " + reads;
      throw Error(violation);
    }
  }
  const result = run(new Proxy(input, {
    get(target, key) {
      check(key);
      return Reflect.get(target, key);
    },
    has(target, key) {
      check(key);
      return Reflect.has(target, key);
    },
    getOwnPropertyDescriptor(target, key) {
      check(key);
      return Reflect.getOwnPropertyDescriptor(target, key);
    },
    ownKeys() {
      violation = "enumerated the entire input";
      throw Error(violation);
    },
  }));
  assert.equal(violation, undefined);
  return result;
}

test("Oracle (R2-2): sparse 10M and 1M null arrays scan at most four slots per entity or sprite", () => {
  const sparse10M = new Array(10_000_000);
  const entityCap = 4 * MAX_ENTITIES;
  const spriteCap = 4 * MAX_ATLAS_SPRITES;
  const prefix = cap => key => key === "length" || (typeof key === "string" && /^\d+$/.test(key) && Number(key) < cap);

  // One presence check per slot, one read per present value, plus length
  // for the loop bound and (for scenes) accounting for the skipped tail.
  const sSparse = withReadBudget(sparse10M, entityCap + 3, prefix(entityCap),
    entities => normalizeScene({ w: 48, h: 24, entities }));
  assert.ok(sSparse);
  assert.equal(sSparse.entities.length, 0);
  assert.equal(sSparse.meta.droppedCount, sparse10M.length - entityCap);

  const atlas = createSpriteAtlas({ canvasFactory: null });
  const reg = withReadBudget(sparse10M, spriteCap + 1, prefix(spriteCap),
    manifest => atlas.registerManifest(manifest));
  assert.equal(reg, 0);
  assert.equal(atlas.size, 0);

  // A scanner that skips the whole sparse manifest must not pass either.
  sparse10M[spriteCap - 1] = { name: "inside", w: 1, h: 1, pixels: [1] };
  sparse10M[spriteCap] = { name: "outside", w: 1, h: 1, pixels: [1] };
  assert.equal(withReadBudget(sparse10M, spriteCap + 2, prefix(spriteCap),
    manifest => atlas.registerManifest(manifest)), 1);
  assert.deepEqual(atlas.names(), ["inside"]);

  const millionNulls = new Array(1_000_000).fill(null);
  const sNulls = withReadBudget(millionNulls, 2 * entityCap + 3, prefix(entityCap),
    entities => normalizeScene({ w: 48, h: 22, px: 24, dual: false, entities }));
  assert.ok(sNulls);
  assert.equal(sNulls.entities.length, 1); // player only
  assert.equal(sNulls.meta.droppedCount, millionNulls.length - entityCap);
});

test("Oracle (R2-2): stage, kind and sprite slice 10MB strings before cleaning", t => {
  const hugeStr = "a".repeat(10_000_000);
  const hugeSpaces = " ".repeat(10_000_000) + "x";
  // Scope primitive-string probes to these two synchronous calls.
  const slice = t.mock.method(String.prototype, "slice");
  const cleaners = ["replace", "trim", "toLowerCase"].map(name => t.mock.method(String.prototype, name));
  let sHugeStr, sHugeSpaces;
  try {
    sHugeStr = normalizeScene({
      w: 16,
      h: 16,
      stage: hugeStr,
      entities: [{ kind: hugeStr, sprite: hugeStr, x: 1, y: 1 }],
    });
    sHugeSpaces = normalizeScene({
      w: 16,
      h: 16,
      stage: hugeSpaces,
      entities: [{ kind: hugeSpaces, x: 1, y: 1 }],
    });
  } finally {
    t.mock.restoreAll();
  }
  const prefixes = slice.mock.calls.filter(call => call.this.length >= hugeStr.length);
  assert.deepEqual(prefixes.map(call => call.arguments), [[0, 128], [0, 128], [0, 256], [0, 128], [0, 128]]);
  for (const cleaner of cleaners) {
    assert.ok(cleaner.mock.calls.every(call => call.this.length <= 256), "cleaned an unbounded string");
  }
  assert.ok(sHugeStr);
  assert.equal(sHugeStr.stage, "a".repeat(32));
  assert.equal(sHugeStr.entities[0].kind, "a".repeat(32));
  assert.equal(sHugeStr.entities[0].sprite, sHugeStr.entities[0].kind);
  assert.ok(sHugeSpaces);
  assert.equal(sHugeSpaces.stage, "");
  assert.equal(sHugeSpaces.entities[0].kind, "enemy");
});

test("Oracle (R2-3): shared opts.atlas survives dispose(), while owned atlas clears and zeros backing canvases", () => {
  const offscreen = createOffscreenFactory();
  const sharedAtlas = createSpriteAtlas({ canvasFactory: offscreen.factory });
  assert.equal(sharedAtlas.register({ name: "hero", w: 2, h: 2, pixels: [11, 12, 13, 14] }), true);

  const c1 = createMockCanvas(160, 120);
  const c2 = createMockCanvas(160, 120);
  const r1 = createSceneRenderer(c1.canvas, { atlas: sharedAtlas });
  const r2 = createSceneRenderer(c2.canvas, { atlas: sharedAtlas });

  r1.render({ w: 10, h: 10, entities: [{ kind: "hero", x: 1, y: 1 }] });
  r1.dispose();
  assert.equal(r1.disposed, true);
  assert.equal(sharedAtlas.size, 1, "disposing non-owning renderer must preserve shared atlas");
  assert.equal(r2.atlas.has("hero"), true);
  assert.equal(offscreen.created[0].width, 2);
  assert.equal(offscreen.created[0].height, 2);

  // Owned atlas must clear sprites and zero backing canvas dims on dispose()
  const ownOffscreen = createOffscreenFactory();
  const c3 = createMockCanvas(160, 120);
  const rOwned = createSceneRenderer(c3.canvas, { atlasOpts: { canvasFactory: ownOffscreen.factory } });
  rOwned.registerSprite({ name: "hero", w: 2, h: 2, pixels: [11, 12, 13, 14] });
  rOwned.render({ w: 10, h: 10, entities: [{ kind: "hero", x: 1, y: 1 }] });
  assert.equal(ownOffscreen.created.length, 1);
  assert.equal(ownOffscreen.created[0].width, 2);
  rOwned.dispose();
  assert.equal(rOwned.atlas.size, 0);
  assert.equal(rOwned.atlas.cacheSize, 0);
  assert.equal(ownOffscreen.created[0].width, 0);
  assert.equal(ownOffscreen.created[0].height, 0);
});

test("Oracle (R2-4): null opts, throwing getters, and throwing Canvas2D methods degrade safely", () => {
  // Null opts across all 5 entrypoints
  const atlas = createSpriteAtlas(null);
  assert.equal(atlas.register({ name: "hero", w: 1, h: 1, pixels: [11] }), true);
  assert.ok(atlas.getBitmap("hero", GROVE_PALETTE, null));
  const { canvas, mock } = createMockCanvas(160, 120);
  assert.equal(renderSceneFrame(mock.ctx, { w: 8, h: 8, entities: [{ kind: "hero", x: 1, y: 1 }] }, null).rendered, true);
  const renderer = createSceneRenderer(canvas, null);
  assert.equal(renderer.render({ w: 8, h: 8, entities: [{ kind: "hero", x: 1, y: 1 }] }, null).rendered, true);
  renderer.dispose();

  // Throwing getter in normalizeSpriteDef
  const badDef = { name: "boom", w: 1, h: 1 };
  Object.defineProperty(badDef, "pixels", {
    enumerable: true,
    get() {
      throw new Error("sprite getter boom");
    },
  });
  assert.equal(normalizeSpriteDef(badDef), null);

  // Throwing ctx.save
  const saveThrowMock = createMockContext(100, 100);
  saveThrowMock.ctx.save = () => {
    throw new Error("save fail");
  };
  const rSave = renderSceneFrame(saveThrowMock.ctx, { w: 8, h: 8 });
  assert.equal(rSave.rendered, false);
  assert.equal(rSave.reason, "ctx_error");
  assert.equal(saveThrowMock.restoredCount, 0, "must not call restore() if save() threw");

  // Throwing ctx.fillRect
  const fillThrowMock = createMockContext(100, 100);
  fillThrowMock.ctx.fillRect = () => {
    throw new Error("fillRect fail");
  };
  const rFill = renderSceneFrame(fillThrowMock.ctx, { w: 8, h: 8 });
  assert.equal(rFill.rendered, false);
  assert.equal(rFill.reason, "ctx_error");
  assert.equal(fillThrowMock.savedCount, fillThrowMock.restoredCount);

  // Throwing ctx.drawImage falls back cleanly to fallback entity geometry
  const offscreen = createOffscreenFactory();
  const drawAtlas = createSpriteAtlas({ canvasFactory: offscreen.factory });
  drawAtlas.register({ name: "hero", w: 2, h: 2, pixels: [11, 12, 13, 14] });
  const drawThrowMock = createMockContext(100, 100);
  drawThrowMock.ctx.drawImage = () => {
    throw new Error("drawImage boom");
  };
  const rDraw = renderSceneFrame(drawThrowMock.ctx, { w: 8, h: 8, entities: [{ kind: "hero", x: 1, y: 1 }] }, { atlas: drawAtlas });
  assert.equal(rDraw.rendered, true);
  assert.equal(rDraw.spritesUsed, 0);
  assert.equal(rDraw.fallbacksUsed, 1);
  assert.equal(drawThrowMock.saveDepth, 0);

  // Throwing ctx.fillText degrades HUD text cleanly without failing the frame
  const textThrowMock = createMockContext(200, 120);
  textThrowMock.ctx.fillText = () => {
    throw new Error("fillText fail");
  };
  const rText = renderSceneFrame(textThrowMock.ctx, {
    w: 20,
    h: 12,
    entities: [{ kind: "boss", role: "boss", x: 5, y: 2, hp: 5, maxHp: 10 }],
  });
  assert.equal(rText.rendered, true);
  assert.equal(textThrowMock.saveDepth, 0);

  // Throwing ctx.restore never propagates
  const restoreThrowMock = createMockContext(100, 100);
  restoreThrowMock.ctx.restore = () => {
    throw new Error("restore fail");
  };
  const rRestore = renderSceneFrame(restoreThrowMock.ctx, { w: 8, h: 8 });
  assert.equal(rRestore.rendered, true);
});

test("Oracle (R2-5): resize() aligns with computeViewport max 8192px and tiny canvases skip boss HUD", () => {
  const c1 = createMockCanvas(320, 240);
  const renderer = createSceneRenderer(c1.canvas);
  const wide = renderer.resize(2560, 1440, 4);
  assert.ok(wide.width <= 8192 && wide.height <= 8192);
  assert.equal(wide.width, 8192);
  assert.equal(wide.height, 4608); // 16:9 aspect ratio preserved
  const vpWide = computeViewport(wide.width, wide.height, 48, 24, wide.dpr);
  assert.equal(vpWide.width, wide.width);
  assert.equal(vpWide.height, wide.height);

  const sq = renderer.resize(4096, 4096, 4);
  assert.equal(sq.width, 8192);
  assert.equal(sq.height, 8192);
  const vpSq = computeViewport(sq.width, sq.height, 48, 24, sq.dpr);
  assert.equal(vpSq.width, sq.width);
  assert.equal(vpSq.height, sq.height);
  renderer.dispose();

  for (const [w, h] of [[0, 0], [10, 10]]) {
    const mock = createMockContext(w, h);
    const res = renderSceneFrame(mock.ctx, {
      w: 48,
      h: 22,
      px: 24,
      dual: false,
      entities: [{ t: 3, x: 22, y: 3, hp: 10, s: 0, cap: false }],
    });
    assert.equal(res.rendered, true);
    assert.equal(mock.texts.length, 0, `${w}x${h} canvas must skip boss HUD text`);
  }
});

test("Oracle (R2-6): flipX string 'false', nested dangerous keys, and extra/tile droppedCount accounting", () => {
  const sFlip = normalizeScene({
    w: 16,
    h: 16,
    entities: [
      { kind: "hero", x: 1, y: 1, flipX: "false", flipY: "false" },
      { kind: "hero", x: 2, y: 1, flipX: "true", flipY: "1" },
    ],
  });
  assert.equal(sFlip.entities[0].flipX, false);
  assert.equal(sFlip.entities[0].flipY, false);
  assert.equal(sFlip.entities[1].flipX, true);
  assert.equal(sFlip.entities[1].flipY, true);

  // Nested dangerous keys are rejected safely
  const poisonCam = Object.create(null);
  poisonCam.x = 5;
  poisonCam.y = 5;
  Object.defineProperty(poisonCam, "__proto__", { value: { pwn: 1 }, enumerable: true });
  const sPoison = normalizeScene({ w: 10, h: 10, camera: poisonCam });
  assert.deepEqual(sPoison.camera, { x: 0, y: 0 });
  assert.equal({}.pwn, undefined);

  // extraParticles / extraBeams truncation increments meta.droppedCount
  const sExtra = normalizeScene({
    w: 48,
    h: 22,
    px: 24,
    dual: false,
    entities: [],
    particles: Array.from({ length: MAX_PARTICLES + 10 }, () => ({ x: 1, y: 1 })),
    beams: Array.from({ length: MAX_BEAMS + 5 }, () => ({ x: 1, y: 1, w: 1, h: 1 })),
  });
  assert.equal(sExtra.particles.length, MAX_PARTICLES);
  assert.equal(sExtra.beams.length, MAX_BEAMS);
  assert.equal(sExtra.meta.droppedCount, 15);

  // Layers skipped due to exhausted tile cell budget increment droppedCount
  const sBudget = normalizeScene({
    w: 64,
    h: 64,
    layers: [
      { w: 64, h: 64, cells: new Array(4096).fill(1) },
      { w: 4, h: 4, cells: new Array(16).fill(1) },
    ],
  });
  assert.equal(sBudget.layers.length, 1);
  assert.equal(sBudget.meta.droppedCount, 1);
});

test("Oracle (R3-1): tileColors cell-driven lookup avoids 500k-key EnumCache DoS and resolves keys past index 64", () => {
  const bigColors = Object.create(null);
  for (let i = 0; i < 500_000; i++) {
    bigColors[`k${i}`] = "#123456";
  }
  // Single-char keys added after 500k filler keys must still resolve when used in cells
  bigColors["#"] = "#ff0000";
  bigColors["="] = "#00ff00";
  bigColors["."] = "#0000ff";

  const rows = [
    "#.=.",
    ".=.#",
  ];

  // Three forbidden-key checks, then one existence check and one read
  // per distinct cell character, irrespective of the other 500k keys.
  const keys = new Set(["__proto__", "constructor", "prototype", "#", "=", "."]);
  const scene = withReadBudget(bigColors, 3 + 2 * 3, key => keys.has(key), tileColors => normalizeScene({
    w: 4,
    h: 2,
    layers: [{ w: 4, h: 2, rows, tileColors }],
  }));

  assert.ok(scene);
  assert.equal(scene.layers.length, 1);
  assert.equal(scene.layers[0].tileColors["#"], "#ff0000");
  assert.equal(scene.layers[0].tileColors["="], "#00ff00");
  assert.equal(scene.layers[0].tileColors["."], "#0000ff");
  assert.equal(Object.keys(scene.layers[0].tileColors).length, 3);
});

test("Oracle (R3-2): validateColor rejects 10MB non-hex strings before running the regex", t => {
  const hugeHex = "#" + "a".repeat(10_000_000);
  const regex = t.mock.method(RegExp.prototype, "test");
  let result, short;
  try {
    result = validateColor(hugeHex, null);
    short = validateColor("#abc");
  } finally {
    t.mock.restoreAll();
  }
  assert.equal(result, null);
  assert.equal(short, "#aabbcc");
  assert.ok(regex.mock.calls.some(call => call.arguments[0] === "#abc"));
  assert.ok(!regex.mock.calls.some(call => call.arguments[0] === hugeHex));
  assert.equal(validateColor("#A1B2C3"), "#a1b2c3");
  assert.equal(validateColor("#abcd"), null);
  assert.equal(validateColor("#12345678"), null);
});

test("Oracle (R3-3): normalizeScene deeply freezes returned scene graph preventing post-normalization bypass", () => {
  const scene = normalizeScene({
    w: 16,
    h: 12,
    bg: "#112233",
    camera: { x: 1, y: 2 },
    palette: ["#000000", "#223344"],
    layers: [{ w: 2, h: 2, rows: ["#.", ".#"], tileColors: { "#": "#abcdef" } }],
    entities: [{ kind: "boss", role: "boss", x: 4, y: 4, hp: 5, maxHp: 10 }],
    projectiles: [{ kind: "bolt", x: 2, y: 2 }],
    beams: [{ x: 1, y: 1, w: 2, h: 2, color: "#35d6bd" }],
    particles: [{ x: 3, y: 3, color: "#ffc94c" }],
  });

  assert.ok(scene);
  assert.equal(Object.isFrozen(scene), true);
  assert.equal(Object.isFrozen(scene.camera), true);
  assert.equal(Object.isFrozen(scene.palette), true);
  assert.equal(Object.isFrozen(scene.hud), true);
  assert.equal(Object.isFrozen(scene.meta), true);
  assert.equal(Object.isFrozen(scene.layers), true);
  assert.equal(Object.isFrozen(scene.layers[0]), true);
  assert.equal(Object.isFrozen(scene.layers[0].cells), true);
  assert.equal(Object.isFrozen(scene.layers[0].tileColors), true);
  assert.equal(Object.isFrozen(scene.entities), true);
  assert.equal(Object.isFrozen(scene.entities[0]), true);
  assert.equal(Object.isFrozen(scene.projectiles), true);
  assert.equal(Object.isFrozen(scene.projectiles[0]), true);
  assert.equal(Object.isFrozen(scene.beams), true);
  assert.equal(Object.isFrozen(scene.beams[0]), true);
  assert.equal(Object.isFrozen(scene.particles), true);
  assert.equal(Object.isFrozen(scene.particles[0]), true);

  // Strict-mode mutation throws and cannot smuggle bad fillStyle or exceed MAX_ENTITIES
  assert.throws(() => {
    scene.bg = "url(https://evil.example/mut.svg)";
  }, TypeError);
  assert.throws(() => {
    for (let i = 0; i < MAX_ENTITIES + 50; i++) {
      scene.entities.push({ kind: "evil", tint: "red;background:url(mut)", x: 0, y: 0, w: 1, h: 1 });
    }
  }, TypeError);
  assert.throws(() => {
    scene.layers[0].tileColors["#"] = "javascript:alert(1)";
  }, TypeError);

  const mock = createMockContext(160, 120);
  const res = renderSceneFrame(mock.ctx, scene, { tick: 1 });
  assert.equal(res.rendered, true);
  assert.ok(res.entitiesDrawn <= MAX_ENTITIES);
  for (const fill of mock.fills) {
    assert.match(fill.color, /^#[0-9a-f]{6}$/, `non-hex fillStyle leaked: ${fill.color}`);
  }
});

test("Oracle (R3-4): all throwing getters across 5 entrypoints, registerManifest, canvas dims, getContext, and restore degrade cleanly", () => {
  const makeThrowingOpts = (keys) => {
    const obj = {};
    for (const k of keys) {
      Object.defineProperty(obj, k, {
        enumerable: true,
        get() {
          throw new Error(`getter boom: ${k}`);
        },
      });
    }
    return obj;
  };

  // 1. createSpriteAtlas(throwingOpts)
  const throwingAtlasOpts = makeThrowingOpts(["maxSprites", "maxCache", "canvasFactory"]);
  const atlas = createSpriteAtlas(throwingAtlasOpts);
  assert.equal(atlas.register({ name: "hero", w: 1, h: 1, pixels: [11] }), true);

  // 2. atlas.getBitmap(..., throwingRenderOpts)
  const throwingRenderOpts = makeThrowingOpts(["flipX", "flipY", "tint"]);
  const bmp = atlas.getBitmap("hero", GROVE_PALETTE, throwingRenderOpts);
  assert.ok(bmp);

  // 3. renderSceneFrame(ctx, s, throwingOpts)
  const throwingFrameOpts = makeThrowingOpts([
    "width",
    "height",
    "dpr",
    "tick",
    "atlas",
    "letterboxColor",
    "showHud",
  ]);
  const m3 = createMockContext(160, 120);
  const r3 = renderSceneFrame(m3.ctx, { w: 8, h: 8, entities: [{ kind: "hero", x: 1, y: 1 }] }, throwingFrameOpts);
  assert.equal(r3.rendered, true);
  assert.equal(m3.saveDepth, 0);

  // 4. createSceneRenderer(canvas, throwingOpts)
  const throwingRendererOpts = makeThrowingOpts([
    "dpr",
    "atlas",
    "atlasOpts",
    "sprites",
    "letterboxColor",
    "showHud",
  ]);
  const c4 = createMockCanvas(160, 120);
  const renderer4 = createSceneRenderer(c4.canvas, throwingRendererOpts);

  // 5. renderer.render(s, throwingFrameOpts)
  const r5 = renderer4.render({ w: 8, h: 8, entities: [{ kind: "hero", x: 1, y: 1 }] }, throwingFrameOpts);
  assert.equal(r5.rendered, true);
  renderer4.dispose();

  // 6. atlas.registerManifest with throwing entry skips bad entry and keeps valid sibling + throwing header
  const throwingEntry = { name: "bad" };
  Object.defineProperty(throwingEntry, "pixels", {
    enumerable: true,
    get() {
      throw new Error("entry boom");
    },
  });
  const regCount = atlas.registerManifest({
    w: 1,
    h: 1,
    sprites: [throwingEntry, { name: "sibling", pixels: [12] }],
  });
  assert.equal(regCount, 1);
  assert.equal(atlas.has("sibling"), true);

  const throwingHeader = makeThrowingOpts(["sprites"]);
  assert.equal(atlas.registerManifest(throwingHeader), 0);

  const throwingArr = [null, { name: "arrSibling", w: 1, h: 1, pixels: [13] }];
  Object.defineProperty(throwingArr, 0, {
    enumerable: true,
    get() {
      throw new Error("array entry boom");
    },
  });
  assert.equal(atlas.registerManifest(throwingArr), 1);
  assert.equal(atlas.has("arrSibling"), true);

  // 7. renderer.render with throwing canvas.width / height getters
  const m7 = createMockContext(160, 120);
  const badDimCanvas = {
    getContext: () => m7.ctx,
    get width() {
      throw new Error("width boom");
    },
    get height() {
      throw new Error("height boom");
    },
  };
  const renderer7 = createSceneRenderer(badDimCanvas);
  const r7 = renderer7.render({ w: 8, h: 8 });
  assert.equal(r7.rendered, false);
  assert.equal(r7.reason, "ctx_error");
  renderer7.dispose();

  // 8. ctx.restore getter throws
  const m8 = createMockContext(100, 100);
  Object.defineProperty(m8.ctx, "restore", {
    configurable: true,
    get() {
      throw new Error("restoreGet boom");
    },
  });
  const r8 = renderSceneFrame(m8.ctx, { w: 8, h: 8 });
  assert.equal(r8.rendered, true);

  // 9. R2-F3: canvas.getContext("2d") throws
  const badCtxCanvas = {
    getContext() {
      throw new Error("getContext boom");
    },
  };
  const renderer9 = createSceneRenderer(badCtxCanvas);
  assert.equal(renderer9.render({ w: 8, h: 8 }).rendered, false);
  assert.equal(renderer9.render({ w: 8, h: 8 }).reason, "no_context");
  renderer9.dispose();

  // 10. Proxy throwing getPrototypeOf in isPlainObject
  const hostileProxy = new Proxy({}, {
    getPrototypeOf() {
      throw new Error("proto boom");
    },
  });
  assert.equal(normalizeScene(hostileProxy), null);
  assert.equal(createSpriteAtlas(hostileProxy).size, 0);
});

test("Oracle (R3-5): resize preserves aspect ratio above 8192px and star-swarm fractional wave 0.5 falls back to 18", () => {
  const c = createMockCanvas(320, 240);
  const renderer = createSceneRenderer(c.canvas);
  assert.deepEqual(renderer.resize(100000, 50000, 1), { width: 8192, height: 4096, dpr: 1 });
  assert.deepEqual(renderer.resize(100000, 1, 4), { width: 8192, height: 1, dpr: 4 });
  assert.deepEqual(renderer.resize(NaN, -5, 0), { width: 320, height: 1, dpr: 1 });
  renderer.dispose();

  const swarmHalfWave = normalizeScene({
    w: 48,
    h: 22,
    px: 24,
    dual: false,
    wave: 0.5,
    entities: [{ t: 3, x: 22, y: 3, hp: 10, s: 0, cap: false }],
  });
  assert.ok(swarmHalfWave);
  const queen = swarmHalfWave.entities.find((e) => e.role === "boss");
  assert.ok(queen);
  assert.equal(queen.maxHp, 18);
});
