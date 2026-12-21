import test from "node:test";
import assert from "node:assert/strict";
import {
  OVERLAY_SPEEDS,
  createOverlayTimeline,
  filterOverlayAttempts,
  sampleOverlayAt,
  getFailureMarkers,
  createOverlayController,
  advanceOverlayController,
  stepOverlayController,
  renderOverlayFrame,
} from "../player/replay-overlay.mjs";

const sampleRuns = [
  {
    attemptId: "a1",
    playerId: "p1",
    label: "Try 1",
    outcome: "failed",
    cause: "spikes",
    frames: [
      { tick: 0, x: 0, y: 10 },
      { tick: 4, x: 20, y: 10 },
      { tick: 6, x: 30, y: 18 },
    ],
  },
  {
    attemptId: "a2",
    playerId: "p1",
    label: "Try 2",
    outcome: "failed",
    cause: "sawblade",
    frames: [
      { tick: 0, x: 0, y: 10 },
      { tick: 5, x: 40, y: 5 },
      { tick: 10, x: 65, y: 12 },
    ],
  },
  {
    attemptId: "a3",
    playerId: "p2",
    label: "Clear",
    outcome: "cleared",
    frames: [
      { tick: 0, x: 0, y: 10 },
      { tick: 10, x: 50, y: 8 },
      { tick: 16, x: 100, y: 10 },
    ],
  },
];

test("replay-overlay samples simultaneous ghosts with interpolation and tracks monotonic failure markers", () => {
  const tl = createOverlayTimeline(sampleRuns);
  assert.equal(tl.attempts.length, 3);
  assert.equal(tl.durationTicks, 16);

  const mid = sampleOverlayAt(tl, 2);
  assert.equal(mid.length, 3);
  assert.equal(mid[0].status, "active");
  assert.equal(mid[0].x, 10);
  assert.equal(mid[1].status, "active");
  assert.equal(mid[1].x, 16);
  assert.equal(getFailureMarkers(tl, 5).length, 0);

  const at7 = sampleOverlayAt(tl, 7);
  assert.equal(at7[0].status, "failed");
  assert.equal(at7[1].status, "active");
  assert.equal(at7[2].status, "active");
  assert.deepEqual(getFailureMarkers(tl, 7).map((m) => m.attemptId), ["a1"]);

  const at16 = sampleOverlayAt(tl, 16);
  assert.equal(at16[2].status, "cleared");
  assert.deepEqual(getFailureMarkers(tl, 16).map((m) => m.attemptId), ["a1", "a2"]);
});

test("replay-overlay filters online players, winners, failures, and best_vs_fails cleanly", () => {
  const tl = createOverlayTimeline(sampleRuns);
  assert.deepEqual(filterOverlayAttempts(tl, "players").attempts.map((a) => a.attemptId), ["a2", "a3"]);
  assert.deepEqual(filterOverlayAttempts(tl, "winners").attempts.map((a) => a.attemptId), ["a3"]);
  assert.deepEqual(filterOverlayAttempts(tl, "failures").attempts.map((a) => a.attemptId), ["a1", "a2"]);
  assert.deepEqual(filterOverlayAttempts(tl, "best_vs_fails").attempts.map((a) => a.attemptId), ["a1", "a2", "a3"]);
  assert.equal(filterOverlayAttempts(tl, "last25").attempts.length, 3);
});

test("replay-overlay controller respects speed multipliers, pause, step, loop wrap, and clamp", () => {
  assert.ok(OVERLAY_SPEEDS.includes(4) && OVERLAY_SPEEDS.includes(16));
  const c0 = createOverlayController({ durationTicks: 20, playing: true, speed: 4, loop: false });
  const c1 = advanceOverlayController(c0, 0.1); // 0.1 * 20 * 4 = 8 ticks
  assert.equal(c1.tick, 8);
  const c2 = stepOverlayController(c1, -3);
  assert.equal(c2.tick, 5);
  assert.equal(c2.playing, false);
  const c3 = advanceOverlayController({ ...c1, loop: false }, 0.25); // +20 -> clamp at 20
  assert.equal(c3.tick, 20);
  assert.equal(c3.playing, false);
  const c4 = advanceOverlayController({ ...c1, loop: true }, 0.25); // (8 + 20) % 20 = 8
  assert.equal(c4.tick, 8);
  assert.equal(c4.playing, true);
});

test("replay-overlay renders without throwing on a mock 2D canvas context", () => {
  const ops = [];
  const ctx = new Proxy({}, {
    get(target, key) {
      if (key in target) return target[key];
      return (...args) => ops.push([key, ...args]);
    },
  });
  const tl = createOverlayTimeline(sampleRuns);
  renderOverlayFrame(ctx, 720, 360, tl, 12, { title: "Room 1" });
  assert.ok(ops.some(([op]) => op === "arc"));
  assert.ok(ops.some(([op]) => op === "stroke"));
  assert.ok(ops.some(([op, text]) => op === "fillText" && text === "Room 1"));
});
