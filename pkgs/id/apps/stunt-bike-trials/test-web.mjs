// Usage: node pkgs/id/apps/stunt-bike-trials/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the fixed-point bike, terrain and
// run rules must match the browser WASM wheels, state, ghost, board and hash
// after every command, a scripted rider must finish every course, and a
// restored snapshot must continue exactly like the uninterrupted run.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

// The snapshot keeps the notice line so a restored world publishes the same
// records (#32066); a refused command may change only that line.
const withoutStatus = (text) => {
  const doc = JSON.parse(text);
  delete doc.notice;
  return JSON.stringify(doc);
};

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/stunt-bike-trials-web.wasm", import.meta.url));

const M = (1n << 64n) - 1n;
const S = 256, SEG = 2048, L = 512, R = 96, HEAD = 32, G = 2, SUB = 4, VMAX = 48, THR = 3, LIFT = 3, LEAN = 2, LIMIT = 6000;
const xs = s => {
  s = s === 0n ? 88172645463325252n : s;
  const a = (s ^ (s << 13n)) & M;
  const b = (a ^ (a >> 7n)) & M;
  return (b ^ (b << 17n)) & M;
};
const td = (a, b) => Math.trunc(a / b);
const clamp = (v, lo, hi) => (v < lo ? lo : v > hi ? hi : v);
const isqrt = n => { if (n <= 0) return 0; let x = n; for (;;) { const y = td(x + td(n, x), 2); if (y >= x) return x; x = y; } };
const PROFILES = {
  1: [8, 8, 8, 8, 9, 10, 9, 8, 8, 8, 10, 12, 10, 8, 8, 9, 11, 13, 13, 11, 9, 8, 8, 10, 8, 8, 8, 8, 8, 8, 8],
  2: [8, 8, 8, 10, 12, 12, 9, 8, 8, 12, 14, 12, 8, 8, 11, 15, 15, 11, 8, 7, 9, 12, 10, 7, 8, 13, 16, 12, 8, 8, 8],
  3: [8, 8, 8, 12, 8, 8, 13, 16, 13, 9, 8, 14, 18, 14, 8, 8, 16, 12, 16, 12, 8, 10, 15, 19, 15, 10, 8, 12, 8, 8, 8],
};
const CHECKS = { 1: [10, 20], 2: [9, 18], 3: [10, 20] };
function heights(course, seed) {
  let r = BigInt(seed) ^ 0x9e3779b97f4a7c15n;
  const p = PROFILES[course];
  return p.map((h, i) => {
    r = xs(r);
    const inner = i >= 3 && i + 3 < p.length;
    return h * 128 + (inner ? (Number(r % 5n) - 2) * 16 : 0);
  });
}
function ground(hs, x) {
  if (x <= 0) return hs[0];
  const i = td(x, SEG);
  if (i + 1 >= hs.length) return hs[hs.length - 1];
  return hs[i] + td((hs[i + 1] - hs[i]) * (x - i * SEG), SEG);
}
const segAt = (hs, x) => (x <= 0 ? 0 : Math.min(td(x, SEG), hs.length - 2));
const finishX = hs => (hs.length - 2) * SEG;
function place(hs, x) {
  return { r: { x, y: ground(hs, x) + R, vx: 0, vy: 0 }, f: { x: x + L, y: ground(hs, x + L) + R, vx: 0, vy: 0 }, rg: true, fg: true };
}
const midX = b => td(b.r.x + b.f.x, 2);
const midY = b => td(b.r.y + b.f.y, 2);
function head(b) {
  const dx = b.f.x - b.r.x, dy = b.f.y - b.r.y;
  return { x: midX(b) + td(-dy * 3, 4), y: midY(b) + td(dx * 3, 4) };
}
function contact(hs, w) {
  const g = ground(hs, w.x);
  if (w.y >= g + R) return { w, g: false };
  const i = segAt(hs, w.x), dh = hs[i + 1] - hs[i], ln = isqrt(SEG * SEG + dh * dh);
  const vn = td(w.vx * -dh + w.vy * SEG, ln);
  let vx = w.vx, vy = w.vy;
  if (vn < 0) { vx -= td(-dh * vn, ln); vy -= td(SEG * vn, ln); }
  return { w: { x: w.x, y: g + R, vx: vx - td(vx, 64), vy: vy - td(vy, 64) }, g: true };
}
function substep(b, hs, thr, lean) {
  const r = { ...b.r, vy: b.r.vy - G }, f = { ...b.f, vy: b.f.vy - G };
  let dx = f.x - r.x, dy = f.y - r.y;
  if (b.rg && thr === 1) {
    r.vx += td(dx * THR, L); r.vy += td(dy * THR, L);
    const lx = td(-dy * LIFT, L), ly = td(dx * LIFT, L);
    f.vx += lx; f.vy += ly; r.vx -= lx; r.vy -= ly;
  }
  if (thr === 2 && (b.rg || b.fg)) for (const w of [r, f]) { w.vx -= td(w.vx, 8); w.vy -= td(w.vy, 8); }
  const k = lean * LEAN, px = td(-dy * k, L), py = td(dx * k, L);
  f.vx -= px; f.vy -= py; r.vx += px; r.vy += py;
  for (const w of [r, f]) { w.vx = clamp(w.vx, -VMAX, VMAX); w.vy = clamp(w.vy, -VMAX, VMAX); w.x += w.vx; w.y += w.vy; }
  dx = f.x - r.x; dy = f.y - r.y;
  const dist = isqrt(dx * dx + dy * dy);
  if (dist > 0) {
    const diff = dist - L, cx = td(dx * diff, 2 * dist), cy = td(dy * diff, 2 * dist);
    r.x += cx; r.y += cy; f.x -= cx; f.y -= cy;
    const rel = td((f.vx - r.vx) * dx + (f.vy - r.vy) * dy, dist);
    const ax = td(dx * rel, 2 * dist), ay = td(dy * rel, 2 * dist);
    r.vx += ax; r.vy += ay; f.vx -= ax; f.vy -= ay;
  }
  if (r.x < 0) { const sh = -r.x; r.x += sh; f.x += sh; if (r.vx < 0) r.vx = 0; if (f.vx < 0) f.vx = 0; }
  const cr = contact(hs, r), cf = contact(hs, f);
  const out = { r: cr.w, f: cf.w, rg: cr.g, fg: cf.g };
  const h = head(out);
  out.crashed = h.y < ground(hs, h.x) + HEAD;
  return out;
}
const STATES = ["riding", "crashed", "finished", "timeout"];
function courseModel(seed, course) {
  const hs = heights(course, seed), bike = place(hs, SEG);
  return { seed, course, hs, bike, thr: 0, lean: 0, state: 0, time: 0, cp: 0, faults: 0, trace: [midX(bike), midY(bike)], best: 0, bestFaults: 0, bestTrace: [], running: false, history: [] };
}
const init = seed => courseModel(seed, 1);
function step(m) {
  if (m.state !== 0) return m;
  let b = m.bike;
  for (let k = 0; k < SUB; k++) { b = substep(b, m.hs, m.thr, m.lean); if (b.crashed) break; }
  const time = m.time + 1, mx = midX(b);
  const passed = CHECKS[m.course].filter(p => mx >= p * SEG).length;
  const cp = Math.max(passed, m.cp);
  const trace = time % 4 === 0 ? [...m.trace, mx, midY(b)] : m.trace;
  const state = b.crashed ? 1 : mx >= finishX(m.hs) ? 2 : time >= LIMIT ? 3 : 0;
  const next = { ...m, bike: { r: b.r, f: b.f, rg: b.rg, fg: b.fg }, time, cp, trace, state };
  if (state === 2 && (m.best === 0 || time < m.best || (time === m.best && m.faults < m.bestFaults))) {
    return { ...next, best: time, bestFaults: m.faults, bestTrace: trace };
  }
  return next;
}
const thrWord = t => ["coast", "gas", "brake"][t];
const leanWord = l => (l > 0 ? "forward" : l < 0 ? "back" : "center");
// Returns the next model, or null when the command is rejected.
function apply(m, cmd) {
  const t = cmd.trim().toLowerCase();
  const parts = t.split(" ").filter(Boolean);
  let next = null, entry = null;
  const n = Number(parts[1]);
  if (t === "reset") return init(m.seed);
  if (t === "step" || t === "tick" || (parts[0] === "step" && parts.length === 2 && /^[0-9]+$/.test(parts[1]) && n >= 1 && n <= 1000)) {
    const k = t === "step" || t === "tick" ? 1 : n;
    if (t === "tick" && !m.running) return null;
    let r = m;
    for (let i = 0; i < k; i++) r = step(r);
    if (r === m) return null;
    const last = m.history[m.history.length - 1] ?? "";
    const prev = last.startsWith("step ") ? Number(last.slice(5)) : 0;
    const history = prev >= 1 && prev + k <= LIMIT ? [...m.history.slice(0, -1), `step ${prev + k}`] : [...m.history, `step ${k}`];
    return { ...r, history };
  }
  if (t === "run" || t === "pause") { const on = t === "run"; if (m.running === on) return null; next = { ...m, running: on }; entry = t; }
  else if (t === "gas" || t === "coast" || t === "brake") { const v = { coast: 0, gas: 1, brake: 2 }[t]; if (m.state !== 0 || m.thr === v) return null; next = { ...m, thr: v }; entry = t; }
  else if (t === "lean back" || t === "lean forward" || t === "lean center") { const v = { back: -1, forward: 1, center: 0 }[parts[1]]; if (m.state !== 0 || m.lean === v) return null; next = { ...m, lean: v }; entry = t; }
  else if (t === "restart") {
    if (m.state !== 0 && m.state !== 1) return null;
    const x = m.cp === 0 ? SEG : CHECKS[m.course][m.cp - 1] * SEG;
    next = { ...m, bike: place(m.hs, x), thr: 0, lean: 0, state: 0, faults: m.faults + 1 }; entry = t;
  } else if (t === "retry") {
    const bike = place(m.hs, SEG);
    next = { ...m, bike, thr: 0, lean: 0, state: 0, time: 0, cp: 0, faults: 0, trace: [midX(bike), midY(bike)] };
    if (same(next, m)) return null;
    entry = t;
  } else if (parts[0] === "course" && parts.length === 2 && ["1", "2", "3"].includes(parts[1])) {
    if (n === m.course) return null;
    next = { ...courseModel(m.seed, n), running: m.running, history: m.history }; entry = `course ${n}`;
  } else return null;
  return { ...next, history: [...m.history, entry] };
}
const wheelKey = w => `${w.x} ${w.y} ${w.vx} ${w.vy}`;
function same(a, b) {
  return wheelKey(a.bike.r) === wheelKey(b.bike.r) && wheelKey(a.bike.f) === wheelKey(b.bike.f) && a.bike.rg === b.bike.rg && a.bike.fg === b.bike.fg &&
    a.thr === b.thr && a.lean === b.lean && a.state === b.state && a.time === b.time && a.cp === b.cp && a.faults === b.faults && a.trace.join() === b.trace.join();
}
function hash(m) {
  const b = m.bike;
  const words = [m.course, m.time, b.r.x, b.r.y, b.r.vx, b.r.vy, b.f.x, b.f.y, b.f.vx, b.f.vy, m.state, m.cp, m.faults, m.best];
  let s = xs(BigInt(m.seed) ^ 6364136223846793005n);
  for (const w of words) s = xs(s ^ (BigInt(w) & M));
  return s.toString();
}
function ghost(m) {
  const points = m.bestTrace.length / 2;
  if (points === 0) return null;
  const i = Math.min(Math.floor(m.time / 4), points - 1);
  return { x: m.bestTrace[2 * i], y: m.bestTrace[2 * i + 1] };
}
function board(m) {
  const b = m.bike, left = Math.floor(midX(b) / S) - 16, top = Math.floor(midY(b) / S) + 6;
  const cells = [];
  for (let row = 0; row < 14; row++) for (let col = 0; col < 48; col++) {
    const cx = left + col, cy = top - row;
    cells.push(cy * S + 128 < ground(m.hs, cx * S + 128) ? "#" : ".");
  }
  const put = (x, y, ch) => {
    const col = Math.floor(x / S) - left, row = top - Math.floor(y / S);
    if (col >= 0 && col < 48 && row >= 0 && row < 14) cells[row * 48 + col] = ch;
  };
  for (const p of CHECKS[m.course]) put(p * SEG, ground(m.hs, p * SEG) + 128, "P");
  put(finishX(m.hs), ground(m.hs, finishX(m.hs)) + 128, "F");
  const g = ghost(m);
  if (g) put(g.x, g.y, "g");
  put(b.r.x, b.r.y, "o"); put(b.f.x, b.f.y, "o");
  const h = head(b);
  put(h.x, h.y, m.state === 1 ? "X" : "@");
  return cells.join("");
}

const wheelText = w => `${w.x} ${w.y} ${w.vx} ${w.vy}`;
function agree(app, ref, label) {
  const rec = app.records();
  const h = head(ref.bike), g = ghost(ref);
  assert.equal(rec.course, ref.course, `${label}: course`);
  assert.equal(rec.time, ref.time, `${label}: time`);
  assert.equal(rec.state, STATES[ref.state], `${label}: state`);
  assert.equal(rec.throttle, thrWord(ref.thr), `${label}: throttle`);
  assert.equal(rec.lean, leanWord(ref.lean), `${label}: lean`);
  assert.equal(rec.checkpoint, ref.cp, `${label}: checkpoint`);
  assert.equal(rec.faults, ref.faults, `${label}: faults`);
  assert.equal(rec.rear, wheelText(ref.bike.r), `${label}: rear wheel`);
  assert.equal(rec.front, wheelText(ref.bike.f), `${label}: front wheel`);
  assert.equal(rec.head, `${h.x} ${h.y}`, `${label}: head`);
  assert.equal(rec.best_time, ref.best, `${label}: best time`);
  assert.equal(rec.ghost, g ? `${g.x} ${g.y}` : null, `${label}: ghost`);
  assert.equal(rec.board, board(ref), `${label}: board`);
  assert.equal(rec.hash, hash(ref), `${label}: hash`);
  assert.equal(rec.moves, ref.history.length, `${label}: moves`);
}

const TICK = JSON.stringify({ cap: "time.tick", now: 100, interval: 100 });
let checked = 0;
async function drive(seed, commands, label) {
  const app = await WebWasmApp.instantiate(bytes, BigInt(seed));
  let ref = init(seed);
  agree(app, ref, `${label} start`);
  for (const cmd of commands) {
    const before = app.snapshot();
    app.update(1, cmd === "tick" ? TICK : cmd);
    const next = apply(ref, cmd);
    if (next) ref = next;
    else assert.equal(withoutStatus(app.snapshot()), withoutStatus(before), `${label}: rejected ${cmd} changed state`);
    agree(app, ref, `${label} after ${cmd}`);
    checked++;
  }
  return { app, ref };
}

// A rider who holds the throttle open and leans into each slope, as commands.
function smartScript(seed, course) {
  let m = init(seed);
  const out = [];
  const go = c => { const n = apply(m, c); if (n) { m = n; out.push(c); } };
  if (course !== 1) go(`course ${course}`);
  go("gas");
  for (let t = 0; t < 2000 && m.state === 0; t++) {
    const slope = m.bike.f.y - m.bike.r.y;
    go(slope > 150 ? "lean forward" : slope < -150 ? "lean back" : "lean center");
    go("step");
  }
  return { out, m };
}

for (const seed of [0, 1, 7, 42]) {
  for (const course of [1, 2, 3]) {
    const { out, m } = smartScript(seed, course);
    assert.equal(STATES[m.state], "finished", `seed ${seed} course ${course}: the scripted rider should finish`);
    const { app, ref } = await drive(seed, [...out, "retry", "gas", "lean forward", "step 12", "lean center", "step 30", "restart", "step 3"], `seed ${seed} course ${course}`);
    // Snapshots restore the run and the ghost, then continue identically.
    const saved = app.snapshot();
    const resumed = await WebWasmApp.instantiate(bytes, 99n);
    resumed.restore(saved);
    assert.equal(resumed.snapshot(), saved, `seed ${seed} course ${course}: snapshot round trip`);
    assert.equal(resumed.view(), app.view());
    for (const cmd of ["gas", "lean forward", "step 40"]) { app.update(1, cmd); resumed.update(1, cmd); }
    let cont = ref;
    for (const cmd of ["gas", "lean forward", "step 40"]) cont = apply(cont, cmd) ?? cont;
    assert.equal(resumed.records().hash, app.records().hash, `seed ${seed} course ${course}: restored run diverged`);
    assert.equal(app.records().hash, hash(cont));
  }
}

// Crashes, restarts from checkpoints, host ticks and course changes.
await drive(3, ["gas", "step 30", "restart", "lean forward", "step 120", "lean back", "step 60", "restart", "run", "tick", "tick", "pause", "tick", "course 2", "brake", "gas", "step 50", "course 3", "retry"], "mixed");

// Illegal input never changes state.
const app = await WebWasmApp.instantiate(bytes, 5n);
for (const bad of ["", "step 0", "step 1001", "course 0", "course 4", "course 1", "lean", "lean sideways", "tick", "pause", "retry", "coast", "lean center", "fly", "gas please", "next", "{\"cap\":\"other\"}"]) {
  const before = app.snapshot();
  app.update(1, bad);
  assert.equal(withoutStatus(app.snapshot()), withoutStatus(before), `illegal command changed state: ${bad}`);
}
assert.ok(app.view().includes("STUNT BIKE TRIALS"));
// Rejected input is loud in the view even though the snapshot is untouched,
// and the declared buttons / goal / danger lines are always present.
app.update(1, "gas please");
assert.ok(app.view().includes("NOTICE:"), "invalid input should produce a NOTICE line");
assert.ok(app.view().includes("Buttons: [gas]"), "view should declare its buttons");
assert.ok(app.view().includes("GOAL:") && app.view().includes("DANGER:"), "view should carry GOAL and DANGER lines");
console.log(`Stunt Bike Trials web WASM matched the reference after ${checked} commands across 4 seeds and 3 courses`);
