// Clock-guard tests for `../web/live-session.mjs` (`Stepper` / `Timeline`),
// ensuring non-finite or negative browser timestamps cannot stall fixed-step
// `web_update` / `plaza_update` ticks (`../ABI.md`, `../../roc-world/ABI.md`).
import assert from "node:assert/strict";
import test from "node:test";
import { Stepper, Timeline } from "../web/live-session.mjs";

test("Stepper.reset ignores NaN, Infinity, and negative timestamps instead of stalling advance", () => {
  const s = new Stepper(25, 5);
  s.reset(Number.NaN);
  assert.equal(s.last, null);
  assert.equal(s.advance(1000), 0);
  assert.equal(s.advance(1040), 1);

  s.reset(-50);
  assert.equal(s.last, null);
  assert.equal(s.advance(2000), 0);
  assert.equal(s.advance(2080), 2);

  s.reset(Number.POSITIVE_INFINITY);
  assert.equal(s.last, null);
});

test("Timeline.push rejects non-finite timestamps and Timeline.read guards NaN clock input", () => {
  const tl = new Timeline();
  const frame1 = {
    n: 1,
    round: 1,
    at: 100,
    state: {
      phase: "play",
      pilots: [{ active: true, x: 10, y: 20 }],
      items: [{ id: 1, active: true, x: 0, y: 0 }],
    },
  };
  const frame2 = {
    n: 2,
    round: 1,
    at: 140,
    state: {
      phase: "play",
      pilots: [{ active: true, x: 30, y: 60 }],
      items: [{ id: 1, active: true, x: 40, y: 80 }],
    },
  };

  assert.equal(tl.push(frame1, Number.NaN), false);
  assert.equal(tl.push(frame1, 1000), true);
  assert.equal(tl.push(frame2, 1040), true);

  // Midpoint interpolation (now = 1060 => a = 0.5)
  const mid = tl.read(1060);
  assert.equal(mid.pilots[0].x, 20);
  assert.equal(mid.pilots[0].y, 40);
  assert.equal(mid.items[0].x, 20);

  // Non-finite read timestamp falls back cleanly to latest state instead of NaN
  const fallback = tl.read(Number.NaN);
  assert.equal(fallback, frame2.state);
});
