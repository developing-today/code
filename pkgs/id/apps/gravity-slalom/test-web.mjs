// Usage: node pkgs/id/apps/gravity-slalom/test-web.mjs after building the web target.
// Oracle: an independent model of the probe's integer physics in this file,
// written from the rules in the README. It flies all 144 launches of every
// course and must agree with the browser WASM on which ones clear every
// gate. The winning launch is then aimed and fired with clicks, and seeded
// flights with pulses are compared tick by tick (position, velocity, gate,
// phase and score), with snapshot round trips mid-flight.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

// A refused command may explain itself in the saved notice, and changes
// nothing else.
const withoutNotice = (text) => {
  const doc = JSON.parse(text);
  delete doc.notice;
  return JSON.stringify(doc);
};

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/gravity-slalom-web.wasm", import.meta.url),
);

const S = 1000,
  FW = 48,
  FH = 24,
  MAXT = 600;
const COS = [
  1000, 924, 707, 383, 0, -383, -707, -924, -1000, -924, -707, -383, 0, 383,
  707, 924,
];
const SIN = [
  0, 383, 707, 924, 1000, 924, 707, 383, 0, -383, -707, -924, -1000, -924, -707,
  -383,
];
const scaled = (c, k) =>
  c >= 0 ? Math.floor((c * k) / 1000) : -Math.floor((-c * k) / 1000);
const root = (v) => {
  let lo = 0,
    hi = 65536;
  for (let i = 0; i < 17; i++) {
    const mid = Math.floor((lo + hi) / 2);
    if (mid * mid > v) hi = mid;
    else lo = mid;
  }
  return lo;
};

// Probe state from the course the records describe.
function launch(course, aim, power) {
  const sp = 60 * power;
  return {
    course,
    phase: "flying",
    t: 0,
    px: 2 * S,
    py: 12 * S,
    vx: scaled(COS[aim], sp),
    vy: -scaled(SIN[aim], sp),
    gate: 0,
    pulses: 3,
  };
}
function pulse(p, d) {
  p.vx += scaled(COS[2 * d], 120);
  p.vy -= scaled(SIN[2 * d], 120);
  p.pulses--;
}
function step(p) {
  const { wells, gates } = p.course;
  let ax = 0,
    ay = 0;
  for (const [wx, wy, mass] of wells) {
    const dx = wx * S - p.px,
      dy = wy * S - p.py;
    const r2 = Math.max(dx * dx + dy * dy, S * S),
      den = r2 * root(r2);
    const mx = Math.floor((mass * 1e7 * Math.abs(dx)) / den);
    const my = Math.floor((mass * 1e7 * Math.abs(dy)) / den);
    ax += dx >= 0 ? mx : -mx;
    ay += dy >= 0 ? my : -my;
  }
  const vx = p.vx + ax,
    vy = p.vy + ay,
    nx = p.px + vx,
    ny = p.py + vy;
  if (p.gate < gates.length) {
    const [gx0, y0, y1] = gates[p.gate],
      gx = gx0 * S;
    const crossed = (p.px < gx && gx <= nx) || (nx < gx && gx <= p.px);
    if (crossed && ny >= y0 * S && ny < (y1 + 1) * S) p.gate++;
  }
  Object.assign(p, { px: nx, py: ny, vx, vy, t: p.t + 1 });
  if (p.gate === gates.length) p.phase = "arrived";
  else if (
    wells.some(
      ([wx, wy, , rad]) =>
        (wx * S - nx) ** 2 + (wy * S - ny) ** 2 < (rad * S) ** 2,
    )
  )
    p.phase = "crashed";
  else if (nx < 0 || nx >= FW * S || ny < 0 || ny >= FH * S) p.phase = "lost";
  else if (p.t >= MAXT) p.phase = "lost";
}
// These flights use no hints. Progress uses the current horizontal position
// even on a loss or crash. Missing the gate opening caps it at 49 points.
function score(p) {
  const cleared = 100 * p.gate;
  if (p.phase === "arrived") return cleared + 100 + 50 * p.pulses;
  const target = p.course.gates[p.gate][0] * S;
  const x = Math.min(target, Math.max(0, p.px));
  return cleared + Math.floor((49 * x) / target);
}
function fly(course, aim, power) {
  const p = launch(course, aim, power);
  while (p.phase === "flying") step(p);
  return p;
}
function same(game, p, where) {
  const rec = game.records();
  assert.equal(rec.phase, p.phase, `${where}: phase`);
  assert.equal(rec.tick, p.t, `${where}: tick`);
  assert.deepEqual(rec.probe, [p.px, p.py, p.vx, p.vy], `${where}: probe`);
  assert.equal(rec.gate, p.gate, `${where}: gate`);
  assert.equal(rec.pulses, p.pulses, `${where}: pulses`);
  const expected = score(p);
  assert.equal(rec.score, expected, `${where}: score`);
  assert.equal(rec.app_result.score, expected, `${where}: result score`);
}
const click = (button, x, y) =>
  JSON.stringify({
    type: "pointer",
    event: "release",
    button,
    is_click: true,
    x,
    y,
  });
// The heading of a click relative to a cell, as the README defines it.
function heading(dx, dy, stride) {
  let best = 0,
    dot = -2e9;
  for (let k = 0; k < 16; k += stride) {
    const d = COS[k] * dx + SIN[k] * dy;
    if (d > dot) [best, dot] = [k, d];
  }
  return best / stride;
}

let flightsChecked = 0,
  ticksChecked = 0;
for (let seed = 0; seed < 4; seed++) {
  const game = await WebWasmApp.instantiate(bytes, BigInt(seed));
  const rec = game.records();
  const course = {
    wells: rec.wells,
    gates: rec.gates.map(([x, y0, y1]) => [x, y0, y1]),
  };
  assert.equal(rec.course, seed % 4);
  // The launch pad at x=2 already earns floor(49 * 2 / 11) points.
  assert.equal(rec.score, 8, `seed ${seed}: pad progress`);
  // Every launch: the model and the WASM agree on the end of the flight.
  const winners = [];
  for (let aim = 0; aim < 16; aim++) {
    for (let power = 1; power <= 9; power++) {
      const p = fly(course, aim, power);
      game.update(1, `new ${seed}`);
      game.update(1, `aim ${aim}`);
      game.update(1, `power ${power}`);
      game.update(1, "launch");
      game.update(1, "tick 600");
      same(game, p, `seed ${seed} aim ${aim} power ${power}`);
      // Both eastbound examples in Game.roc miss gate one. Neither the
      // loss nor the crash resets the capped progress earned past x=11.
      if (seed < 2 && aim === 0 && power === 5) {
        assert.equal(p.phase, seed === 0 ? "lost" : "crashed");
        assert.equal(p.gate, 0);
        assert.equal(score(p), 49);
      }
      flightsChecked++;
      if (p.phase === "arrived") winners.push([aim, power]);
    }
  }
  assert.ok(winners.length >= 1, `course ${seed} cannot be flown`);
  assert.ok(winners.length <= 3, `course ${seed} is too easy`);

  // Fly the first winner with clicks: aim at a cell, launch, then tick.
  const [aim, power] = winners[0];
  game.update(1, `new ${seed}`);
  const target = [];
  for (let y = 0; y < FH && !target.length; y++)
    for (let x = 0; x < FW; x++)
      if ((x !== 2 || y !== 12) && heading(x - 2, 12 - y, 1) === aim) {
        target.push(x, y);
        break;
      }
  game.update(1, click("primary", ...target));
  game.update(1, `power ${power}`);
  assert.equal(game.records().aim, aim);
  game.update(1, click("secondary", 0, 0));
  const p = launch(course, aim, power);
  same(game, p, `seed ${seed} clicked launch`);
  while (p.phase === "flying") {
    game.sendHostEvent({ cap: "time.tick" });
    step(p);
    same(game, p, `seed ${seed} tick ${p.t}`);
    ticksChecked++;
  }
  assert.equal(game.records().app_result.outcome, "won");
  assert.equal(score(p), 650);

  // Seeded flights with pulses fired by click and by command.
  let r = 12345 + seed;
  const rand = (n) => ((r = (r * 48271) % 2147483647), r % n);
  for (let trial = 0; trial < 6; trial++) {
    const a = rand(16),
      pw = 1 + rand(9);
    game.update(1, `new ${seed}`);
    game.update(1, `aim ${a}`);
    game.update(1, `power ${pw}`);
    game.update(1, "launch");
    const q = launch(course, a, pw);
    while (q.phase === "flying") {
      if (q.pulses > 0 && rand(12) === 0) {
        if (rand(2) === 0) {
          const d = rand(8);
          game.update(1, `pulse ${d}`);
          pulse(q, d);
        } else {
          const cx = Math.floor(q.px / S),
            cy = Math.floor(q.py / S);
          const x = rand(FW),
            y = rand(FH);
          game.update(1, click("primary", x, y));
          if (x !== cx || y !== cy) pulse(q, heading(x - cx, cy - y, 2));
        }
        same(game, q, `seed ${seed} trial ${trial} pulse`);
      }
      if (q.t === 15) {
        const saved = game.snapshot();
        const copy = await WebWasmApp.instantiate(bytes, 9n);
        copy.restore(saved);
        assert.equal(copy.snapshot(), saved);
        assert.deepEqual(copy.records(), game.records());
      }
      game.update(1, "tick");
      step(q);
      same(game, q, `seed ${seed} trial ${trial} tick ${q.t}`);
      ticksChecked++;
    }
    const ended = withoutNotice(game.snapshot());
    game.update(1, "tick");
    game.update(1, "pulse 0");
    assert.equal(withoutNotice(game.snapshot()), ended, "the flight is over");
  }
}

console.log(
  `Gravity Slalom web WASM: ${flightsChecked} launches over 4 courses matched the independent model, each course flown by clicks, ${ticksChecked} ticks compared`,
);
