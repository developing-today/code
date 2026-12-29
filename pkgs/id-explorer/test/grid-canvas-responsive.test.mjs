import assert from "node:assert/strict";
import { test } from "node:test";
import {
  computeExteriorVoid,
  computeGridLayout,
  createGridCanvas,
  tilePalette,
} from "../player/club/grid-canvas.mjs";

function mulberry32(seed) {
  let s = seed >>> 0;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

test("PBT oracle: computeGridLayout keeps every board strictly inside its responsive frame", () => {
  // Oracle: across random grids and viewport/container dimensions (including narrow mobile
  // and soft-keyboard heights), boardW <= maxW < frameW <= 480, boardH <= maxH < frameH <= 288,
  // and cell/offsets are always finite and non-negative.
  const rng = mulberry32(0x70526);
  for (let i = 0; i < 1000; i++) {
    const cols = 3 + Math.floor(rng() * 38);
    const rows = 3 + Math.floor(rng() * 28);
    const viewportWidth = 240 + Math.floor(rng() * 1400);
    const viewportHeight = 260 + Math.floor(rng() * 900);
    const containerWidth = 180 + Math.floor(rng() * 1200);
    const layout = computeGridLayout({ cols, rows, containerWidth, viewportWidth, viewportHeight });

    assert.ok(layout.frameW >= 120 && layout.frameW <= 480, `frameW=${layout.frameW}`);
    assert.ok(layout.frameH >= 120 && layout.frameH <= 288, `frameH=${layout.frameH}`);
    assert.ok(layout.frameW <= Math.min(480, containerWidth, viewportWidth < 480 ? Math.max(120, viewportWidth - 16) : viewportWidth));
    if (viewportHeight < 520) {
      assert.ok(layout.frameH <= Math.max(120, Math.floor(viewportHeight * 0.45)));
    }
    assert.ok(layout.cell >= 1);
    assert.ok(layout.boardW <= layout.frameW, `boardW=${layout.boardW} frameW=${layout.frameW}`);
    assert.ok(layout.boardH <= layout.frameH, `boardH=${layout.boardH} frameH=${layout.frameH}`);
    assert.ok(layout.left >= 0 && layout.top >= 0);
  }
});

test("oracle: mobile soft-keyboard viewport (390x420) shrinks canvas frame cleanly without clipping", () => {
  const desktop = computeGridLayout({ cols: 11, rows: 7, containerWidth: 900, viewportWidth: 1440, viewportHeight: 900 });
  assert.equal(desktop.frameW, 480);
  assert.equal(desktop.frameH, 288);

  const mobile = computeGridLayout({ cols: 11, rows: 7, containerWidth: 360, viewportWidth: 390, viewportHeight: 844 });
  assert.equal(mobile.frameW, 360);
  assert.equal(mobile.frameH, 288);
  assert.ok(mobile.boardW <= mobile.maxW);

  const keyboard = computeGridLayout({ cols: 11, rows: 7, containerWidth: 360, viewportWidth: 390, viewportHeight: 420 });
  assert.equal(keyboard.frameW, 360);
  assert.equal(keyboard.frameH, 189);
  assert.ok(keyboard.boardW <= keyboard.maxW && keyboard.boardH <= keyboard.maxH);
});

test("oracle: empty and exterior-void cells never render blank #132245 squares", () => {
  for (const token of ["", " ", "   "]) {
    const soko = tilePalette(token, "sokoban");
    assert.equal(soko.empty, true);
    assert.equal(soko.bg, "transparent");
    const generic = tilePalette(token, "unknown-grid");
    assert.equal(generic.empty, true);
    assert.equal(generic.bg, "transparent");
  }
  assert.equal(tilePalette(".", "unknown-grid").empty, true);
  assert.equal(tilePalette("0", "2048-like").empty, true);
  assert.equal(tilePalette(".", "sokoban").goal, true);
  assert.equal(tilePalette("*", "sokoban").crate, true);
  assert.equal(tilePalette("*", "sokoban").goal, true);
  assert.equal(tilePalette("+", "sokoban").goal, true);
  assert.equal(tilePalette("+", "sokoban").glyph, "@");

  const rows = [
    [" ", " ", "#", "#", "#", "#"],
    [" ", " ", "#", " ", ".", "#"],
    ["#", "#", "#", "$", " ", "#"],
    ["#", "@", " ", " ", " ", "#"],
    ["#", "#", "#", "#", "#", "#"],
  ];
  const voidSet = computeExteriorVoid(rows);
  // Top-left 2x2 outside the wall is exterior void; interior blank tiles are NOT void.
  assert.ok(voidSet.has(0) && voidSet.has(1) && voidSet.has(6) && voidSet.has(7));
  assert.ok(!voidSet.has(9), "interior room floor must not be marked exterior void");
  assert.ok(!voidSet.has(16), "interior room floor must not be marked exterior void");
});

test("oracle: createGridCanvas renders sokoban responsively at 390x420 with zero #132245 fill blocks", () => {
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  const fills = [];
  const fakeCtx = {
    fillStyle: "",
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
    roundRect() {},
    fill() { fills.push(fakeCtx.fillStyle); },
    fillRect() { fills.push(fakeCtx.fillStyle); },
    stroke() {},
    strokeRect() {},
    fillText() {},
  };
  const makeEl = tag => ({
    tagName: tag.toUpperCase(),
    style: {},
    className: "",
    textContent: "",
    isConnected: true,
    clientWidth: 358,
    children: [],
    classList: { add() {}, remove() {}, contains: () => false },
    setAttribute() {},
    addEventListener() {},
    getBoundingClientRect: () => ({ width: 358, height: 189, left: 0, top: 0 }),
    getContext: () => fakeCtx,
    replaceChildren(...nodes) { this.children = nodes; },
  });
  globalThis.document = { createElement: makeEl };
  globalThis.window = {
    devicePixelRatio: 2,
    innerWidth: 390,
    innerHeight: 420,
    visualViewport: { width: 390, height: 420, addEventListener() {}, removeEventListener() {} },
    addEventListener() {},
    removeEventListener() {},
  };
  try {
    const draw = createGridCanvas("sokoban", () => {});
    const pre = makeEl("pre");
    pre.dataset = {};
    const sokobanText = [
      "SOKOBAN episode 1/7 Loading Dock seed=0",
      "  #####",
      "###   #",
      "#.@$  #",
      "### $.#",
      "#.##$ #",
      "# # . #",
      "#######",
      "Moves 0 - pushes 0",
    ].join("\n");
    assert.equal(draw(pre, sokobanText, null, true), true);
    const canvas = pre.children.find(el => el.tagName === "CANVAS");
    assert.ok(canvas);
    assert.equal(canvas.style.maxWidth, "min(100%, 358px)");
    assert.equal(canvas.style.maxHeight, "189px");
    assert.equal(canvas.width, 358 * 2);
    assert.equal(canvas.height, 189 * 2);
    assert.ok(!fills.includes("#132245"), "empty tiles must not paint blank #132245 blocks");
  } finally {
    globalThis.document = prevDoc;
    globalThis.window = prevWin;
  }
});

test("oracle: M2-B1 computeGridLayout expands frame without negative offsets on extreme grids", () => {
  const s200 = computeGridLayout({ cols: 200, rows: 200, containerWidth: 320, viewportWidth: 320, viewportHeight: 300 });
  assert.equal(s200.overflow, true);
  assert.equal(s200.overflowX, false);
  assert.equal(s200.overflowY, true);
  assert.ok(s200.top >= s200.headerHeight && s200.top >= Math.max(8, Math.floor(s200.padding * 0.75)));
  assert.ok(s200.left >= s200.padding);
  assert.ok(s200.left + s200.boardW <= s200.frameW);
  assert.ok(s200.top + s200.boardH <= s200.frameH);

  const s110 = computeGridLayout({ cols: 110, rows: 110, containerWidth: 304, viewportWidth: 320, viewportHeight: 300 });
  assert.equal(s110.overflow, true);
  assert.equal(s110.overflowY, true);
  assert.ok(s110.top >= 0 && s110.top + s110.boardH <= s110.frameH);

  const s400 = computeGridLayout({ cols: 400, rows: 400, containerWidth: 320, viewportWidth: 320, viewportHeight: 300 });
  assert.equal(s400.overflow, true);
  assert.equal(s400.overflowX, true);
  assert.equal(s400.overflowY, true);
  assert.ok(s400.left >= s400.padding && s400.left + s400.boardW <= s400.frameW);
  assert.ok(s400.top >= s400.headerHeight && s400.top + s400.boardH <= s400.frameH);

  const zeroPad = computeGridLayout({ cols: 200, rows: 200, containerWidth: 320, viewportWidth: 320, viewportHeight: 300, padding: 0, headerHeight: 0 });
  assert.ok(zeroPad.top >= 8 && zeroPad.top + zeroPad.boardH <= zeroPad.frameH);
  assert.ok(zeroPad.left >= 0 && zeroPad.left + zeroPad.boardW <= zeroPad.frameW);

  // PBT across extreme overflowing and non-overflowing sizes.
  const rng = mulberry32(0x31122);
  for (let i = 0; i < 500; i++) {
    const cols = 1 + Math.floor(rng() * 500);
    const rows = 1 + Math.floor(rng() * 500);
    const viewportWidth = 120 + Math.floor(rng() * 1400);
    const viewportHeight = 120 + Math.floor(rng() * 1000);
    const containerWidth = 120 + Math.floor(rng() * 1200);
    const l = computeGridLayout({ cols, rows, containerWidth, viewportWidth, viewportHeight });
    assert.ok(l.left >= 0 && l.top >= 0, `negative offset at ${cols}x${rows}: left=${l.left} top=${l.top}`);
    assert.ok(l.left + l.boardW <= l.frameW, `X clip at ${cols}x${rows}`);
    assert.ok(l.top + l.boardH <= l.frameH, `Y clip at ${cols}x${rows}`);
    assert.equal(l.overflow, l.overflowX || l.overflowY);
    assert.equal(l.overflowX, l.boardW > l.maxW);
    assert.equal(l.overflowY, l.boardH > l.maxH);
  }
});

test("oracle: M2-B4 computeExteriorVoid never floods missing cells in ragged 2D arrays", () => {
  const h = 200;
  const ragged = Array.from({ length: h }, (_, r) => Array(r % 2 === 0 ? 200 : 50).fill(" "));
  ragged[100][10] = "#";
  const maxW = 200;
  const voidSet = computeExteriorVoid(ragged);
  // Valid cells = 100 * 200 + 100 * 50 = 25000, minus 1 wall cell = 24999.
  assert.equal(voidSet.size, 24999);
  for (const key of voidSet) {
    const r = Math.floor(key / maxW);
    const c = key % maxW;
    assert.ok(r >= 0 && r < h, `row out of bounds: ${r}`);
    assert.ok(c >= 0 && c < ragged[r].length, `missing ragged cell leaked: (${r}, ${c})`);
    assert.equal(String(ragged[r][c] ?? "").trim(), "");
  }

  // Shorter interior row stays excluded while enclosed room cells remain non-void.
  const mixed = [
    ["#", "#", "#", "#", "#"],
    ["#", " ", " ", "#"],
    ["#", "#", "#", "#", "#"],
  ];
  const mixedVoid = computeExteriorVoid(mixed);
  assert.equal(mixedVoid.size, 0);

  // Row wider than row 0 uses maxW stride without key collisions.
  const wider = [
    ["#", "#"],
    ["#", " ", " ", " "],
    ["#", "#"],
  ];
  const widerVoid = computeExteriorVoid(wider);
  assert.ok(!widerVoid.has(0) && !widerVoid.has(1));
  assert.ok(widerVoid.has(1 * 4 + 1) && widerVoid.has(1 * 4 + 2) && widerVoid.has(1 * 4 + 3));

  const walledOverhang = [
    ["#", "#", "#"],
    ["#", " ", "#", " "],
    ["#", "#", "#"],
  ];
  const walledVoid = computeExteriorVoid(walledOverhang);
  assert.equal(walledVoid.size, 1);
  assert.ok(walledVoid.has(1 * 4 + 3));
  assert.ok(!walledVoid.has(1 * 4 + 1));
});
