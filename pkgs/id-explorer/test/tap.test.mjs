import assert from "node:assert/strict";
import test from "node:test";
import {
  LONG_PRESS_MS, SWIPE_MIN_TRAVEL, TAP_MAX_TRAVEL, classifyGesture,
} from "../player/club/tap.mjs";

const at = (x, y) => ({ x, y });

test("oracle: a short, still press is a tap; a held, still press is a long-press", () => {
  assert.deepEqual(classifyGesture(at(100, 100), at(100, 100), 0), { type: "tap" });
  assert.deepEqual(classifyGesture(at(100, 100), at(100 + TAP_MAX_TRAVEL - 1, 100), 120), { type: "tap" });
  assert.deepEqual(classifyGesture(at(100, 100), at(101, 99), LONG_PRESS_MS), { type: "long-press" });
  assert.deepEqual(classifyGesture(at(100, 100), at(100, 100), LONG_PRESS_MS - 1), { type: "tap" });
});

test("oracle: travel past the swipe threshold dispatches the dominant direction's key", () => {
  for (const [end, direction, key] of [
    [at(100 + SWIPE_MIN_TRAVEL, 100), "right", "d"],
    [at(100 - SWIPE_MIN_TRAVEL, 100), "left", "a"],
    [at(100, 100 + SWIPE_MIN_TRAVEL), "down", "s"],
    [at(100, 100 - SWIPE_MIN_TRAVEL), "up", "w"],
  ]) {
    assert.deepEqual(classifyGesture(at(100, 100), end, 180), { type: "swipe", direction, key });
  }
  // A longer axis wins over a shorter one, however long the press lasted.
  assert.deepEqual(classifyGesture(at(0, 0), at(40, 25), 900), { type: "swipe", direction: "right", key: "d" });
  assert.deepEqual(classifyGesture(at(0, 0), at(-25, -40), 900), { type: "swipe", direction: "up", key: "w" });
});

test("oracle: in-between travel and perfect diagonals dispatch nothing", () => {
  assert.equal(classifyGesture(at(0, 0), at(TAP_MAX_TRAVEL, 0), 100), null);
  assert.equal(classifyGesture(at(0, 0), at(SWIPE_MIN_TRAVEL - 1, 0), 100), null);
  assert.equal(classifyGesture(at(0, 0), at(30, 30), 100), null);
  assert.equal(classifyGesture(at(0, 0), at(-30, -30), 100), null);
});

test("oracle: wireBoard ignores mismatched pointerId and clears state on pointercancel", async () => {
  const { wireBoard } = await import("../player/club/tap.mjs");
  const handlers = new Map();
  const canvas = {
    classList: { add() {} },
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 480, height: 288 }),
    addEventListener(type, fn) { handlers.set(type, fn); },
    removeEventListener(type) { handlers.delete(type); },
  };
  const sent = [];
  const detach = wireBoard(canvas, "connect-four", () => ({}), key => sent.push(key));
  // Start pointer 1, cancel it, then fire pointerup for pointer 1 -> no phantom swipe.
  handlers.get("pointerdown")({ pointerType: "touch", pointerId: 1, clientX: 50, clientY: 50 });
  handlers.get("pointercancel")({ pointerType: "touch", pointerId: 1 });
  handlers.get("pointerup")({ pointerType: "touch", pointerId: 1, clientX: 200, clientY: 50 });
  assert.deepEqual(sent, []);
  // Start pointer 2, mismatched pointer 3 up must be ignored; matching pointer 2 up dispatches swipe.
  handlers.get("pointerdown")({ pointerType: "touch", pointerId: 2, clientX: 50, clientY: 50 });
  handlers.get("pointerup")({ pointerType: "touch", pointerId: 3, clientX: 200, clientY: 50 });
  assert.deepEqual(sent, []);
  handlers.get("pointerup")({ pointerType: "touch", pointerId: 2, clientX: 200, clientY: 50 });
  assert.deepEqual(sent, ["d"]);
  detach();
});

test("oracle: wireBoard ignores interleaved second pointerdown inside or outside canvas while pointer 1 is active", async () => {
  const { wireBoard } = await import("../player/club/tap.mjs");
  const handlers = new Map();
  const canvas = {
    classList: { add() {} },
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 480, height: 288 }),
    addEventListener(type, fn) { handlers.set(type, fn); },
    removeEventListener(type) { handlers.delete(type); },
  };
  const sent = [];
  const detach = wireBoard(canvas, "domino-docks", () => "", key => sent.push(key));

  // Interleaved pointer 2 inside canvas bounds must not clobber pointer 1's right swipe.
  handlers.get("pointerdown")({ pointerType: "touch", pointerId: 1, clientX: 50, clientY: 50 });
  handlers.get("pointerdown")({ pointerType: "touch", pointerId: 2, clientX: 300, clientY: 50 });
  handlers.get("pointerup")({ pointerType: "touch", pointerId: 2, clientX: 300, clientY: 50 });
  assert.deepEqual(sent, []);
  handlers.get("pointerup")({ pointerType: "touch", pointerId: 1, clientX: 200, clientY: 50 });
  assert.deepEqual(sent, ["d"]);

  // Interleaved pointer 4 outside canvas bounds must not clear pointer 3's down swipe.
  handlers.get("pointerdown")({ pointerType: "touch", pointerId: 3, clientX: 50, clientY: 50 });
  handlers.get("pointerdown")({ pointerType: "touch", pointerId: 4, clientX: 999, clientY: 999 });
  handlers.get("pointercancel")({ pointerType: "touch", pointerId: 4 });
  assert.deepEqual(sent, ["d"]);
  handlers.get("pointerup")({ pointerType: "touch", pointerId: 3, clientX: 50, clientY: 200 });
  assert.deepEqual(sent, ["d", "s"]);
  detach();
});

test("oracle: wireBoard recovers from off-canvas lift/lostpointercapture/blur, rejects non-positive rects, and removes window listeners on unwire", async () => {
  const { wireBoard } = await import("../player/club/tap.mjs");
  const canvasHandlers = new Map();
  const winHandlers = new Map();
  let rect = { left: 0, top: 0, width: 480, height: 288 };
  const fakeWin = {
    addEventListener(type, fn) { winHandlers.set(type, fn); },
    removeEventListener(type, fn) { if (winHandlers.get(type) === fn) winHandlers.delete(type); },
  };
  const canvas = {
    ownerDocument: { defaultView: fakeWin },
    classList: { add() {} },
    midwayFigures: [{ kind: "cell", value: "0,0", selected: true, x: 240, y: 144, w: 80, h: 80 }],
    getBoundingClientRect: () => rect,
    setPointerCapture() {},
    addEventListener(type, fn) { canvasHandlers.set(type, fn); },
    removeEventListener(type) { canvasHandlers.delete(type); },
  };
  const sent = [];
  const unwire = wireBoard(canvas, "test-board", () => "", key => sent.push(key));

  // Off-canvas window pointerup unblocks subsequent touch taps
  canvasHandlers.get("pointerdown")({ pointerType: "touch", pointerId: 1, clientX: 240, clientY: 144 });
  winHandlers.get("pointerup")({ pointerType: "touch", pointerId: 1, clientX: 900, clientY: 900 });
  canvasHandlers.get("pointerdown")({ pointerType: "touch", pointerId: 2, clientX: 240, clientY: 144 });
  canvasHandlers.get("pointerup")({ pointerType: "touch", pointerId: 2, clientX: 240, clientY: 144 });
  assert.deepEqual(sent, ["x"]);

  // lostpointercapture and window blur also clear active press
  canvasHandlers.get("pointerdown")({ pointerType: "touch", pointerId: 3, clientX: 240, clientY: 144 });
  canvasHandlers.get("lostpointercapture")({ type: "lostpointercapture", pointerId: 3 });
  canvasHandlers.get("pointerdown")({ pointerType: "touch", pointerId: 4, clientX: 200, clientY: 144 });
  canvasHandlers.get("pointerup")({ pointerType: "touch", pointerId: 4, clientX: 260, clientY: 144 });
  assert.deepEqual(sent, ["x", "d"]);

  canvasHandlers.get("pointerdown")({ pointerType: "touch", pointerId: 5, clientX: 240, clientY: 144 });
  winHandlers.get("blur")({ type: "blur" });
  canvasHandlers.get("pointerdown")({ pointerType: "touch", pointerId: 6, clientX: 240, clientY: 144 });
  canvasHandlers.get("pointerup")({ pointerType: "touch", pointerId: 6, clientX: 240, clientY: 144 });
  assert.deepEqual(sent, ["x", "d", "x"]);

  // Negative/NaN rects dispatch nothing
  rect = { left: 0, top: 0, width: -480, height: -288 };
  canvasHandlers.get("click")({ pointerType: "mouse", clientX: -240, clientY: -144 });
  rect = { left: 0, top: 0, width: NaN, height: 288 };
  canvasHandlers.get("click")({ pointerType: "mouse", clientX: 240, clientY: 144 });
  assert.deepEqual(sent, ["x", "d", "x"]);

  unwire();
  assert.equal(winHandlers.size, 0, "unwire() must remove all window listeners");
});

test("oracle: wireBoard ignores foreign lostpointercapture and tolerates null viewFn() on view-inspecting boards", async () => {
  const { wireBoard } = await import("../player/club/tap.mjs");
  const canvasHandlers = new Map();
  const fakeWin = { addEventListener() {}, removeEventListener() {} };
  const canvas = {
    ownerDocument: { defaultView: fakeWin },
    classList: { add() {} },
    midwayFigures: [
      { kind: "cell", value: "0,0", selected: true, x: 240, y: 144, w: 80, h: 80 },
      { kind: "card", value: "A", selected: true, x: 240, y: 200, w: 60, h: 80 },
    ],
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 480, height: 288 }),
    setPointerCapture() {},
    addEventListener(type, fn) { canvasHandlers.set(type, fn); },
    removeEventListener(type) { canvasHandlers.delete(type); },
  };
  const sent = [];
  const unwire = wireBoard(canvas, "test-board", () => "", key => sent.push(key));

  // Foreign lostpointercapture(pointerId: 99) must NOT clear active pointerId: 1
  canvasHandlers.get("pointerdown")({ pointerType: "touch", pointerId: 1, clientX: 240, clientY: 144 });
  canvasHandlers.get("lostpointercapture")({ type: "lostpointercapture", pointerId: 99 });
  canvasHandlers.get("pointerup")({ pointerType: "touch", pointerId: 1, clientX: 240, clientY: 144 });
  assert.deepEqual(sent, ["x"], "foreign lostpointercapture must not cancel active pointerId 1");
  unwire();

  // Null viewFn() on velvet-twenty-one and pinwheel-pier must never throw TypeError
  for (const gameId of ["velvet-twenty-one", "pinwheel-pier", "crown-crossing", "twelve-bridges"]) {
    const h = new Map();
    const c = { ...canvas, addEventListener(t, fn) { h.set(t, fn); }, removeEventListener(t) { h.delete(t); } };
    const out = [];
    const stop = wireBoard(c, gameId, () => null, k => out.push(k));
    assert.doesNotThrow(() => h.get("click")({ pointerType: "mouse", clientX: 240, clientY: 200 }), `${gameId} click with null view must not throw`);
    assert.doesNotThrow(() => h.get("click")({ pointerType: "mouse", clientX: 240, clientY: 250 }), `${gameId} lower click with null view must not throw`);
    assert.deepEqual(out, []);
    stop();
  }
});


