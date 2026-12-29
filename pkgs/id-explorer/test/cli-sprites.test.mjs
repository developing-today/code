import test from "node:test";
import assert from "node:assert/strict";
import {
  CLI_GAME_TYPES,
  CLI_SPRITE_LIBRARY,
  resolveCliGameType,
  resolveCliSprite,
  drawPixelSprite,
} from "../player/club/cli-sprites.mjs";
import {
  createGridCanvas,
  extractGameGrid,
  unwrapScreenText,
  tilePalette,
} from "../player/club/grid-canvas.mjs";
import { draw as drawPlayhouse } from "../player/club/playhouse.mjs";
import { createTouch } from "../player/touch/view.mjs";

const EXPECTED_TYPES = [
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

function makeSeededRng(seed = 0x51a7c0de) {
  let s = seed >>> 0;
  return () => {
    s = (Math.imul(1664525, s) + 1013904223) >>> 0;
    return s / 0x100000000;
  };
}

function makeRoundRectOnlyRecorder() {
  const ops = [];
  const colors = new Set();
  const labels = [];
  let depth = 0;
  let lastColor = "";
  const finite = args => assert.ok(args.every(Number.isFinite), `Non-finite draw args: ${JSON.stringify(args)}`);
  const c = {
    set fillStyle(v) {
      lastColor = v;
      if (typeof v === "string") colors.add(v);
    },
    save() { depth++; },
    restore() { assert.ok(depth > 0, "unbalanced restore"); depth--; },
    createLinearGradient() {
      return { addColorStop(_, col) { colors.add(col); } };
    },
    beginPath() { ops.push({ op: "beginPath" }); },
    closePath() {},
    moveTo(...args) { finite(args); },
    lineTo(...args) { finite(args); },
    translate(...args) { finite(args); },
    scale(...args) { finite(args); },
    ellipse(...args) { finite(args); },
    stroke() {},
    fill() { ops.push({ op: "fill", color: lastColor }); },
    roundRect(x, y, w, h, r) {
      finite([x, y, w, h, r]);
      ops.push({ op: "roundRect", x, y, w, h, r, color: lastColor });
    },
    fillText(text, ...args) {
      assert.equal(typeof text, "string");
      finite(args);
      labels.push(text);
    },
  };
  return {
    c,
    ops,
    colors,
    labels,
    balanced() { assert.equal(depth, 0, "save/restore stack unbalanced"); },
  };
}

function makeFakeDomEnv() {
  const fills = [];
  const rects = [];
  const texts = [];
  const makeNode = tag => {
    const attrs = new Map();
    const classes = new Set();
    const node = {
      tagName: tag.toUpperCase(),
      nodeName: tag.toUpperCase(),
      className: "",
      textContent: "",
      dataset: {},
      style: {
        setProperty(k, v) { this[k] = v; },
      },
      childNodes: [],
      children: [],
      parentNode: null,
      isConnected: false,
      clientWidth: 360,
      width: 0,
      height: 0,
      classList: {
        add(c) { classes.add(c); },
        remove(c) { classes.delete(c); },
        toggle(c, f) { if (f) classes.add(c); else classes.delete(c); },
        contains(c) { return classes.has(c); },
      },
      setAttribute(k, v) { attrs.set(k, String(v)); },
      getAttribute(k) { return attrs.get(k) ?? null; },
      removeAttribute(k) { attrs.delete(k); },
      addEventListener() {},
      removeEventListener() {},
      getBoundingClientRect() { return { left: 0, top: 0, width: 360, height: 240 }; },
      append(...kids) {
        for (const kid of kids) {
          if (!kid || typeof kid === "string") continue;
          kid.parentNode = node;
          node.childNodes.push(kid);
          node.children.push(kid);
        }
      },
      replaceWith(fresh) {
        if (!node.parentNode) return;
        const idx = node.parentNode.childNodes.indexOf(node);
        if (idx >= 0) {
          fresh.parentNode = node.parentNode;
          node.parentNode.childNodes[idx] = fresh;
          node.parentNode.children[idx] = fresh;
        }
      },
      remove() {
        if (!node.parentNode) return;
        const idx = node.parentNode.childNodes.indexOf(node);
        if (idx >= 0) {
          node.parentNode.childNodes.splice(idx, 1);
          node.parentNode.children.splice(idx, 1);
        }
        node.parentNode = null;
      },
      get lastChild() { return node.childNodes[node.childNodes.length - 1] ?? null; },
      replaceChildren(...kids) {
        node.childNodes = [];
        node.children = [];
        node.append(...kids);
      },
      querySelector(sel) {
        const wantTag = sel.toUpperCase();
        const walk = cur => {
          for (const ch of cur.childNodes) {
            if (ch.tagName === wantTag || (sel.startsWith(".") && ch.className.split(/\s+/).includes(sel.slice(1)))) {
              return ch;
            }
            const found = walk(ch);
            if (found) return found;
          }
          return null;
        };
        return walk(node);
      },
    };
    if (tag === "canvas") {
      let curFill = "";
      const ctx = {
        set fillStyle(v) { curFill = v; if (typeof v === "string") fills.push(v); },
        get fillStyle() { return curFill; },
        strokeStyle: "",
        lineWidth: 1,
        font: "",
        textAlign: "",
        textBaseline: "",
        save() {},
        restore() {},
        setTransform() {},
        beginPath() {},
        closePath() {},
        moveTo() {},
        lineTo() {},
        quadraticCurveTo() {},
        arc() {},
        roundRect(x, y, w, h, r) { rects.push({ op: "roundRect", x, y, w, h, r, color: curFill }); },
        fill() {},
        stroke() {},
        fillRect(x, y, w, h) { rects.push({ op: "fillRect", x, y, w, h, color: curFill }); },
        strokeRect() {},
        fillText(t, x, y) { texts.push({ text: String(t), x, y, color: curFill }); },
        createLinearGradient() { return { addColorStop() {} }; },
      };
      node.getContext = () => ctx;
    }
    return node;
  };
  return {
    document: { createElement: makeNode, hidden: false },
    window: { innerWidth: 480, innerHeight: 768, devicePixelRatio: 1 },
    fills,
    rects,
    texts,
    makeNode,
  };
}

function withFakeDom(fn) {
  const env = makeFakeDomEnv();
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  globalThis.document = env.document;
  globalThis.window = env.window;
  try {
    return fn(env);
  } finally {
    if (prevDoc === undefined) delete globalThis.document;
    else globalThis.document = prevDoc;
    if (prevWin === undefined) delete globalThis.window;
    else globalThis.window = prevWin;
  }
}

test("oracle: CLI_GAME_TYPES is frozen with the exact 16 archetypes and CLI_SPRITE_LIBRARY obeys all pixel-art invariants", () => {
  assert.ok(Object.isFrozen(CLI_GAME_TYPES));
  assert.deepEqual([...CLI_GAME_TYPES], EXPECTED_TYPES);
  assert.ok(Object.isFrozen(CLI_SPRITE_LIBRARY));

  const names = Object.keys(CLI_SPRITE_LIBRARY);
  assert.ok(names.length >= 60, `Expected >= 60 sprites, got ${names.length}`);

  const hexRe = /^#[0-9a-f]{6}([0-9a-f]{2})?$/i;
  for (const [name, sprite] of Object.entries(CLI_SPRITE_LIBRARY)) {
    assert.ok(Object.isFrozen(sprite), `${name} must be frozen`);
    assert.ok(Object.isFrozen(sprite.matrix), `${name}.matrix must be frozen`);
    assert.ok(Object.isFrozen(sprite.palette), `${name}.palette must be frozen`);
    assert.ok(sprite.matrix.length >= 8, `${name} height >= 8`);
    const width = sprite.matrix[0].length;
    assert.ok(width >= 8, `${name} width >= 8`);

    let filledPixels = 0;
    const distinctColors = new Set();
    for (const row of sprite.matrix) {
      assert.equal(row.length, width, `${name} must be rectangular`);
      for (const ch of row) {
        if (ch === "." || ch === " ") continue;
        const col = sprite.palette[ch];
        assert.ok(typeof col === "string" && hexRe.test(col), `${name} char '${ch}' must map to valid hex color`);
        assert.notEqual(col.toLowerCase(), "#132245", `${name} must never use forbidden #132245`);
        filledPixels++;
        distinctColors.add(col.toLowerCase());
      }
    }
    assert.ok(filledPixels >= 4, `${name} must have genuine pixel content`);
    const isSolidOneColorBox = filledPixels === width * sprite.matrix.length && distinctColors.size < 2;
    assert.equal(isSolidOneColorBox, false, `${name} must not be a solid 1-color rectangle stub`);
  }
});

test("oracle: resolveCliGameType maps all 8 pure CLI games, all 26 playhouse games, all 29 touch tile games, plus heuristics & generic-cli fallback", () => {
  const known = {
    // 8 pure CLI games
    "rogue-fov-dungeon": "roguelike",
    "snake-arena": "snake",
    "sokoban": "sokoban",
    "cart-runner": "platformer-runner",
    "defender-scroll": "space-shooter",
    "tempest-tunnel": "space-shooter",
    "sonar-hunt": "submarine-sonar",
    "lunar-lander": "lander",
    // 26 playhouse defaultBoard games
    "artillery-wind": "artillery-tank",
    "binairo": "minesweeper-logic",
    "tents-and-trees": "minesweeper-logic",
    "shikaku": "minesweeper-logic",
    "elevator-dispatch": "sim-sandbox",
    "wildfire-spread": "sim-sandbox",
    "epidemic-grid": "sim-sandbox",
    "fish-tank-sim": "sim-sandbox",
    "bridge-builder": "sim-sandbox",
    "window-tax": "minesweeper-logic",
    "lantern-logic": "minesweeper-logic",
    "minesweeper": "minesweeper-logic",
    "reef-rush": "sim-sandbox",
    "centipede-trail": "centipede",
    "berzerk-rooms": "maze-arcade",
    "cave-copter": "lander",
    "maze-race": "maze-arcade",
    "particle-playground": "sim-sandbox",
    "domino-topple": "sim-sandbox",
    "bomber-arena": "bomber",
    "marble-roll": "platformer-runner",
    "river-crossing": "platformer-runner",
    "tower-defense-grid": "tower-defense",
    "orbit-arcade": "space-shooter",
    "lemming-rescue": "platformer-runner",
    "pipe-puzzle": "sim-sandbox",
    // 29 touch tile games
    "horde-survival": "horde-brawler",
    "joust-flap": "platformer-runner",
    "gauntlet-crawl": "roguelike",
    "missile-command": "artillery-tank",
    "stunt-bike-trials": "platformer-runner",
    "arc-sling": "artillery-tank",
    "chain-blobs": "tetromino",
    "tetromino-well": "tetromino",
    "bloodline-ascent": "roguelike",
    "core-arena": "maze-arcade",
    "echo-spire": "platformer-runner",
    "ghost-armada": "space-shooter",
    "horde-vanguard": "horde-brawler",
    "pinball-table": "maze-arcade",
    "sand-factory": "sim-sandbox",
    "stix-slice": "maze-arcade",
    "twinstick-arena": "horde-brawler",
    "vaultbreak": "roguelike",
    "vector-tank": "artillery-tank",
    "ant-colony-sim": "sim-sandbox",
    "copper-current": "platformer-runner",
    "axiom-blocks": "sokoban",
    "orb-merge": "sim-sandbox",
    "wireworld-lab": "sim-sandbox",
    "falling-sand-lab": "sim-sandbox",
    "traffic-flow-sim": "sim-sandbox",
    "boids-flock": "sim-sandbox",
    "gravity-slalom": "lander",
    "tangram": "sim-sandbox",
  };
  for (const [id, expected] of Object.entries(known)) {
    const actual = resolveCliGameType(id);
    assert.equal(actual, expected, `Expected ${id} -> ${expected}, got ${actual}`);
    assert.ok(CLI_GAME_TYPES.includes(actual));
  }

  // Metadata genre inference for unknown IDs
  assert.equal(resolveCliGameType("mystery-x", null, { primaryGenre: "Roguelike" }), "roguelike");
  assert.equal(resolveCliGameType("mystery-y", null, { genres: ["Arcade", "Space Shooter"] }), "space-shooter");

  // ASCII token heuristics over both string[] and string[][]
  assert.equal(resolveCliGameType("unknown-box", ["#####", "#.@$#", "#####"]), "sokoban");
  assert.equal(resolveCliGameType("unknown-sub", [["~", "~", "~", "~"], ["~", "~", "+", "~"], ["~", "~", "~", "S"]]), "submarine-sonar");
  assert.equal(resolveCliGameType("unknown-pipes", ["┌─┐", "│┼│", "└─┘"]), "sim-sandbox");

  // Clean fallback to generic-cli
  assert.equal(resolveCliGameType("totally-unclassified-xyz", ["...", "...", "..."]), "generic-cli");
  assert.equal(resolveCliGameType("", null, null), "generic-cli");
});

test("oracle: resolveCliSprite covers all 16 game types + generic-cli + non-mutating theme tinting + preserveDigits", () => {
  const sampleTokensByType = {
    "roguelike": ["@", "#", "r", "g", "a", "m", "W", "$", "!", "?", "+", ">", "*", "^", ","],
    "snake": ["@", "o", "R", "r", "*", "#", "+"],
    "sokoban": ["@", "+", "$", "*", ".", "#"],
    "space-shooter": [">", "<", "=", "L", "M", "B", "H", "*", "^", "C", "F", "T", "S", "|"],
    "maze-arcade": ["@", "#", "R", "O", "G", "E", "D", "k", "Q", "o"],
    "bomber": ["P", "R", "o", "*", "+", "#", "b", "r"],
    "centipede": ["@", "O", "Q", "o", "M", "m", ",", "P", "p", ";", "F", "S", "Z", "|"],
    "tower-defense": ["+", "^", "1", "2", "3", "e", ">", ":"],
    "platformer-runner": ["@", "_", "&", "*", "+", "#", "="],
    "tetromino": ["@", "#", "R", "G", "B", "Y"],
    "artillery-tank": ["P", "C", "A", "v", "^", "+", "@", "T"],
    "submarine-sonar": ["~", "+", "S", "1", "2", "D", "*", "!", "H", "W", "C", ".", "^", "?"],
    "lander": ["@", "V", "!", "X", "_", "=", "^", "#", ".", "H"],
    "minesweeper-logic": ["#", "F", "?", "*", "@", "x", "T", "A", "L"],
    "horde-brawler": ["@", "b", "z", "B", "r", "c", "w", "*", "+", "$", "H"],
    "sim-sandbox": [">", "<", "}", "*", "T", "o", "a", "A", "N", "E", "C", "F", "│", "┃"],
    "generic-cli": ["@", "#", "*", "$", "+", "!", ">", "<", "^", "v", "~", "?", "O", "X", "k", "D", "E", "H", "T"],
  };

  for (const [type, tokens] of Object.entries(sampleTokensByType)) {
    for (const tok of tokens) {
      const sp = resolveCliSprite(type, tok);
      assert.ok(sp, `Expected sprite for (${type}, ${JSON.stringify(tok)})`);
      assert.ok(Object.hasOwn(CLI_SPRITE_LIBRARY, sp.name));
      assert.ok(Array.isArray(sp.matrix) && sp.matrix.length >= 8);
    }
  }

  // Blank space and unmapped tokens return null; preserveDigits hides numeric digits
  assert.equal(resolveCliSprite("roguelike", " "), null);
  assert.equal(resolveCliSprite("roguelike", ""), null);
  assert.equal(resolveCliSprite("minesweeper-logic", "3", { preserveDigits: true }), null);
  assert.equal(resolveCliSprite("roguelike", "§"), null);

  // Theme tinting produces distinct palettes without mutating CLI_SPRITE_LIBRARY or producing #132245
  const baseBefore = { ...CLI_SPRITE_LIBRARY.helicopter.palette };
  const dusk = resolveCliSprite("lander", "H", { theme: { sky: "#141436", floor: "#302557", rim: "#ba9aff", light: "#84f5ff" } });
  const ember = resolveCliSprite("lander", "H", { theme: { sky: "#33132e", floor: "#692b43", rim: "#ff9765", light: "#ffdf78" } });
  assert.deepEqual(CLI_SPRITE_LIBRARY.helicopter.palette, baseBefore);
  assert.notDeepEqual(dusk.palette, ember.palette);
  for (const pal of [dusk.palette, ember.palette]) {
    for (const col of Object.values(pal)) {
      assert.notEqual(col.toLowerCase(), "#132245");
    }
  }
});

test("oracle (PBT): drawPixelSprite obeys strict bounds, determinism, RLE efficiency, roundRect fallback, and edge safety across 320 trials", () => {
  const rng = makeSeededRng(0x20261225);
  const spriteNames = Object.keys(CLI_SPRITE_LIBRARY);

  for (let i = 0; i < 320; i++) {
    const name = spriteNames[Math.floor(rng() * spriteNames.length)];
    const sprite = { name, ...CLI_SPRITE_LIBRARY[name] };
    const x = Math.round((rng() * 400 - 20) * 10) / 10;
    const y = Math.round((rng() * 240 - 10) * 10) / 10;
    const w = 1 + rng() * 64;
    const h = 1 + rng() * 64;
    const pad = rng() < 0.35 ? rng() * 8 : 0;
    const tint = rng() < 0.25 ? "#84f5ff" : undefined;
    const opts = { pad, tint };

    // 1. fillRect context + determinism check
    const runFill = () => {
      const calls = [];
      let col = "";
      const ctx = {
        set fillStyle(v) { col = v; },
        fillRect(px, py, pw, ph) { calls.push([px, py, pw, ph, col]); },
      };
      const ok = drawPixelSprite(ctx, sprite, x, y, w, h, opts);
      return { ok, calls };
    };
    const a = runFill();
    const b = runFill();
    assert.equal(a.ok, true, `${name} should draw pixels`);
    assert.deepEqual(a.calls, b.calls, "drawPixelSprite must be deterministic");

    // Count total filled pixels in matrix to verify RLE merging never exceeds pixel count
    let totalPixels = 0;
    for (const row of sprite.matrix) {
      for (const ch of row) if (ch !== "." && ch !== " ") totalPixels++;
    }
    assert.ok(a.calls.length <= totalPixels, `RLE count ${a.calls.length} <= ${totalPixels} for ${name}`);

    for (const [px, py, pw, ph, col] of a.calls) {
      assert.ok(Number.isFinite(px) && Number.isFinite(py) && Number.isFinite(pw) && Number.isFinite(ph));
      assert.ok(pw > 0 && ph > 0, `Positive dims required for ${name}`);
      assert.ok(px >= x - 1e-9 && py >= y - 1e-9, `Left/top in bounds for ${name}`);
      assert.ok(px + pw <= x + w + 1e-9 && py + ph <= y + h + 1e-9, `Right/bottom in bounds for ${name}`);
      assert.notEqual(String(col).toLowerCase(), "#132245");
    }

    // 2. roundRect-only write-only fillStyle context (playhouse-art.test.mjs recorder contract)
    const rec = makeRoundRectOnlyRecorder();
    const okRound = drawPixelSprite(rec.c, sprite, x, y, w, h, opts);
    assert.equal(okRound, true);
    rec.balanced();
    const rrOps = rec.ops.filter(o => o.op === "roundRect");
    assert.equal(rrOps.length, a.calls.length, "roundRect fallback emits exact same RLE runs");
    for (const op of rrOps) {
      assert.equal(op.r, 0);
      assert.ok(op.w > 0 && op.h > 0);
      assert.ok(op.x >= x - 1e-9 && op.y >= y - 1e-9);
      assert.ok(op.x + op.w <= x + w + 1e-9 && op.y + op.h <= y + h + 1e-9);
      assert.notEqual(String(op.color).toLowerCase(), "#132245");
    }
  }

  // Edge / invalid inputs return false cleanly without throwing
  const dummy = { set fillStyle(_) {}, fillRect() {} };
  const sample = CLI_SPRITE_LIBRARY.rogue_hero;
  assert.equal(drawPixelSprite(null, sample, 0, 0, 16, 16), false);
  assert.equal(drawPixelSprite({}, sample, 0, 0, 16, 16), false);
  assert.equal(drawPixelSprite(dummy, null, 0, 0, 16, 16), false);
  assert.equal(drawPixelSprite(dummy, { matrix: [], palette: {} }, 0, 0, 16, 16), false);
  assert.equal(drawPixelSprite(dummy, sample, 0, 0, 0, 16), false);
  assert.equal(drawPixelSprite(dummy, sample, 0, 0, 16, -4), false);
  assert.equal(drawPixelSprite(dummy, sample, NaN, 0, 16, 16), false);
  assert.equal(drawPixelSprite(dummy, sample, 0, Infinity, 16, 16), false);
});

test("oracle: createGridCanvas(id, null) extracts and renders crisp sprites with zero #132245 for all 8 pure CLI games", () => {
  const frames = {
    "rogue-fov-dungeon": [
      "ROGUE FOV  F1/5  Normal  DEPTH 1  HP 20/20  ATK 5  DEF 2",
      "LVL 1  XP 0/40  GOLD 0  POT 1  SCR 1  KILLS 0  FOES 4  SCORE 0  HINT 8/8  T0",
      "                        ",
      "   #######              ",
      "   #..@..#              ",
      "   #.$..r#              ",
      "   ###.###              ",
      "     #,#                ",
      "     #.###              ",
      "     #g.>#              ",
      "     #aW!#              ",
      "     #####              ",
      "                        ",
      "                        ",
      "                        ",
      "                        ",
      "Welcome to the dungeon.",
    ].join("\n"),

    "snake-arena": [
      "SNAKE ARENA  R1  tick 0  Match 0-0 (first to 3)  TOTAL 0",
      "GOAL: first to 5 pellets wins the round.",
      "|. . . . . . . .|",
      "|. @ o . . . . .|",
      "|. . . . * . . .|",
      "|. . . . . . . .|",
      "|. . . . . . . .|",
      "|. . . . . . . .|",
      "|. . . . . r R .|",
      "|. . . . . . . .|",
      "Pellets You 0/5  Rival 0/5",
    ].join("\n"),

    "sokoban": [
      "SOKOBAN episode 1/7 Loading Dock seed=0",
      "  #####",
      "###   #",
      "#.@$  #",
      "### $.#",
      "#.##* #",
      "# # + #",
      "#######",
      "Moves 0 (par 33)",
    ].join("\n"),

    "cart-runner": JSON.stringify({
      kind: "screen",
      version: 1,
      width: 20,
      height: 20,
      rows: [
        "CART 0 C0 S1        ",
        "HI 0 NO BST         ",
        "Controls:W/S/P/?/R  ",
        ...Array(13).fill("                    "),
        "              #     ",
        "   @     *    #     ",
        "====================",
        "[JUMP][SLIDE][RESET]",
      ],
    }),

    "defender-scroll": [
      "DEFENDER SCROLL  W1/5  SCORE 0  LIVES 3  HUM 6  BOMB 3  HYP READY",
      "[........----@----H---L--........]",
      "|                                |",
      "|       L                        |",
      "|                >  =       B    |",
      "|             M          *       |",
      "|                                |",
      "|                                |",
      "|                                |",
      "|   ^       ^            ^       |",
      "|  ^^^   H ^^^    H     ^^^      |",
      "|^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^|",
      "Wave 1 begins.",
    ].join("\n"),

    "lunar-lander": [
      "LUNAR LANDER  Stage 1/3  SCORE 0",
      "Altitude 90 m above ground   Vertical speed -2 m/s",
      "Drift 0 m   Lateral speed 0 m/s   Tilt 0",
      "Fuel 85   Main engine ON",
      "[^^^^^^^^^^^___V___^^^===^^^^^]",
      "Flying",
    ].join("\n"),

    "sonar-hunt": [
      "SONAR HUNT [SOLO]  SEED 0  DIFF 2  SCORE 0",
      "GOAL: Sink the hidden sub.",
      "   A B C D E F G H I J K L",
      " 1 ~ ~ ^ ~ ~ ~ ~ ~ ~ ~ ~ ~",
      " 2 ~ ~ ~ ~ ~ ~ ~ ~ ^ ~ ~ ~",
      " 3 ~ ~ ~ ~ ~ ~ ~ ~ ~ ~ ~ ~",
      " 4 ~ ~ ~ ~ ~ ~ + ~ ~ ~ ~ ~",
      " 5 ~ ^ ~ ~ ~ ~ ~ ~ ~ ~ ~ ~",
      " 6 ~ ~ ~ ~ ~ H ~ ~ ~ ~ ~ ~",
      " 7 ~ ~ ~ ~ ~ ! ~ ~ ~ ~ ~ ~",
      " 8 ~ ~ ~ ~ ~ ~ ~ ~ ~ ^ ~ ~",
      " 9 ~ ~ ~ ~ ~ ~ ~ ~ ~ ~ ~ ~",
      "10 ~ ~ ~ ~ ~ ~ ~ ~ ~ ~ ~ ~",
      "Ready.",
    ].join("\n"),

    "tempest-tunnel": [
      "TEMPEST TUNNEL  W1/5 (CIRCLE)  SCORE 0  LIVES 3  ZAP READY",
      "   0 1 2 3 4 5 6 7 8 9 0 1",
      "0: . . F . . . . . . . . .",
      "1: . . . . . . . . . . . .",
      "2: . . . . . T . . . . . .",
      "3: . . . . . . . . S . . .",
      "4: . . . . . . . . : . . .",
      "5: . . . | . . . . . . . .",
      "6: . . . . . . . . . . . .",
      "7: . . . . . . . . . . . .",
      "R: = = = C = = = = = = = =",
      "Web 1 begins.",
    ].join("\n"),
  };

  for (const [id, payload] of Object.entries(frames)) {
    withFakeDom(env => {
      const pre = env.makeNode("pre");
      const draw = createGridCanvas(id, null);
      assert.ok(typeof draw === "function", `${id} must create a grid canvas`);
      const ok = draw(pre, payload, null, true);
      assert.equal(ok, true, `${id} must render cleanly with records === null`);
      const canvas = pre.querySelector("canvas");
      assert.ok(canvas && canvas.width > 0 && canvas.height > 0, `${id} canvas has positive dims`);
      assert.ok(!env.fills.map(f => f.toLowerCase()).includes("#132245"), `${id} must never fill #132245`);
      const fillRectCount = env.rects.filter(r => r.op === "fillRect").length;
      assert.ok(fillRectCount > 15, `${id} should draw pixel sprites (got ${fillRectCount} fillRects)`);

      if (id === "cart-runner") {
        const titleEl = pre.querySelector(".midway-title");
        assert.ok(titleEl && titleEl.textContent.startsWith("CART 0 C0 S1"), "cart-runner must unwrap JSON before .midway-title");
        assert.equal(titleEl.textContent.includes('"kind"'), false, "cart-runner must never leak raw JSON");
      }
    });
  }

  // Verify exact extracted dimensions for the newly fixed games
  assert.equal(extractGameGrid("defender-scroll", frames["defender-scroll"], null).rows[0].length, 32);
  assert.equal(extractGameGrid("defender-scroll", frames["defender-scroll"], null).rows.length, 10);
  const sonar = extractGameGrid("sonar-hunt", frames["sonar-hunt"], null);
  assert.equal(sonar.rows.length, 10);
  assert.equal(sonar.rows[0].length, 12);
  assert.deepEqual(sonar.cursor, [6, 3]);
  const tempest = extractGameGrid("tempest-tunnel", frames["tempest-tunnel"], null);
  assert.equal(tempest.rows.length, 9);
  assert.equal(tempest.rows[0].length, 12);
  const lander = extractGameGrid("lunar-lander", frames["lunar-lander"], null);
  assert.equal(lander.rows.length, 10);
  assert.equal(lander.rows[0].length, 29);
  assert.ok(lander.rows.flat().includes("@") && lander.rows.flat().includes("!"), "lander synthesizes craft + flame");
  const rogue = extractGameGrid("rogue-fov-dungeon", frames["rogue-fov-dungeon"], null);
  assert.equal(rogue.rows.length, 14);
  assert.equal(rogue.rows[0].length, 24);

  // cart-runner plain text and malformed JSON safety
  const plainCart = [
    "CART 10 C2 S1",
    "                    ",
    "   _     +    #     ",
    "====================",
  ].join("\n");
  assert.ok(extractGameGrid("cart-runner", plainCart, null), "cart-runner plain text works");
  assert.doesNotThrow(() => unwrapScreenText("{malformed json"));
  withFakeDom(env => {
    const pre = env.makeNode("pre");
    const draw = createGridCanvas("cart-runner", null);
    assert.equal(draw(pre, "{malformed json", null, true), false);
  });

  // tilePalette schema remains 100% preserved
  assert.equal(tilePalette(".", "sokoban").goal, true);
  assert.equal(tilePalette("*", "sokoban").crate, true);
  assert.equal(tilePalette(" ", "sokoban").empty, true);
});

test("oracle: playhouse defaultBoard() renders distinct themed pixel sprites across dusk/mint/ember and preserves numeric puzzle digits", () => {
  const sampleBoards = {
    "bomber-arena": [
      "BOMBER ARENA  SCORE 0",
      "###########",
      "#P.+...+.R#",
      "#.#+o#.#.#",
      "#..b.*.r..#",
      "###########",
    ],
    "centipede-trail": [
      "CENTIPEDE TRAIL  WAVE 1",
      "....Qoo........",
      "..M....m..P....",
      "......S....F...",
      "...Z.....|.....",
      ".........@.....",
    ],
    "tower-defense-grid": [
      "TOWER DEFENSE  W1",
      ">::::1::::>",
      "...^...2...",
      "....e..3..+",
      "...........",
    ],
    "pipe-puzzle": [
      "PIPE PUZZLE  L1",
      "[┏] ━  ┓ ",
      " ┃ (┼) │ ",
      " ┗  ─  ┘ ",
    ],
    "tents-and-trees": [
      "TENTS AND TREES",
      "[T] .  A ",
      " .  T  - ",
      " A  .  ! ",
    ],
  };

  for (const [id, lines] of Object.entries(sampleBoards)) {
    const themeColorSets = new Set();
    for (const tiles of ["dusk", "mint", "ember"]) {
      const rec = makeRoundRectOnlyRecorder();
      const range = drawPlayhouse(rec.c, id, lines, { tiles });
      assert.ok(Array.isArray(range) && range.length === 2, `${id} (${tiles}) must render defaultBoard`);
      rec.balanced();
      assert.ok(!rec.colors.has("#132245"), `${id} (${tiles}) must never use #132245`);
      const spriteRuns = rec.ops.filter(o => o.op === "roundRect" && o.r === 0);
      assert.ok(spriteRuns.length > 0, `${id} (${tiles}) must draw pixel sprites via roundRect fallback`);
      themeColorSets.add([...rec.colors].sort().join(","));
    }
    assert.equal(themeColorSets.size, 3, `${id} must maintain distinct dusk/mint/ember palettes`);
  }

  // Numeric puzzles must preserve crisp readable digits
  const binairoLines = [
    "BINAIRO",
    "[0](1) .  . ",
    " .  . (0) 1 ",
    " 1  .  . (0)",
    " . (0) 1  . ",
  ];
  const binRec = makeRoundRectOnlyRecorder();
  assert.deepEqual(drawPlayhouse(binRec.c, "binairo", binairoLines, { tiles: "dusk" }), [1, 4]);
  binRec.balanced();
  assert.ok(binRec.labels.includes("0") && binRec.labels.includes("1"), "binairo digits preserved");

  const minesLines = [
    "MINESWEEPER",
    "># 1 2 F . *",
    " # 3 . 1 F #",
    " . . 1 2 # #",
  ];
  const mineRec = makeRoundRectOnlyRecorder();
  assert.deepEqual(drawPlayhouse(mineRec.c, "minesweeper", minesLines, { tiles: "mint" }), [1, 3]);
  mineRec.balanced();
  assert.ok(mineRec.labels.includes("1") && mineRec.labels.includes("2") && mineRec.labels.includes("3"), "minesweeper digits preserved");
});

test("oracle: touch/view.mjs drawTiles renders pixel sprites for entity games, preserves pure-fill boards, and falls back for unmapped icons", () => {
  // 1. Entity arcade game (horde-survival) replaces emoji with pixel sprites
  withFakeDom(env => {
    const surface = env.makeNode("div");
    const touch = createTouch("horde-survival", { send: () => {} });
    assert.ok(touch);
    const drawn = touch.paint(surface, {
      board: [
        "#######",
        "#..@..#",
        "#.b.z.#",
        "#.B.*.#",
        "#######",
      ],
      beat: 12, level: 1, kills: 3, hp: 10, max_hp: 10, xp: 5,
      wand: 1, whip: 0, garlic: 0, magnet: 0, offer: [], phase: "in_progress",
    }, "");
    assert.equal(drawn, true);
    assert.equal(env.texts.length, 0, "horde-survival entity emojis should be replaced by pixel sprites");
    assert.ok(env.rects.filter(r => r.op === "fillRect").length > 30, "horde-survival should draw pixel sprites");
  });

  // 2. Tetromino-well draws beveled pixel blocks for @ and #
  withFakeDom(env => {
    const surface = env.makeNode("div");
    const touch = createTouch("tetromino-well", { send: () => {} });
    assert.ok(touch);
    const text = [
      " 0|..........|",
      " 1|....@@....|",
      " 2|....@@....|",
      " 3|....::....|",
      " 4|####..####|",
    ].join("\n");
    const drawn = touch.paint(surface, {
      score: 100, lines: 1, level: 1, topped_out: false,
      current_piece: "O", next_three: ["I", "T", "L"], phase: "in_progress",
    }, text);
    assert.equal(drawn, true);
    assert.ok(env.rects.filter(r => r.op === "fillRect").length > 40, "tetromino-well draws beveled sprites for @ and #");
  });

  // 3. Pure-fill polygon board (tangram) keeps flat fills with zero sprite corruption
  withFakeDom(env => {
    const surface = env.makeNode("div");
    const touch = createTouch("tangram", { send: () => {} });
    assert.ok(touch);
    const row = ".".repeat(10) + "LLLL" + "M".repeat(4) + " ".repeat(62);
    const drawn = touch.paint(surface, {
      view_board: [row, row, row, row].join("\n"),
      solved: false, inside: 2, message: "Move pieces into outline",
    }, "");
    assert.equal(drawn, true);
    // Only 1 bg clear + flat piece cells (18 cells * 4 rows = 72), never 8x8 sprite sub-rects per pixel
    const fillRectCount = env.rects.filter(r => r.op === "fillRect").length;
    assert.ok(fillRectCount <= 1 + 80 * 4, `tangram must preserve pure-fill pixels (got ${fillRectCount})`);
    assert.equal(env.texts.length, 0);
  });

  // 4. Unmapped glyph falls back safely to icon fillText without throwing
  withFakeDom(env => {
    const surface = env.makeNode("div");
    const touch = createTouch("horde-survival", { send: () => {} });
    assert.ok(touch);
    const drawn = touch.paint(surface, {
      board: [
        "#####",
        "#@§.#",
        "#####",
      ],
      beat: 1, level: 1, kills: 0, hp: 10, max_hp: 10, xp: 0,
      wand: 1, whip: 0, garlic: 0, magnet: 0, offer: [], phase: "in_progress",
    }, "");
    assert.equal(drawn, true);
    assert.ok(env.texts.some(t => t.text === "§"), "unmapped token falls back to text icon");
  });
});

test("regression (1A): 8-digit #132245ff forbidden fill is rejected in resolveCliSprite and sanitized in drawPixelSprite", () => {
  for (const forbidden of ["#132245", "#132245ff", "#132245FF", "#13224580"]) {
    const sp = resolveCliSprite("roguelike", "@", { theme: { floor: forbidden } });
    assert.ok(sp);
    assert.equal(sp.bg, undefined, `theme.floor=${forbidden} must not leak into sprite.bg`);

    const fills = [];
    const ctx = {
      set fillStyle(v) { fills.push(v); },
      fillRect() {},
    };
    const drew = drawPixelSprite(ctx, { matrix: ["AA", "AA"], palette: { A: forbidden } }, 0, 0, 16, 16);
    assert.equal(drew, true);
    assert.ok(fills.length > 0);
    for (const fill of fills) {
      assert.ok(!fill.toLowerCase().startsWith("#132245"), `forbidden fill leaked: ${fill}`);
    }
    const expected = "#142346" + forbidden.slice(7);
    assert.equal(fills[0], expected, `alpha suffix preserved for ${forbidden}`);
  }
});

test("regression (1B & 2A): copper-current Y, boids-flock |/-, and orb-merge v resolve cleanly without cross-game leaks", () => {
  // copper-current Y -> dedicated track_fork sprite (not frog)
  const fork = resolveCliSprite("platformer-runner", "Y", { id: "copper-current" });
  assert.ok(fork);
  assert.equal(fork.name, "track_fork");
  assert.ok(Object.isFrozen(CLI_SPRITE_LIBRARY.track_fork));
  assert.ok(Object.isFrozen(CLI_SPRITE_LIBRARY.track_fork.matrix));
  assert.ok(Object.isFrozen(CLI_SPRITE_LIBRARY.track_fork.palette));

  // boids-flock | and - -> dedicated bird_v / bird_h sprites (not traffic signals)
  const bv = resolveCliSprite("sim-sandbox", "|", { id: "boids-flock" });
  const bh = resolveCliSprite("sim-sandbox", "-", { id: "boids-flock" });
  assert.ok(bv && bh);
  assert.equal(bv.name, "bird_v");
  assert.equal(bh.name, "bird_h");
  assert.notEqual(bv.matrix.join("|"), bh.matrix.join("|"));

  // orb-merge v -> null override short-circuits TYPE_TOKEN_MAP and generic-cli
  assert.equal(resolveCliSprite("sim-sandbox", "v", { id: "orb-merge" }), null);
  assert.equal(resolveCliSprite("sim-sandbox", "v", { id: "orb-merge", preserveDigits: true }), null);

  // touch/view.mjs orb-merge renders yellow indicator (▼ at wide width, arc dot at narrow width) and zero car_down rects
  withFakeDom(env => {
    const surface = env.makeNode("div");
    const touch = createTouch("orb-merge", { send: () => {} });
    assert.ok(touch);
    const topLine = "|" + " ".repeat(19) + "v" + " ".repeat(20) + "|";
    const emptyLine = "|" + ".".repeat(40) + "|";
    const orbLine = "|" + ".".repeat(16) + "11223344" + ".".repeat(16) + "|";
    const text = [
      "ORB MERGE  Target: T5 Jade",
      topLine,
      emptyLine,
      orbLine,
      orbLine,
    ].join("\n");
    const rec = { score: 40, phase: "playing", over: false, target_tier: 5, next: [1, 2] };
    assert.equal(touch.paint(surface, rec, text), true);
    // At narrow clientWidth=360 (w=9), v draws its #ffd86b indicator without car_down (#fb7185)
    assert.ok(env.fills.includes("#ffd86b"), "orb-merge v must paint yellow #ffd86b drop indicator");
    assert.ok(!env.fills.includes("#fb7185"), "orb-merge v must never draw red car_down sprite");
    // At wide clientWidth=480 (w=12 >= 11), v draws fillText('▼') directly
    const origCreate = env.document.createElement;
    env.document.createElement = tag => {
      const node = origCreate(tag);
      if (tag === "canvas") node.clientWidth = 480;
      return node;
    };
    env.fills.length = 0;
    env.rects.length = 0;
    env.texts.length = 0;
    const wideSurface = env.makeNode("div");
    const wideTouch = createTouch("orb-merge", { send: () => {} });
    assert.equal(wideTouch.paint(wideSurface, rec, text), true);
    assert.ok(env.texts.some(t => t.text === "▼"), "orb-merge v must render its ▼ drop arrow icon at wide width");
    assert.ok(!env.fills.includes("#fb7185"), "orb-merge v must never draw red car_down sprite at wide width");
    const nonBgFills = env.rects.filter(r => r.op === "fillRect");
    assert.ok(nonBgFills.length <= 1 + 40 * 4, `orb-merge pure-fill board must not draw sprite sub-rects (got ${nonBgFills.length})`);
  });
});

test("regression (3A & 3B): extractGameGrid handles ragged/narrow-top Sokoban (records=null) and trimmed turn-0 rogue-fov-dungeon with ram", () => {
  // 3A-1: Real Sokoban Episode 5 ("Back Room"), trimmed, records === null
  const sokobanEp5 = [
    "SOKOBAN episode 5/7 Back Room seed=0",
    "  #####",
    "###   #",
    "# . $ ##",
    "# #@ . #",
    "# $  $ #",
    "##.  ###",
    " #####",
    "Moves 0 - pushes 0",
  ].join("\n");
  const gEp5 = extractGameGrid("sokoban", sokobanEp5, null);
  assert.ok(gEp5, "trimmed Sokoban Ep5 must extract");
  assert.equal(gEp5.rows.length, 7);
  assert.equal(gEp5.rows[0].length, 8);
  assert.equal(gEp5.startLine, 1);
  assert.equal(gEp5.endLine, 7);

  // 3A-2: Uniformly padded narrow-top Sokoban, records === null
  const sokobanNarrowTop = [
    "SOKOBAN episode 1/7 Narrow Top seed=0",
    "  ####    ",
    "  #..#    ",
    "###$$#####",
    "#@  $  . #",
    "##########",
    "Moves 0 - pushes 0",
  ].join("\n");
  const gNarrow = extractGameGrid("sokoban", sokobanNarrowTop, null);
  assert.ok(gNarrow, "narrow-top Sokoban must extract all 5 rows");
  assert.equal(gNarrow.rows.length, 5);
  assert.equal(gNarrow.rows[0].length, 10);

  // 3B: Trimmed sparse turn-0 rogue-fov-dungeon containing 3-letter 'ram'
  const rogueTurn0 = [
    "ROGUE FOV  F1/5  Normal  DEPTH 1  HP 20/20  ATK 5  DEF 2",
    "LVL 1  XP 0/40  GOLD 0  POT 1  SCR 1  KILLS 0  FOES 6  SCORE 0  HINT 3/3  T0",
    "",
    "",
    "   #######",
    "   #..@..#",
    "   #..ram#",
    "   #.$!?>#",
    "   #######",
    "",
    "Entered Floor 1.",
  ].join("\n");
  const gRogue = extractGameGrid("rogue-fov-dungeon", rogueTurn0, null);
  assert.ok(gRogue, "trimmed turn-0 rogue-fov-dungeon with ram must extract");
  assert.equal(gRogue.rows.length, 5);
  assert.equal(gRogue.rows[0].length, 10);
  assert.equal(gRogue.rows[2].join(""), "   #..ram#");

  // Prose still rejected for both
  const prose = "Tempo: 120 BPM\nStatus: ready\nScore: 100\nLevel: 1";
  assert.equal(extractGameGrid("sokoban", prose, null), null);
  assert.equal(extractGameGrid("rogue-fov-dungeon", prose, null), null);
});

test("regression (4A–4H): playhouse defaultBoard() parses real Game.roc views cleanly across all 8 fixed formats", () => {
  // 4A: shikaku dot-only row not shadowed by isBinairoRow
  {
    const rec = makeRoundRectOnlyRecorder();
    const lines = [
      "SHIKAKU  Easy  0 pts",
      "[2] .  .  4 ",
      " .  .  .  . ",
      " 3  .  .  . ",
      " .  .  2  . ",
      "Covered 0 of 16",
    ];
    assert.deepEqual(drawPlayhouse(rec.c, "shikaku", lines, { tiles: "dusk" }), [1, 4]);
    rec.balanced();
    assert.ok(rec.labels.includes("2") && rec.labels.includes("4") && rec.labels.includes("3"));
  }

  // 4B: real pipe-puzzle 5-row and 4-row boards with leading/trailing > margins
  {
    const rec5 = makeRoundRectOnlyRecorder();
    const lines5 = [
      "PIPE PUZZLE  Normal",
      ">[┏] ━  ┐  │  └  ",
      "  ┃ (┼) │  ─  ┘  ",
      "  │  └  ┐  ─  │  ",
      "  ┗  ─  ┘  │  ─ >",
      "  ─  │  ┌  ┐  ┘  ",
      "GOAL: join source row 1 to drain row 4",
    ];
    assert.deepEqual(drawPlayhouse(rec5.c, "pipe-puzzle", lines5, { tiles: "dusk" }), [1, 5]);
    rec5.balanced();
    assert.ok(!rec5.labels.some(l => l.includes("[") || l.includes("]") || l.includes("(")));
    assert.ok(rec5.ops.some(o => o.op === "roundRect" && o.r === 0));

    const rec4 = makeRoundRectOnlyRecorder();
    const lines4 = [
      "PIPE PUZZLE  Normal",
      ">[│] ─ (└) ┌  ",
      "  ┐  ┘  ┼  ┃  ",
      "  ━  ┗  ┏  ┓  ",
      "  ┛  ╋  │  ─ >",
      "GOAL: join source row 1 to drain row 4",
    ];
    assert.deepEqual(drawPlayhouse(rec4.c, "pipe-puzzle", lines4, { tiles: "mint" }), [1, 4]);
    rec4.balanced();
    assert.ok(!rec4.labels.some(l => l.includes("[") || l.includes("]") || l.includes("(")));
  }

  // 4C: lantern-logic & window-tax with over-flagged rows (" !") & column-clue footer excluded
  {
    const recL = makeRoundRectOnlyRecorder();
    const lanternLines = [
      "LANTERN LOGIC  Normal  0 pts",
      "GOAL: light every switch",
      " .  L (2) .  .   2",
      "[.](1! .  .  -   1 !",
      " .  .  .  L  .   1",
      " L  . (1) .  .   2",
      " .  .  .  .  .   0",
      " 1  1  0  1  0 ",
      "    !          ",
      "Too many lanterns where ! shows.",
    ];
    assert.deepEqual(drawPlayhouse(recL.c, "lantern-logic", lanternLines, { tiles: "dusk" }), [2, 6]);
    recL.balanced();
    assert.ok(recL.labels.includes("1 !"), "over-flagged row clue preserved in waitNotes");
    assert.ok(recL.labels.includes("2"), "normal row clue preserved in waitNotes");

    const recW = makeRoundRectOnlyRecorder();
    const windowLines = [
      "WINDOW TAX  Normal",
      " .  # (3) .   2",
      "[.](2! .  -   1 !",
      " #  .  .  .   1",
      " .  . (1) .   0",
      " 1  1  1  0 ",
    ];
    assert.deepEqual(drawPlayhouse(recW.c, "window-tax", windowLines, { tiles: "ember" }), [1, 4]);
    recW.balanced();
    assert.ok(recW.labels.includes("1 !"));

    // Anchored isBracketRow must not match arbitrary non-board lines beginning with " X "
    const badLines = [
      "LANTERN LOGIC",
      " X  this is prose not a board",
      " Y  also prose not a board",
      " Z  still prose not a board",
    ];
    assert.equal(drawPlayhouse(makeRoundRectOnlyRecorder().c, "lantern-logic", badLines, { tiles: "dusk" }), null);
  }

  // 4D: real tower-defense-grid, river-crossing, and reef-rush with ':' rows
  {
    const tdLines = [
      "TOWER DEFENSE  Normal  Wave 1",
      "...........",
      "^....+.....",
      "...........",
      ">:::::::::>",
      "...........",
      "....^..^...",
      "..^........",
      "GOAL: hold all 6 waves",
    ];
    const recTd = makeRoundRectOnlyRecorder();
    assert.deepEqual(drawPlayhouse(recTd.c, "tower-defense-grid", tdLines, { tiles: "dusk" }), [1, 7]);
    recTd.balanced();

    const rcLines = [
      "RIVER CROSSING  Normal",
      "#_###!###_#",
      "=~~===~~~==",
      "~~~~oo~~ooo",
      "====~~~==~~",
      ":::::::::::",
      "..C....CC..",
      "...C...CC..",
      "...C....C..",
      ":::::Y:::::",
      "Goal: fill all 3",
    ];
    const recRc = makeRoundRectOnlyRecorder();
    assert.deepEqual(drawPlayhouse(recRc.c, "river-crossing", rcLines, { tiles: "mint" }), [1, 9]);
    recRc.balanced();

    const reefLines = [
      "REEF RUSH  Normal",
      "....:..*...",
      "..#.:...+..",
      "....:......",
      "..*.:..#...",
      "Goal: collect kelp",
    ];
    const recReef = makeRoundRectOnlyRecorder();
    assert.deepEqual(drawPlayhouse(recReef.c, "reef-rush", reefLines, { tiles: "ember" }), [1, 4]);
    recReef.balanced();
    assert.ok(recReef.ops.some(o => o.op === "roundRect" && o.r === 0));
  }

  // 4E & 4F: real centipede-trail compact letter runs & inline vertical laser '|'
  {
    const centipedeLines = [
      "CENTIPEDE TRAIL  Wave 1",
      "oooooooooO.....",
      "....M..........",
      "........M......",
      "..M............",
      "........ooM.ooo",
      "....M.MM.O..Ooo",
      ".......|.......",
      ".......@.......",
      "Lives 3  Score 0",
    ];
    const recC = makeRoundRectOnlyRecorder();
    assert.deepEqual(drawPlayhouse(recC.c, "centipede-trail", centipedeLines, { tiles: "dusk" }), [1, 8]);
    recC.balanced();
    assert.ok(!recC.labels.includes(".."), "inline '|' laser row must NOT be split into '..' text labels");
    assert.ok(recC.ops.some(o => o.op === "roundRect" && o.r === 0));
  }

  // 4G: real orbit-arcade with "Ring N (P/beat) " prefix
  {
    const orbitLines = [
      "GRAVITY GUNNER  Normal  0 pts",
      "Ring 3 (1/beat) ....o.....*.......",
      "Ring 2 (2/beat) A.....o.........*.",
      "Ring 1 (3/beat) ..o........*......",
      "Satellites 6  Hull 3  Fuel 5",
    ];
    const recO = makeRoundRectOnlyRecorder();
    assert.deepEqual(drawPlayhouse(recO.c, "orbit-arcade", orbitLines, { tiles: "dusk" }), [1, 3]);
    recO.balanced();
    assert.ok(recO.ops.some(o => o.op === "roundRect" && o.r === 0));
  }

  // 4H: real wildfire-spread & epidemic-grid 2-char cursor-prefixed pair rows
  {
    const wildfireLines = [
      "WILDFIRE SPREAD  Normal",
      ">T T \" , o * =",
      " T , \" o . * =",
      " , o T \" = . T",
      "Wind light, blowing north",
    ];
    const recWf = makeRoundRectOnlyRecorder();
    assert.deepEqual(drawPlayhouse(recWf.c, "wildfire-spread", wildfireLines, { tiles: "dusk" }), [1, 3]);
    recWf.balanced();
    assert.ok(!recWf.labels.includes(">T"), "wildfire cursor cell >T must render as sprite, not '>T' text");
    assert.ok(recWf.ops.some(o => o.op === "roundRect" && o.r === 0));

    const epidemicLines = [
      "EPIDEMIC GRID  Normal",
      ">o o * . o o",
      " o * o o . o",
      " . o o * o o",
      "Untouched 12 of 18",
    ];
    const recEp = makeRoundRectOnlyRecorder();
    assert.deepEqual(drawPlayhouse(recEp.c, "epidemic-grid", epidemicLines, { tiles: "mint" }), [1, 3]);
    recEp.balanced();
    assert.ok(!recEp.labels.includes(">o"), "epidemic cursor cell >o must render as sprite, not '>o' text");
    assert.ok(recEp.ops.some(o => o.op === "roundRect" && o.r === 0));
  }
});

test("oracle: cli-sprites handles null-prototype/Symbol inputs, case-insensitive epidemic-grid '.', and overflowing draw coords", () => {
  assert.equal(
    resolveCliGameType("unknown-slug", [Object.create(null), Symbol("r")], { genres: [Object.create(null), Symbol("g"), "roguelike"] }),
    "roguelike",
  );
  assert.equal(resolveCliSprite("roguelike", Object.create(null)), null);
  assert.equal(resolveCliSprite("roguelike", Symbol("t")), null);
  assert.equal(resolveCliSprite("sim-sandbox", ".", { id: "EPIDEMIC-GRID" })?.name, "person_recovered");
  assert.equal(resolveCliSprite("sim-sandbox", ".", { id: " epidemic-grid " })?.name, "person_recovered");
  const rec = makeRoundRectOnlyRecorder();
  assert.equal(drawPixelSprite(rec.c, CLI_SPRITE_LIBRARY.hero_knight, 1e308, 1e308, 1e308, 1e308), false);
});


