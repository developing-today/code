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
  assert.equal(s.hud.bossMaxHp, 12);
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
  assert.equal(queen.angry, true); // 6 <= 12 * 0.5

  const flagship = s.entities.find((e) => e.kind === "flagship");
  assert.ok(flagship);
  assert.equal(flagship.captured, true);
  assert.equal(flagship.telegraph, 1);
  assert.equal(s.beams.length, 1, "tractor beam state=2 must emit a beam");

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
  const girder = normalizeScene({
    w: 28,
    h: 23,
    stage: 4,
    loop: 1,
    player: { x: 10, y: 18, facing: "left", climbing: false, jumping: true, hammer: 5 },
    ape: { x: 14, y: 3, pound: 2 },
    captive: { x: 12, y: 2 },
    rivets: 6,
    elevators: [8, 14],
    hazards: [{ k: "barrel", x: 6, y: 12, d: 1 }, null, { k: "fireball", x: 19, y: 16, d: -1 }],
    hammers: [{ x: 4, y: 15 }, "bad"],
    sprites: "grove-8x8",
  });
  assert.equal(girder.meta.sourceFormat, "girder-climb");
  assert.equal(girder.hud.rivets, 6);
  assert.equal(girder.hud.hammer, 5);
  assert.equal(girder.entities.find((e) => e.role === "player").flipX, true);
  assert.equal(girder.entities.find((e) => e.kind === "ape").telegraph, 1);
  assert.equal(girder.entities.filter((e) => e.role === "hazard").length, 2);
  assert.equal(girder.entities.filter((e) => e.role === "pickup").length, 1);

  const bubble = normalizeScene({
    w: 28,
    h: 20,
    stage: 5,
    loop: 1,
    player: { x: 5, y: 17, dir: -1, air: 0 },
    boss: { hp: 8, x: 14, y: 6 },
    ghost: { on: 1, x: 22, y: 4 },
    bubbles: [{ x: 9, y: 10, t: "hopper", a: 0, sp: "" }],
    enemies: [{ k: "hopper", x: 18, y: 12, a: 1, tg: 2 }],
    sprites: "grove-8x8",
  });
  assert.equal(bubble.meta.sourceFormat, "bubble-keep");
  assert.equal(bubble.theme, "dusk");
  assert.equal(bubble.hud.bossHp, 8);
  assert.equal(bubble.hud.bossLabel, "KING SLIME");
  assert.equal(bubble.projectiles.length, 1);
  assert.equal(bubble.projectiles[0].kind, "bubble");
  assert.equal(bubble.entities.find((e) => e.kind === "ghost").telegraph, 1);
  assert.equal(bubble.entities.find((e) => e.kind === "hopper").angry, true);

  const ember = normalizeScene({
    room: 7,
    name: "Sanctum",
    zone: "dungeon",
    w: 19,
    h: 11,
    player: [9, 8, 3],
    shield: true,
    slash: true,
    enemies: [[4, 9, 3, 7], [0, 4, 5, 2]],
    projs: [[3, 10, 6], [2, 12, 7]],
  });
  assert.equal(ember.meta.sourceFormat, "ember-quest");
  assert.equal(ember.theme, "ember");
  assert.equal(ember.room, 7);
  assert.equal(ember.hud.shield, true);
  assert.equal(ember.hud.slash, true);
  assert.equal(ember.hud.bossHp, 7);
  assert.equal(ember.hud.bossLabel, "EMBER WARDEN");
  assert.equal(ember.entities.find((e) => e.role === "player").sprite, "hero_slash");
  assert.equal(ember.entities.find((e) => e.role === "player").flipX, true);
  assert.equal(ember.projectiles.length, 2);
  assert.equal(ember.projectiles[0].kind, "bomb");
  assert.equal(ember.projectiles[1].kind, "boomerang");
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
