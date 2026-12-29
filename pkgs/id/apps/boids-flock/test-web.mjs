// Usage: node pkgs/id/apps/boids-flock/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the fixed-point flocking rules must
// match the browser WASM flock, predator and hash after every command, and a
// restored snapshot must continue exactly like the uninterrupted flock.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/boids-flock-web.wasm", import.meta.url));

const M = (1n << 64n) - 1n;
const S = 256, WF = 48 * S, HF = 24 * S;
const VIEW2 = (6 * S) ** 2, SEP2 = (2 * S) ** 2, PRED2 = (8 * S) ** 2;
const MAXV = 160, MINV = 48, ACC = 48;
const xs = s => {
  s = s === 0n ? 88172645463325252n : s;
  const a = (s ^ (s << 13n)) & M;
  const b = (a ^ (a >> 7n)) & M;
  return (b ^ (b << 17n)) & M;
};
const td = (a, b) => Math.trunc(a / b);
const wrap = (v, l) => { const r = v % l; return r < 0 ? r + l : r; };
const delta = (v, l) => wrap(v + l / 2, l) - l / 2;
const clamp = (v, lo, hi) => (v < lo ? lo : v > hi ? hi : v);

function flock(seed, n) {
  let r = BigInt(seed) ^ 0x9e3779b97f4a7c15n;
  const out = [];
  for (let k = 0; k < n; k++) {
    const r1 = xs(r), r2 = xs(r1), r3 = xs(r2), r4 = xs(r3);
    out.push({ x: Number(r1 % 12288n), y: Number(r2 % 6144n), vx: Number(r3 % 241n) - 120, vy: Number(r4 % 241n) - 120 });
    r = r4;
  }
  return out;
}

const init = seed => ({ seed, boids: flock(seed, 24), sep: 6, ali: 4, coh: 3, pred: false, px: 6144, py: 3072, obs: [], goal: null, running: false, tick: 0 });

function step(m) {
  const b = m.boids;
  const boids = b.map((me, i) => {
    let n = 0, cx = 0, cy = 0, avx = 0, avy = 0, sx = 0, sy = 0;
    b.forEach((o, j) => {
      if (j === i) return;
      const dx = delta(o.x - me.x, WF), dy = delta(o.y - me.y, HF), d2 = dx * dx + dy * dy;
      if (d2 >= VIEW2) return;
      n++; cx += dx; cy += dy; avx += o.vx; avy += o.vy;
      if (d2 < SEP2) { sx -= dx; sy -= dy; }
    });
    let ax = 0, ay = 0;
    if (n > 0) {
      ax += td(m.coh * td(cx, n), 256) + td(m.ali * (td(avx, n) - me.vx), 32);
      ay += td(m.coh * td(cy, n), 256) + td(m.ali * (td(avy, n) - me.vy), 32);
    }
    ax += td(m.sep * sx, 64); ay += td(m.sep * sy, 64);
    for (const o of m.obs) {
      const lim = (o.r + 2) * S, dx = delta(me.x - o.x * S, WF), dy = delta(me.y - o.y * S, HF);
      if (dx * dx + dy * dy < lim * lim) { ax += td(dx * 48, lim); ay += td(dy * 48, lim); }
    }
    if (m.goal) { ax += td(delta(m.goal.x * S - me.x, WF), 128); ay += td(delta(m.goal.y * S - me.y, HF), 128); }
    if (m.pred) {
      const dx = delta(me.x - m.px, WF), dy = delta(me.y - m.py, HF);
      if (dx * dx + dy * dy < PRED2) { ax += td(dx * 64, 2048); ay += td(dy * 64, 2048); }
    }
    ax = clamp(ax, -ACC, ACC); ay = clamp(ay, -ACC, ACC);
    let vx = clamp(me.vx + ax, -MAXV, MAXV), vy = clamp(me.vy + ay, -MAXV, MAXV);
    if (Math.abs(vx) + Math.abs(vy) < MINV) {
      if (vx === 0 && vy === 0) vx = MINV;
      else { vx += td(vx, 2); vy += td(vy, 2); }
    }
    return { x: wrap(me.x + vx, WF), y: wrap(me.y + vy, HF), vx, vy };
  });
  let { px, py } = m;
  if (m.pred && b.length) {
    let best = null;
    for (const o of b) {
      const dx = delta(o.x - px, WF), dy = delta(o.y - py, HF), d2 = dx * dx + dy * dy;
      if (!best || d2 < best.d2) best = { d2, dx, dy };
    }
    px = wrap(px + clamp(td(best.dx, 4), -128, 128), WF);
    py = wrap(py + clamp(td(best.dy, 4), -128, 128), HF);
  }
  return { ...m, boids, px, py, tick: m.tick + 1 };
}

function hash(m) {
  let s = xs(BigInt(m.tick) ^ 6364136223846793005n);
  for (const b of m.boids) for (const v of [b.x, b.y, b.vx, b.vy]) s = xs(s ^ (BigInt(v) & M));
  s = xs(s ^ (BigInt(m.px) & M));
  return xs(s ^ (BigInt(m.py) & M)).toString();
}

// The reference command layer: only what the script below uses.
function apply(m, cmd) {
  const [head, a, b, c] = cmd.toLowerCase().split(" ");
  if (head === "step") { let r = m; for (let k = 0; k < Number(a ?? 1); k++) r = step(r); return r; }
  if (head === "tick") return m.running ? step(m) : m;
  if (head === "run") return { ...m, running: true };
  if (head === "pause") return { ...m, running: false };
  if (head === "sep") return { ...m, sep: Number(a) };
  if (head === "align") return { ...m, ali: Number(a) };
  if (head === "cohere") return { ...m, coh: Number(a) };
  // Flock size is setup only: once the flock has flown, boids N is refused.
  if (head === "boids") return m.tick > 0 ? m : { ...m, boids: flock(m.seed, Number(a)) };
  if (head === "predator") return { ...m, pred: a === "on" };
  if (head === "obstacle") return { ...m, obs: [...m.obs, { x: Number(a), y: Number(b), r: Number(c) }] };
  if (head === "goal") return { ...m, goal: a === "off" ? null : { x: Number(a), y: Number(b) } };
  throw new Error(`reference has no command ${cmd}`);
}

const flockText = m => m.boids.map(b => `${b.x} ${b.y} ${b.vx} ${b.vy}`);
function agree(app, ref, label) {
  const rec = app.records();
  assert.equal(rec.tick, ref.tick, `${label}: tick`);
  assert.deepEqual(rec.flock, flockText(ref), `${label}: flock`);
  assert.equal(rec.predator_x, ref.px, `${label}: predator x`);
  assert.equal(rec.predator_y, ref.py, `${label}: predator y`);
  assert.equal(rec.hash, hash(ref), `${label}: hash`);
  assert.equal(rec.board.length, 48 * 24, `${label}: board size`);
  for (const b of ref.boids) assert.ok(Math.abs(b.vx) <= MAXV && Math.abs(b.vy) <= MAXV);
}

// Flock size is setup-only, so `boids 30` comes before the first tick.
const script = [
  "boids 30", "step 20", "sep 8", "obstacle 24 12 4", "step 15", "predator on", "step 30", "goal 6 18",
  "cohere 6", "step 25", "align 1", "boids 20", "step 10", "goal off", "obstacle 4 4 2", "run", "tick", "tick", "step 12",
];
let checked = 0;
for (const seed of [0, 1, 7, 42]) {
  const app = await WebWasmApp.instantiate(bytes, BigInt(seed));
  let ref = init(seed);
  agree(app, ref, `seed ${seed} start`);
  for (const cmd of script) {
    app.update(1, cmd === "tick" ? JSON.stringify({ cap: "time.tick", now: 100, interval: 100 }) : cmd);
    ref = apply(ref, cmd);
    agree(app, ref, `seed ${seed} after ${cmd}`);
    const saved = app.snapshot();
    const resumed = await WebWasmApp.instantiate(bytes, 99n);
    resumed.restore(saved);
    assert.equal(resumed.snapshot(), saved, `seed ${seed}: snapshot round trip after ${cmd}`);
    assert.equal(resumed.view(), app.view());
    checked++;
  }
  const saved = app.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 0n);
  resumed.restore(saved);
  app.update(1, "step 40");
  resumed.update(1, "step 40");
  assert.equal(resumed.records().hash, app.records().hash, `seed ${seed}: restored flock diverged`);
  assert.equal(resumed.records().hash, hash(apply(ref, "step 40")));
}

// Illegal input changes nothing but the notice, and a goal can be set with a tap.
const settled = snap => { const { notice, ...rest } = JSON.parse(snap); return JSON.stringify(rest); };
const app = await WebWasmApp.instantiate(bytes, 5n);
// The control contract distinguishes malformed input from commands
// forbidden in the current state. The exact notice must survive a save.
const resumedNotice = await WebWasmApp.instantiate(bytes, 0n);
for (const [bad, reason] of [
  ["", "ERROR: empty command - try help"],
  ["step 0", "ERROR: step needs a count from 1 to 10000"],
  ["step 10001", "ERROR: step needs a count from 1 to 10000"],
  ["sep 11", "ERROR: sep needs a weight from 0 to 10"],
  ["boids 1", "ERROR: boids needs a flock size from 2 to 40"],
  ["boids 41", "ERROR: boids needs a flock size from 2 to 40"],
  ["obstacle 48 0 2", "ERROR: obstacle X Y R needs X 0-47, Y 0-23, R 1-6"],
  ["obstacle 1 1 7", "ERROR: obstacle X Y R needs X 0-47, Y 0-23, R 1-6"],
  ["goal 0 24", "ERROR: goal X Y needs X 0-47 and Y 0-23, or goal off"],
  ["tick", "Rejected: the flock is paused - run first, or step"],
  ["pause", "Rejected: already paused"],
  ["predator off", "Rejected: the predator is already called back"],
  ["fly", "ERROR: unknown command - try help"],
]) {
  const before = settled(app.snapshot());
  app.update(1, bad);
  const saved = app.snapshot();
  assert.equal(settled(saved), before, "illegal command changed state: " + bad);
  assert.equal(app.records().notice, reason, "wrong reason for " + JSON.stringify(bad));
  assert.ok(app.view().includes("Notice: " + reason), "missing notice for " + JSON.stringify(bad));
  resumedNotice.restore(saved);
  assert.equal(resumedNotice.snapshot(), saved, "lost notice for " + JSON.stringify(bad));
}
// A paused host tick is silent, unlike a typed tick.
const paused = app.snapshot();
app.update(1, JSON.stringify({ cap: "time.tick", now: 100, interval: 100 }));
assert.equal(app.snapshot(), paused);
app.update(1, "fly");
assert.ok(app.view().includes("Notice: ERROR: unknown command"), "junk input is not a loud ERROR");
for (const line of ["GOAL:", "DANGER:", "SCORE:", "Buttons: [run] [step] [step 10]"]) {
  assert.ok(app.view().includes(line), `view is missing ${line}`);
}
assert.ok(!app.view().includes("[next]"), "button row offers next before a win");
app.update(1, JSON.stringify({ type: "pointer", event: "release", button: "primary", is_click: true, x: 30, y: 9 }));
assert.deepEqual(app.records().goal, { x: 30, y: 9 });
assert.ok(app.view().includes("Goal 30,9"));

// Buttons-only win banks points and a grade; hint debt survives reset.
const game = await WebWasmApp.instantiate(bytes, 0n);
for (const cmd of ["[sep-]", "[sep-]", "[sep-]", "[cohere+]", "[cohere+]", "[cohere+]", "[cohere+]", "[cohere+]", "[goal 24 12]"]) game.update(1, cmd);
for (let k = 0; k < 40; k++) game.update(1, "[step 10]");
assert.equal(game.records().outcome, "won");
assert.ok(game.records().banked > 0, "win banked nothing");
assert.ok(["S", "A"].includes(game.records().grade), `unexpected grade ${game.records().grade}`);
assert.equal(game.records().app_result.result_kind, "scored");
const hinted = await WebWasmApp.instantiate(bytes, 0n);
hinted.update(1, "[hint]");
hinted.update(1, "[step 10]");
hinted.update(1, "[reset]");
assert.equal(hinted.records().debt, 36, "hint+reset debt did not survive reset");
assert.equal(hinted.records().attempt, 1);
const resumed = await WebWasmApp.instantiate(bytes, 9n);
resumed.restore(hinted.snapshot());
assert.equal(resumed.records().debt, 36, "debt did not survive restore");
console.log(`Boids Flock web WASM matched the reference flock after ${checked} commands across 4 seeds`);
