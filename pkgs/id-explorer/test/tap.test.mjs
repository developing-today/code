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
