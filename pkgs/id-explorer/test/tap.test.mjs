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
