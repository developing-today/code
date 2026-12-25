// Property-based & example tests for responsive playhouse board layout.
// Oracle (doc/agents/testing-doctrine.md):
//   1. Bounds oracle: for any grid (cols, rows), rightPad, frame size, and
//      viewport/container size (including 390x844 mobile and 390x420 soft
//      keyboard), computePlayhouseBoardLayout never produces negative left,
//      top, deckX, or deckY coordinates; cell >= 1; deck fits strictly inside
//      [0, frameW] x [0, frameH]; and displayW/displayH respect narrow viewport
//      and soft-keyboard height caps.
//   2. Non-overflow oracle: when even 1px cells exceed maxW/maxH, overflowX /
//      overflowY report true and frameW/frameH expand instead of returning
//      negative offsets.
//   3. End-to-end draw oracle: draw() on a wide/tall generic grid (e.g. 64x36)
//      draws every cell and deck rectangle strictly inside [0, 480] x [0, 288]
//      (or expanded non-negative bounds for extreme grids) with zero negative
//      deck coordinates.

import assert from "node:assert/strict";
import test from "node:test";
import { computePlayhouseBoardLayout, draw } from "../player/club/playhouse.mjs";

function lcg(seed) {
  let s = seed >>> 0;
  return () => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    return s / 0x100000000;
  };
}

function makeRecorder() {
  const calls = [];
  const noop = () => {};
  const grad = { addColorStop: noop };
  const c = {
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    font: "",
    textAlign: "",
    textBaseline: "",
    save: noop,
    restore: noop,
    translate: noop,
    scale: noop,
    beginPath: noop,
    closePath: noop,
    moveTo: noop,
    lineTo: noop,
    fill: noop,
    stroke: noop,
    ellipse: noop,
    fillText: noop,
    fillRect(x, y, w, h) {
      calls.push({ op: "fillRect", x, y, w, h });
    },
    roundRect(x, y, w, h, r) {
      calls.push({ op: "roundRect", x, y, w, h, r });
    },
    createLinearGradient: () => grad,
  };
  return { c, calls };
}

test("PBT oracle: computePlayhouseBoardLayout keeps board and deck strictly in-bounds with non-negative coordinates", () => {
  const rand = lcg(0x504c4159);
  for (let i = 0; i < 400; i++) {
    const cols = 1 + Math.floor(rand() * 80);
    const rows = 1 + Math.floor(rand() * 60);
    const rightPad = rand() < 0.5 ? 0 : Math.floor(rand() * 48);
    const viewportWidth = 220 + Math.floor(rand() * 1400);
    const viewportHeight = 320 + Math.floor(rand() * 900);
    const containerWidth = 180 + Math.floor(rand() * 1100);
    const layout = computePlayhouseBoardLayout({
      cols,
      rows,
      rightPad,
      containerWidth,
      viewportWidth,
      viewportHeight,
    });

    assert.ok(layout.cell >= 1, `cell must be >= 1, got ${layout.cell}`);
    assert.equal(layout.boardW, layout.cell * cols);
    assert.equal(layout.boardH, layout.cell * rows);
    assert.ok(layout.left >= 0, `left negative: ${layout.left}`);
    assert.ok(layout.top >= 0, `top negative: ${layout.top}`);
    assert.ok(layout.deckX >= 0, `deckX negative: ${layout.deckX}`);
    assert.ok(layout.deckY >= 0, `deckY negative: ${layout.deckY}`);
    assert.ok(
      layout.deckX + layout.deckW <= layout.frameW,
      `deck right ${layout.deckX + layout.deckW} > frameW ${layout.frameW}`,
    );
    assert.ok(
      layout.deckY + layout.deckH <= layout.frameH,
      `deck bottom ${layout.deckY + layout.deckH} > frameH ${layout.frameH}`,
    );
    assert.ok(
      layout.left + layout.boardW + layout.rightPad <= layout.frameW,
      `board+rightPad exceeds frameW`,
    );
    assert.ok(layout.displayW >= 120 && layout.displayW <= 480);
    assert.ok(layout.displayH >= 120 && layout.displayH <= 288);
    if (viewportHeight < 520) {
      assert.ok(layout.displayH <= Math.max(120, Math.floor(viewportHeight * 0.45)));
    }
    if (viewportWidth < 480) {
      assert.ok(layout.displayW <= Math.max(120, viewportWidth - 16));
    }
    assert.equal(layout.overflowX, layout.boardW > layout.maxW);
    assert.equal(layout.overflowY, layout.boardH > layout.maxH);
    assert.equal(layout.overflow, layout.overflowX || layout.overflowY);
  }
});

test("oracle: wide and tall grids shrink cells below 8px without negative deck offsets (previously clipped by Math.max(8, ...))", () => {
  const wide = computePlayhouseBoardLayout({ cols: 60, rows: 12, rightPad: 26, viewportWidth: 390, viewportHeight: 844 });
  assert.equal(wide.frameW, 480);
  assert.equal(wide.frameH, 288);
  assert.equal(wide.overflow, false);
  assert.ok(wide.cell < 8 && wide.cell >= 1);
  assert.ok(wide.deckX >= 0 && wide.deckX + wide.deckW <= 480);
  assert.equal(wide.displayW, 374);

  const tall = computePlayhouseBoardLayout({ cols: 10, rows: 40, rightPad: 0, viewportWidth: 390, viewportHeight: 420 });
  assert.equal(tall.frameW, 480);
  assert.equal(tall.frameH, 288);
  assert.equal(tall.overflow, false);
  assert.ok(tall.cell < 8 && tall.cell >= 1);
  assert.ok(tall.deckY >= 0 && tall.deckY + tall.deckH <= 288);
  assert.equal(tall.displayH, 189);

  const extreme = computePlayhouseBoardLayout({ cols: 500, rows: 350, rightPad: 26 });
  assert.equal(extreme.overflowX, true);
  assert.equal(extreme.overflowY, true);
  assert.ok(extreme.deckX >= 0 && extreme.deckY >= 0);
  assert.ok(extreme.deckX + extreme.deckW <= extreme.frameW);
  assert.ok(extreme.deckY + extreme.deckH <= extreme.frameH);
});

test("oracle: default playhouse draw() keeps a 60-col wide grid and wait gutter inside 480x288", () => {
  const row = "#".repeat(60);
  const inner = "#" + ".".repeat(58) + "# 3 waiting";
  const lines = ["WIDE GRID", row, inner, inner, inner, inner, row];
  const { c, calls } = makeRecorder();
  assert.deepEqual(draw(c, "wide-grid", lines, { tiles: "dusk", viewportWidth: 390, viewportHeight: 844 }), [1, 6]);
  for (const call of calls) {
    if (call.op !== "roundRect") continue;
    assert.ok(call.x >= 0, `negative x=${call.x}`);
    assert.ok(call.y >= 0, `negative y=${call.y}`);
    assert.ok(call.w > 0 && call.h > 0, `non-positive roundRect size w=${call.w} h=${call.h}`);
    assert.ok(call.x + call.w <= 480, `right edge ${call.x + call.w} > 480`);
    assert.ok(call.y + call.h <= 288, `bottom edge ${call.y + call.h} > 288`);
  }
});

test("oracle: small/60-64 col playhouse draw() emits 0 non-positive roundRects and 0 overhanging tile rim lines", () => {
  function makeStrictRecorder() {
    const roundRects = [];
    const strokes = [];
    let tx = 0;
    let ty = 0;
    let sx = 1;
    let sy = 1;
    const stack = [];
    let path = [];
    const noop = () => {};
    const grad = { addColorStop: noop };
    const c = {
      fillStyle: "",
      strokeStyle: "",
      lineWidth: 1,
      font: "",
      textAlign: "",
      textBaseline: "",
      save() { stack.push([tx, ty, sx, sy]); },
      restore() { [tx, ty, sx, sy] = stack.pop() || [0, 0, 1, 1]; },
      translate(dx, dy) { tx += dx * sx; ty += dy * sy; },
      scale(fx, fy) { sx *= fx; sy *= fy; },
      beginPath() { path = []; },
      closePath: noop,
      moveTo(x, y) { path.push({ op: "M", x: tx + x * sx, y: ty + y * sy }); },
      lineTo(x, y) { path.push({ op: "L", x: tx + x * sx, y: ty + y * sy }); },
      fill: noop,
      stroke() { if (path.length) strokes.push([...path]); },
      ellipse: noop,
      fillText: noop,
      fillRect: noop,
      roundRect(x, y, w, h, r) {
        roundRects.push({ x: tx + x * sx, y: ty + y * sy, w: w * sx, h: h * sy, r });
      },
      createLinearGradient: () => grad,
    };
    return { c, roundRects, strokes };
  }

  const makeGrid = (cols, rows, bodyChar, wait) => {
    const top = "#".repeat(cols);
    const mid = "#" + bodyChar.repeat(Math.max(1, cols - 2)) + "#" + (wait ? " 3 waiting" : "");
    return ["TINY GRID", top, ...Array.from({ length: Math.max(1, rows - 2) }, () => mid), top];
  };

  const cases = [
    ["generic-60", makeGrid(60, 12, ".", true), { tiles: "dusk" }],
    ["terrain-64x60", makeGrid(64, 60, "~", false), { tiles: "mint", terrain: true }],
    ["generic-64x60", makeGrid(64, 60, ".", false), { tiles: "ember" }],
  ];
  for (const [id, lines, opts] of cases) {
    const { c, roundRects, strokes } = makeStrictRecorder();
    draw(c, id, lines, { ...opts, viewportWidth: 390, viewportHeight: 844 });
    const badRects = roundRects.filter((r) => !(r.w > 0 && r.h > 0) || !(r.r >= 0) || r.r > Math.min(r.w, r.h) / 2 + 1e-6);
    assert.equal(badRects.length, 0, `${id} emitted invalid roundRect(s): ${JSON.stringify(badRects.slice(0, 3))}`);
    // Horizontal rim lines emitted by tintTile always run left-to-right; reversed strokes indicate overhang on tiny cells.
    const reversed = strokes.filter((pts) => pts.length === 2 && pts[0].op === "M" && pts[1].op === "L" && pts[1].x < pts[0].x && pts[0].y === pts[1].y);
    assert.equal(reversed.length, 0, `${id} emitted overhanging reversed rim line(s): ${JSON.stringify(reversed.slice(0, 3))}`);
  }
});

test("oracle: computePlayhouseBoardLayout handles vh=0 and small vh without exceeding viewport height", () => {
  const zero = computePlayhouseBoardLayout({ cols: 8, rows: 8, viewportWidth: 390, viewportHeight: 0 });
  assert.ok(Number.isFinite(zero.displayH) && zero.displayH === 288);

  const tiny80 = computePlayhouseBoardLayout({ cols: 8, rows: 8, viewportWidth: 390, viewportHeight: 80 });
  assert.ok(tiny80.displayH > 0 && tiny80.displayH <= 80, `displayH=${tiny80.displayH} exceeded vh=80`);

  const small120 = computePlayhouseBoardLayout({ cols: 8, rows: 8, viewportWidth: 390, viewportHeight: 120 });
  assert.ok(small120.displayH > 0 && small120.displayH <= 120, `displayH=${small120.displayH} exceeded vh=120`);
});
