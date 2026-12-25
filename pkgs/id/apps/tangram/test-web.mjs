// Usage: node pkgs/id/apps/tangram/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the exact geometry (numbers
// a + b*sqrt(2) held as integer pairs), the seeded silhouette, convex clipping,
// the move rules, the board picture and the hash must match the browser WASM
// records after every command. Hints and a hand-played route that swaps the
// matching pieces must both count as solved, and snapshots must round trip.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

const bytes = await readFile(new URL("./web/tangram-web.wasm", import.meta.url));

const M64 = (1n << 64n) - 1n;
const xs = s => { s = s === 0n ? 88172645463325252n : s; const a = (s ^ (s << 13n)) & M64; const b = (a ^ (a >> 7n)) & M64; return (b ^ (b << 17n)) & M64; };
const q = (a, b = 0) => [a, b];
const add = (x, y) => [x[0] + y[0], x[1] + y[1]];
const sub = (x, y) => [x[0] - y[0], x[1] - y[1]];
const mul = (x, y) => [x[0] * y[0] + 2 * x[1] * y[1], x[0] * y[1] + x[1] * y[0]];
const scale = (x, k) => [x[0] * k, x[1] * k];
const half = x => { if (x[0] % 2 !== 0 || x[1] % 2 !== 0) throw new Error("odd half"); return [x[0] / 2, x[1] / 2]; };
function sign(x) {
  const [a, b] = x;
  if (a >= 0 && b >= 0) return a === 0 && b === 0 ? 0 : 1;
  if (a <= 0 && b <= 0) return -1;
  const aa = a * a, bb = 2 * b * b;
  return a > 0 ? (aa > bb ? 1 : -1) : (bb > aa ? 1 : -1);
}
const isZero = x => x[0] === 0 && x[1] === 0;
// floor(a + b*sqrt2)
const isqrt = n => { let r = 0; while ((r + 1) * (r + 1) <= n) r++; return r; };
const qfloor = x => { const [a, b] = x; if (b === 0) return a; const s = isqrt(2 * b * b); return b > 0 ? a + s : a - s - 1; };
// Points [x, y] with x, y in Q(sqrt2).
const padd = (p, r) => [add(p[0], r[0]), add(p[1], r[1])];
const psub = (p, r) => [sub(p[0], r[0]), sub(p[1], r[1])];
const cross = (u, v) => sub(mul(u[0], v[1]), mul(u[1], v[0]));
// Rotate 45 degrees counterclockwise: ((x - y)/sqrt2, (x + y)/sqrt2); z/sqrt2 = [b, a/2].
const divr2 = z => { if (z[0] % 2 !== 0) throw new Error("odd rot"); return [z[1], z[0] / 2]; };
const rot45 = p => [divr2(sub(p[0], p[1])), divr2(add(p[0], p[1]))];
const mirror = p => [scale(p[0], -1), p[1]];
// Integer direction of an edge vector in one of the eight directions.
const dirOf = w => [q(sign(w[0])), q(sign(w[1]))];

// Pieces in eighth units (the small triangle's leg is 8).
const U = 8;
const NAMES = ["L1", "L2", "M", "S1", "S2", "Q", "P"];
const GLYPHS = ["L", "l", "M", "S", "s", "Q", "P"];
const R2 = [0, 8];
const SHAPES = {
  L: [[q(0), q(0)], [q(16), q(0)], [q(0), q(16)]],
  M: [[q(0), q(0)], [R2, q(0)], [q(0), R2]],
  S: [[q(0), q(0)], [q(8), q(0)], [q(0), q(8)]],
  Q: [[q(0), q(0)], [q(8), q(0)], [q(8), q(8)], [q(0), q(8)]],
  P: [[q(0), q(0)], [q(8), q(0)], [q(16), q(8)], [q(8), q(8)]],
};
const KIND = ["L", "L", "M", "S", "S", "Q", "P"];
const STEPS = [[q(8), q(0)], [[0, 4], [0, 4]], [q(0), q(8)], [[0, -4], [0, 4]], [q(-8), q(0)], [[0, -4], [0, -4]], [q(0), q(-8)], [[0, 4], [0, -4]]];
function corners(kind, pose) {
  let pts = SHAPES[kind];
  if (pose.flip) pts = pts.map(mirror).reverse();
  for (let k = 0; k < pose.rot; k++) pts = pts.map(rot45);
  return pts.map(p => padd(p, pose.at));
}
const pieceCorners = (i, pose) => corners(KIND[i], pose);
// Twice the signed area.
function area2(poly) {
  let s = q(0);
  for (let i = 0; i < poly.length; i++) s = add(s, cross(poly[i], poly[(i + 1) % poly.length]));
  return s;
}
// Convex clip keeping, for every vertex, the line (point, direction) of the edge arriving at it.
function withLines(poly) {
  const n = poly.length;
  return poly.map((v, i) => { const prev = poly[(i + n - 1) % n]; return { v, p: prev, d: dirOf(psub(v, prev)) }; });
}
function meet(lp, ld, cq, cd) {
  const den = cross(ld, cd)[0];
  const num = cross(psub(cq, lp), cd);
  const t = den === 1 ? num : den === -1 ? scale(num, -1) : den === 2 ? half(num) : scale(half(num), -1);
  return padd(lp, [mul(t, ld[0]), mul(t, ld[1])]);
}
function clipBy(subject, cq, cd) {
  const out = [];
  const n = subject.length;
  const inside = x => sign(cross(cd, psub(x, cq))) >= 0;
  for (let i = 0; i < n; i++) {
    const cur = subject[i], nxt = subject[(i + 1) % n];
    const ci = inside(cur.v), ni = inside(nxt.v);
    if (ci && ni) out.push(nxt);
    else if (ci && !ni) out.push({ v: meet(nxt.p, nxt.d, cq, cd), p: nxt.p, d: nxt.d });
    else if (!ci && ni) { out.push({ v: meet(nxt.p, nxt.d, cq, cd), p: cq, d: cd }); out.push(nxt); }
  }
  return out;
}
function overlap2(a, b) {
  let s = withLines(a);
  for (let i = 0; i < b.length && s.length > 0; i++) s = clipBy(s, b[i], dirOf(psub(b[(i + 1) % b.length], b[i])));
  return s.length < 3 ? q(0) : area2(s.map(x => x.v));
}
// Whether two polygons share a stretch of edge.
function touches(a, b) {
  for (let i = 0; i < a.length; i++) {
    const a1 = a[i], b1 = a[(i + 1) % a.length], d = dirOf(psub(b1, a1));
    for (let j = 0; j < b.length; j++) {
      const a2 = b[j], b2 = b[(j + 1) % b.length], e = dirOf(psub(b2, a2));
      if (!(e[0][0] === -d[0][0] && e[1][0] === -d[1][0])) continue;
      if (!isZero(cross(d, psub(a2, a1)))) continue;
      const dot = v => add(mul(d[0], v[0]), mul(d[1], v[1]));
      const s1 = dot(psub(b1, a1)), sa = dot(psub(a2, a1)), sb = dot(psub(b2, a1));
      // b's edge runs backwards along d, from sa down to sb.
      const lo = sign(sb) > 0 ? sb : q(0), hi = sign(sub(s1, sa)) < 0 ? s1 : sa;
      if (sign(sub(hi, lo)) > 0) return true;
    }
  }
  return false;
}
const connected = polys => {
  let reach = [0];
  for (let pass = 0; pass < polys.length; pass++)
    reach = polys.map((_, i) => i).filter(i => reach.includes(i) || reach.some(j => touches(polys[i], polys[j])));
  return reach.length === polys.length;
};

// Board: 20 by 11 units.
const W = 20 * U, H = 11 * U;
const fits = poly => poly.every(([x, y]) => sign(x) >= 0 && sign(sub(q(W), x)) >= 0 && sign(y) >= 0 && sign(sub(q(H), y)) >= 0);
const pt = (x, y) => [q(x), q(y)];
const at = (x, y) => pt(U * x, U * y);
const floorDiv = (a, b) => Math.floor(a / b);
// The classic square, as a diamond, placed well away from the origin so
// generation stays in positive numbers.
const SQUARE = [
  { rot: 4, flip: 0, at: at(14, 14) }, { rot: 2, flip: 0, at: at(14, 14) }, { rot: 3, flip: 0, at: at(16, 14) },
  { rot: 6, flip: 0, at: at(14, 13) }, { rot: 0, flip: 0, at: at(14, 14) }, { rot: 0, flip: 0, at: at(14, 13) }, { rot: 2, flip: 0, at: at(15, 14) },
];
const TRAY = [
  { rot: 0, flip: 0, at: at(11, 7) }, { rot: 0, flip: 0, at: at(14, 7) }, { rot: 1, flip: 0, at: at(18, 7) },
  { rot: 0, flip: 0, at: at(11, 2) }, { rot: 0, flip: 0, at: at(13, 2) }, { rot: 0, flip: 0, at: at(15, 2) }, { rot: 0, flip: 0, at: at(17, 2) },
];
const bounds = polys => {
  const fl = polys.flat().map(p => [qfloor(p[0]), qfloor(p[1])]);
  return { x0: Math.min(...fl.map(p => p[0])), y0: Math.min(...fl.map(p => p[1])), x1: Math.max(...fl.map(p => p[0])), y1: Math.max(...fl.map(p => p[1])) };
};
const shapesOf = poses => poses.map((p, i) => pieceCorners(i, p));
// Seeded silhouette: the square with pieces moved to touch the rest, then turned and flipped as a whole.
function silhouette(puzzle) {
  let r = BigInt.asUintN(64, BigInt(puzzle)) ^ 7046029254386353131n;
  const roll = n => { r = xs(r); return Number(r % BigInt(n)); };
  let poses = SQUARE;
  for (let step = 0; step < 8; step++) {
    const i = roll(7);
    for (let tries = 0; tries < 24; tries++) {
      const b = bounds(shapesOf(poses));
      const kind = KIND[i];
      const rot = kind === "M" ? 2 * roll(4) + 1 : 2 * roll(4);
      const flip = kind === "P" ? roll(2) : 0;
      const ux = floorDiv(b.x0, U), uy = floorDiv(b.y0, U);
      const x = ux - 2 + roll(floorDiv(b.x1, U) - ux + 5), y = uy - 2 + roll(floorDiv(b.y1, U) - uy + 5);
      const pose = { rot, flip, at: at(x, y) };
      const next = poses.map((p, k) => (k === i ? pose : p));
      const polys = shapesOf(next);
      const nb = bounds(polys);
      if (nb.x1 - nb.x0 > 6 * U || nb.y1 - nb.y0 > 6 * U) continue;
      if (polys.some((p, k) => k !== i && !isZero(overlap2(polys[i], p)))) continue;
      if (!connected(polys)) continue;
      poses = next;
      break;
    }
  }
  const g = roll(8), gf = roll(2);
  const turn = p => { let v = gf ? mirror(p) : p; for (let k = 0; k < g; k++) v = rot45(v); return v; };
  poses = poses.map(p => ({ rot: (g + (gf ? 8 - p.rot : p.rot)) % 8, flip: p.flip ^ gf, at: turn(p.at) }));
  const b = bounds(shapesOf(poses));
  const dx = U - U * floorDiv(b.x0, U), dy = U - U * floorDiv(b.y0, U);
  return poses.map(p => ({ ...p, at: padd(p.at, pt(dx, dy)) }));
}

const HELP = "L1 L2 M S1 S2 Q P, then e/ne/n/nw/w/sw/s/se [1-12], turn [cw], or flip; hint, new, reset";
function newPuzzle(seed, puzzle) {
  const target = silhouette(puzzle);
  return { seed: BigInt(seed), puzzle: BigInt.asUintN(64, BigInt(puzzle)), target, poses: TRAY, moves: 0, hints: 0, solved: false, message: "Fit all seven pieces into the outline.", history: [] };
}
const init = seed => newPuzzle(seed, seed);
const same = (a, b) => a.rot === b.rot && a.flip === b.flip && JSON.stringify(a.at) === JSON.stringify(b.at);
function progress(m) {
  const mine = shapesOf(m.poses), goal = shapesOf(m.target);
  const inside = mine.filter(p => { const s = goal.reduce((acc, g) => add(acc, overlap2(p, g)), q(0)); return isZero(sub(s, area2(p))); }).length;
  let overlaps = 0;
  for (let i = 0; i < 7; i++) for (let j = i + 1; j < 7; j++) if (!isZero(overlap2(mine[i], mine[j]))) overlaps++;
  return { inside, overlaps };
}
const DIRS = { e: 0, right: 0, ne: 1, n: 2, up: 2, nw: 3, w: 4, left: 4, sw: 5, s: 6, down: 6, se: 7 };
const DIR_NAMES = ["e", "ne", "n", "nw", "w", "sw", "s", "se"];
function parse(raw) {
  if (Buffer.byteLength(raw) > 200) return null;
  const a = raw.replace(/[A-Z]/g, c => c.toLowerCase()).split(" ").filter(x => x !== "");
  if (a.length === 1 && ["hint", "new", "reset"].includes(a[0])) return { k: a[0] };
  const piece = NAMES.findIndex(n => n.toLowerCase() === a[0]);
  if (piece < 0 || a.length < 2 || a.length > 3) return null;
  if (a[1] === "flip" && a.length === 2) return { k: "flip", piece };
  if (a[1] === "turn" && (a.length === 2 || a[2] === "ccw")) return { k: "turn", piece, by: 1 };
  if (a[1] === "turn" && a[2] === "cw") return { k: "turn", piece, by: 7 };
  if (Object.hasOwn(DIRS, a[1])) {
    const n = a.length === 3 ? (/^[0-9]{1,2}$/.test(a[2]) ? Number(a[2]) : 0) : 1;
    if (n < 1 || n > 12) return null;
    return { k: "move", piece, dir: DIRS[a[1]], n };
  }
  return null;
}
function canonical(c) {
  switch (c.k) {
    case "move": return `${NAMES[c.piece]} ${DIR_NAMES[c.dir]}${c.n > 1 ? " " + c.n : ""}`;
    case "turn": return `${NAMES[c.piece]} turn${c.by === 7 ? " cw" : ""}`;
    case "flip": return `${NAMES[c.piece]} flip`;
    default: return c.k;
  }
}
function settle(m, poses, message) {
  const moved = { ...m, poses, moves: m.moves + 1, message };
  const p = progress(moved);
  return p.inside === 7 && p.overlaps === 0 ? { ...moved, solved: true, message: `Solved in ${moved.moves} moves${m.hints ? ` with ${m.hints} hint${m.hints === 1 ? "" : "s"}` : ""}.` } : moved;
}
function applyCmd(m, c) {
  if (c.k === "reset") return init(m.seed);
  if (c.k === "new") return newPuzzle(m.seed, xs(m.puzzle));
  if (m.solved) return null;
  if (c.k === "hint") {
    const i = m.poses.findIndex((p, k) => !same(p, m.target[k]));
    if (i < 0) return null;
    return settle({ ...m, hints: m.hints + 1 }, m.poses.map((p, k) => (k === i ? m.target[i] : p)), `Hint: ${NAMES[i]} is in place.`);
  }
  const old = m.poses[c.piece];
  let pose;
  if (c.k === "flip") pose = { ...old, flip: old.flip ^ 1 };
  else if (c.k === "turn") pose = { ...old, rot: (old.rot + c.by) % 8 };
  else { let at = old.at; for (let k = 0; k < c.n; k++) at = padd(at, STEPS[c.dir]); pose = { ...old, at }; }
  if (!fits(pieceCorners(c.piece, pose))) return null;
  const verb = c.k === "flip" ? "flipped" : c.k === "turn" ? "turned" : "moved";
  return settle(m, m.poses.map((p, k) => (k === c.piece ? pose : p)), `${NAMES[c.piece]} ${verb}.`);
}
function apply(m, raw) {
  const c = parse(raw); if (!c) return null;
  const next = applyCmd(m, c); if (!next) return null;
  if (c.k === "reset") return next;
  return { ...next, history: [...m.history, canonical(c)] };
}
const inPoly = (poly, x, y) => poly.every((a, i) => sign(cross(psub(poly[(i + 1) % poly.length], a), psub(pt(x, y), a))) >= 0);
// One character per quarter unit across and half a unit down, sampled at points that never lie on an edge.
function boardLines(m) {
  const mine = shapesOf(m.poses), goal = shapesOf(m.target), lines = [];
  for (let r = H / 4 - 1; r >= 0; r--) {
    let row = "";
    for (let c = 0; c < W / 2; c++) {
      const x = 2 * c + 1, y = 4 * r + 2;
      const k = mine.findIndex(p => inPoly(p, x, y));
      row += k >= 0 ? GLYPHS[k] : goal.some(p => inPoly(p, x, y)) ? "." : " ";
    }
    lines.push(row.replace(/ +$/, ""));
  }
  return lines;
}
function view(m) {
  const p = progress(m);
  const state = m.solved ? "solved" : "playing";
  return [
    `TANGRAM  seed=${m.seed}  puzzle ${m.puzzle}  ${state}`,
    ...boardLines(m),
    `Inside the outline ${p.inside}/7 · Overlaps ${p.overlaps} · Moves ${m.moves} · Hints ${m.hints}`,
    m.message,
    HELP,
  ].join("\n");
}
const enc = x => [BigInt.asUintN(64, BigInt(x[0])), BigInt.asUintN(64, BigInt(x[1]))];
function hash(m) {
  const poseWords = ps => ps.flatMap(p => [BigInt(p.rot), BigInt(p.flip), ...enc(p.at[0]), ...enc(p.at[1])]);
  const words = [...poseWords(m.poses), 999n, ...poseWords(m.target), BigInt(m.moves), BigInt(m.hints), m.solved ? 1n : 0n];
  return words.reduce((h, w) => xs(h ^ w), xs(m.puzzle ^ 6364136223846793005n));
}
const qtext = x => (x[1] === 0 ? `${x[0]}` : x[0] === 0 ? `${x[1]}r2` : `${x[0]}${x[1] > 0 ? "+" : ""}${x[1]}r2`);
const poseText = (i, p) => `${NAMES[i]} turn ${p.rot} flip ${p.flip} at ${qtext(p.at[0])},${qtext(p.at[1])}`;
function rec(m) {
  const p = progress(m);
  return {
    app_id: "tangram", seed: Number(m.seed), puzzle: m.puzzle.toString(), pieces: m.poses.map((x, i) => poseText(i, x)),
    inside: p.inside, overlaps: p.overlaps, moves: m.moves, hints: m.hints, solved: m.solved, message: m.message,
    view_board: boardLines(m).join("\n"), hash: hash(m).toString(), history_length: m.history.length,
  };
}

// Single-step commands that carry piece `from` to the target pose of piece `to`,
// taking whichever remaining step still fits on the board.
function route(m, from, to) {
  const name = NAMES[from], t = m.target[to], o = m.poses[from];
  const dx = [t.at[0][0] - o.at[0][0], t.at[0][1] - o.at[0][1]], dy = [t.at[1][0] - o.at[1][0], t.at[1][1] - o.at[1][1]];
  const u = dx[1] / 4, v = dy[1] / 4, pr = (u + v) / 2, sq = (u - v) / 2, ex = dx[0] / 8, ey = dy[0] / 8;
  const left = {};
  const need = (d, n) => { if (n) left[d] = n; };
  need(pr >= 0 ? "ne" : "sw", Math.abs(pr)); need(sq >= 0 ? "se" : "nw", Math.abs(sq));
  need(ex >= 0 ? "e" : "w", Math.abs(ex)); need(ey >= 0 ? "n" : "s", Math.abs(ey));
  let flip = t.flip !== o.flip, turns = (t.rot - o.rot + 8) % 8;
  const out = [];
  let cur = m;
  for (let guard = 0; guard < 200; guard++) {
    const options = [...(flip ? [`${name} flip`] : []), ...(turns ? [`${name} turn`] : []), ...Object.keys(left).map(d => `${name} ${d}`)];
    if (!options.length) break;
    const c = options.find(c => apply(cur, c));
    if (!c) throw new Error(`stuck moving ${name}`);
    cur = apply(cur, c); out.push(c);
    if (c.endsWith("flip")) flip = false; else if (c.endsWith("turn")) turns--; else { const d = c.split(" ")[1]; if (!--left[d]) delete left[d]; }
  }
  return { cmds: out, model: cur };
}
function solveSwapped(m) {
  let cur = m; const cmds = [];
  for (const [a, b] of [[0, 1], [1, 0], [2, 2], [3, 4], [4, 3], [5, 5], [6, 6]]) { const r = route(cur, a, b); cur = r.model; cmds.push(...r.cmds); }
  return { cmds, model: cur };
}

let checked = 0;
function agree(app, ref, label) {
  const got = app.records(), want = rec(ref);
  for (const key of Object.keys(want)) assert.deepEqual(got[key], want[key], `${label}: ${key}`);
  assert.equal(got.app_result.outcome, ref.solved ? "finished" : "in_progress", `${label}: outcome`);
  checked++;
}
async function drive(app, ref, commands, label) {
  for (const cmd of commands) {
    const before = app.snapshot();
    app.update(1, cmd);
    const next = apply(ref, cmd);
    if (next) ref = next;
    else assert.equal(app.snapshot(), before, `${label}: rejected ${cmd} changed state`);
    agree(app, ref, `${label} after ${cmd}`);
  }
  return ref;
}

const VERBS = ["e", "ne", "n", "nw", "w", "sw", "s", "se", "up", "down", "left", "right", "turn", "turn cw", "turn ccw", "flip"];
const NOISE = ["", "fly", "L3 e", "L1", "L1 e 0", "L1 e 13", "hint now", "q turn left", "P s 3 4", "L1 constructor"];
for (const seed of [0, 1, 7, 42, 2026]) {
  // A seeded random session of moves, turns, flips, hints and noise.
  const app = await WebWasmApp.instantiate(bytes, BigInt(seed));
  let ref = init(seed);
  agree(app, ref, `seed ${seed} start`);
  assert.equal(app.view(), view(ref), `seed ${seed}: view`);
  let r = BigInt(seed) + 77n;
  const script = [];
  for (let k = 0; k < 60; k++) {
    r = xs(r);
    const kind = Number((r >> 20n) % 20n), piece = NAMES[Number(r % 7n)], verb = VERBS[Number((r >> 8n) % 16n)];
    const count = 1 + Number((r >> 30n) % 4n);
    if (kind === 0) script.push("hint");
    else if (kind === 1) script.push(NOISE[Number((r >> 40n) % 10n)]);
    else if (kind < 8 && !verb.startsWith("turn") && verb !== "flip") script.push(`${piece.toLowerCase()} ${verb} ${count}`);
    else script.push(`${piece} ${verb}`);
  }
  ref = await drive(app, ref, script, `seed ${seed}`);
  assert.equal(app.view(), view(ref), `seed ${seed}: view after play`);
  const saved = app.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 5n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(), saved, `seed ${seed}: snapshot round trip`);
  assert.equal(resumed.view(), app.view(), `seed ${seed}: restored view`);

  // Hints finish the puzzle, after which only new and reset are taken.
  ref = await drive(app, ref, Array(7).fill("hint"), `seed ${seed} hints`);
  assert.equal(app.records().solved, true, `seed ${seed}: hints solve`);
  const done = app.snapshot();
  app.update(1, "hint");
  app.update(1, "L1 e");
  assert.equal(app.snapshot(), done, `seed ${seed}: a solved puzzle must not change`);

  // Playing it by hand with the two large and the two small triangles
  // swapped is just as good a solution.
  const fresh = await WebWasmApp.instantiate(bytes, BigInt(seed));
  const { cmds, model } = solveSwapped(init(seed));
  assert.equal(model.solved, true, `seed ${seed}: the swapped route solves`);
  await drive(fresh, init(seed), cmds, `seed ${seed} by hand`);
  assert.equal(fresh.records().hints, 0, `seed ${seed}: no hints used`);
  assert.equal(fresh.records().solved, true, `seed ${seed}: solved by hand`);
}

// A new puzzle, reset and illegal input.
const app = await WebWasmApp.instantiate(bytes, 9n);
await drive(app, init(9), ["L1 w 2", "new", "hint", "new", "reset", "Q n"], "new and reset");
const quiet = await WebWasmApp.instantiate(bytes, 3n);
for (const bad of [...NOISE, "L1 up up", "L1 flip x", "L1 e x", "P s 3", "x".repeat(201)]) {
  const before = quiet.snapshot();
  quiet.update(1, bad);
  assert.equal(quiet.snapshot(), before, `illegal command changed state: ${bad}`);
}
assert.ok(quiet.view().startsWith("TANGRAM  seed=3"));
console.log(`Tangram web WASM matched the reference after ${checked} checks across 5 seeds`);
