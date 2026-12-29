// Usage: node pkgs/id/apps/tangram/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the exact geometry (numbers
// a + b*sqrt(2) held as integer pairs), the seeded silhouette, convex clipping,
// the move rules, the board picture and the hash must match the browser WASM
// records after every command, with levels, the move budget, capped hints and
// debt. A hand-played route that swaps the matching pieces must count as
// solved, and snapshots must round trip.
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
function silhouette(puzzle, level) {
  let r = BigInt.asUintN(64, BigInt(puzzle)) ^ 7046029254386353131n;
  const roll = n => { r = xs(r); return Number(r % BigInt(n)); };
  let poses = SQUARE;
  // Higher levels move more pieces: 7 + level rounds (8 at level 1).
  for (let step = 0; step < 7 + level; step++) {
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

const HELP = "Send a Buttons command exactly as shown, or type: <piece> e/ne/n/nw/w/sw/s/se [1-12], <piece> turn [cw], <piece> flip, hint, undo, new, reset. A bare piece name focuses it; its one-step moves fill the second Buttons row.";
const MAX_HINTS = 3, MAX_LEVEL = 8, MAX_DEBT = 9999;
const budgetFor = l => (l <= 1 ? 36 : l >= MAX_LEVEL ? 22 : 38 - 2 * l);
const budget = m => budgetFor(m.level);
const addDebt = (d, c) => Math.min(MAX_DEBT, d + c);
const hintCharge = h => (h === 0 ? 50 : h === 1 ? 100 : 200);
const FIT = "Fit all seven pieces into the outline.";
function freshPuzzle(seed, puzzle, level, debt, history, message) {
  return { seed: BigInt(seed), puzzle: BigInt.asUintN(64, BigInt(puzzle)), target: silhouette(puzzle, level), poses: TRAY, moves: 0, hints: 0, solved: false, failed: false, level, debt, focus: 0, past: [], notice: "", message, history };
}
const init = seed => freshPuzzle(seed, seed, 1, 0, [], FIT);
const same = (a, b) => a.rot === b.rot && a.flip === b.flip && JSON.stringify(a.at) === JSON.stringify(b.at);
function progress(m) {
  const mine = shapesOf(m.poses), goal = shapesOf(m.target);
  const inside = mine.filter(p => { const s = goal.reduce((acc, g) => add(acc, overlap2(p, g)), q(0)); return isZero(sub(s, area2(p))); }).length;
  let overlaps = 0;
  for (let i = 0; i < 7; i++) for (let j = i + 1; j < 7; j++) if (!isZero(overlap2(mine[i], mine[j]))) overlaps++;
  return { inside, overlaps };
}
function grade(m) {
  if (m.failed) return "F";
  if (!m.solved) return "-";
  if (m.hints === 0 && m.moves <= 16 && m.debt === 0) return "S";
  if (m.hints <= 1 && m.moves <= 22 && m.debt < 50) return "A";
  if (m.hints <= 2 && m.moves <= 28 && m.debt < 150) return "B";
  if (m.hints <= MAX_HINTS && m.moves <= budget(m) && m.debt < 300) return "C";
  return "D";
}
function score(m) {
  const p = progress(m), bonus = m.level > 1 ? (m.level - 1) * 50 : 0;
  const base = p.inside * 100 + (m.solved ? 500 : 0) + bonus, penalty = p.overlaps * 25 + m.hints * 50 + m.debt;
  return base > penalty ? base - penalty : 0;
}
const movesLeft = m => Math.max(0, budget(m) - m.moves);
const over = m => m.solved || m.failed;
const started = m => m.moves > 0 || m.hints > 0 || m.past.length > 0;
const DIRS = { e: 0, right: 0, ne: 1, n: 2, up: 2, nw: 3, w: 4, left: 4, sw: 5, s: 6, down: 6, se: 7 };
const DIR_NAMES = ["e", "ne", "n", "nw", "w", "sw", "s", "se"];
function parse(raw) {
  if (Buffer.byteLength(raw) > 200) return { k: "invalid" };
  const a = raw.replace(/[A-Z]/g, c => c.toLowerCase()).replace(/\t/g, " ").split(" ").filter(x => x !== "");
  const n = a.length, piece = NAMES.findIndex(x => x.toLowerCase() === a[0]);
  if (n === 1 && a[0] === "hint") return { k: "hint" };
  if (n === 1 && a[0] === "undo") return { k: "undo" };
  if (n === 1 && (a[0] === "new" || a[0] === "next")) return { k: "new" };
  if (n === 1 && a[0] === "reset") return { k: "reset" };
  if (n === 1 && piece >= 0) return { k: "focus", piece };
  if (piece < 0 || n < 2 || n > 3) return { k: "invalid" };
  if (a[1] === "flip" && n === 2) return { k: "flip", piece };
  if (a[1] === "turn" && (n === 2 || a[2] === "ccw")) return { k: "turn", piece, by: 1 };
  if (a[1] === "turn" && a[2] === "cw") return { k: "turn", piece, by: 7 };
  if (Object.hasOwn(DIRS, a[1])) {
    const times = n === 3 ? (/^[0-9]{1,2}$/.test(a[2]) && Number(a[2]) >= 1 && Number(a[2]) <= 12 ? Number(a[2]) : 0) : 1;
    return times === 0 ? { k: "invalid" } : { k: "move", piece, dir: DIRS[a[1]], n: times };
  }
  return { k: "invalid" };
}
function canonical(c) {
  switch (c.k) {
    case "move": return `${NAMES[c.piece]} ${DIR_NAMES[c.dir]}${c.n > 1 ? " " + c.n : ""}`;
    case "turn": return `${NAMES[c.piece]} turn${c.by === 7 ? " cw" : ""}`;
    case "flip": return `${NAMES[c.piece]} flip`;
    case "focus": return NAMES[c.piece];
    default: return c.k;
  }
}
// A refusal changes only the notice; it costs nothing and is never taped.
const refuse = (m, notice) => ({ ...m, notice });
const record = (m, c) => ({ ...m, notice: "", history: [...m.history, canonical(c)] });
function settle(m, poses, message) {
  const moved = { ...m, poses, moves: m.moves + 1, message, notice: "", past: [...m.past, { poses: m.poses, moves: m.moves }] };
  const p = progress(moved);
  if (p.inside === 7 && p.overlaps === 0) {
    const done = { ...moved, solved: true, debt: Math.max(0, moved.debt - 40) };
    const tail = m.hints === 0 ? "" : m.hints === 1 ? " with 1 hint" : ` with ${m.hints} hints`;
    return { ...done, message: `Solved in ${moved.moves} moves${tail}. Grade ${grade(done)}.` };
  }
  if (moved.moves >= budget(m)) {
    const lost = { ...moved, failed: true, debt: addDebt(moved.debt, 50) };
    return { ...lost, message: `Out of moves (${budget(m)}) - puzzle lost. Grade F, debt now ${lost.debt}. [reset] retries this puzzle, [new] drops a level.` };
  }
  return moved;
}
const OVER = "ERROR: this puzzle is over - nothing changed. Use [new] or [reset].";
function step(m, c) {
  switch (c.k) {
    case "invalid": return refuse(m, `ERROR: unknown command - nothing changed. Send a Buttons command exactly as shown, e.g. [${NAMES[m.focus]} e] or [hint].`);
    case "reset": {
      if (!over(m) && !started(m)) return refuse(m, "ERROR: already at the start of this puzzle - nothing changed.");
      const charge = m.solved ? 60 : m.failed ? 10 : 20 + 10 * m.hints, debt = addDebt(m.debt, charge);
      return freshPuzzle(m.seed, m.puzzle, m.level, debt, [...m.history, "reset"], `Reset: same puzzle, same level, debt +${charge} (now ${debt}). ${FIT}`);
    }
    case "undo": {
      if (over(m)) return refuse(m, "ERROR: this puzzle is over - undo cannot reopen it. Use [new] or [reset].");
      if (!m.past.length) return refuse(m, "ERROR: nothing to undo - nothing changed.");
      const f = m.past[m.past.length - 1], debt = addDebt(m.debt, 15);
      return { ...m, poses: f.poses, moves: f.moves, past: m.past.slice(0, -1), debt, notice: "", message: `Undone. Debt +15 (now ${debt}); hints and debt are not refunded.`, history: [...m.history, "undo"] };
    }
    case "new": {
      const level = m.solved ? Math.min(MAX_LEVEL, m.level + 1) : m.failed ? Math.max(1, m.level - 1) : m.level;
      const debt = addDebt(m.debt, over(m) ? 0 : 60);
      const message = m.solved ? `Level ${level}: more scrambled silhouette, ${budgetFor(level)} moves. ${FIT}`
        : m.failed ? `Level ${level}: eased silhouette, ${budgetFor(level)} moves. ${FIT}` : `Skipped: debt +60 (now ${debt}), level unchanged. ${FIT}`;
      return freshPuzzle(m.seed, xs(m.puzzle), level, debt, [...m.history, "new"], message);
    }
    case "focus":
      if (over(m)) return refuse(m, OVER);
      if (c.piece === m.focus) return refuse(m, `ERROR: ${NAMES[c.piece]} is already focused - nothing changed.`);
      return { ...record(m, c), focus: c.piece, message: `Focused ${NAMES[c.piece]} - its moves are in the second Buttons row.` };
  }
  if (over(m)) return refuse(m, OVER);
  if (c.k === "hint") {
    if (m.hints >= MAX_HINTS) return refuse(m, `ERROR: hints exhausted (${MAX_HINTS}/${MAX_HINTS}) - nothing changed. Finish by hand, or [reset]/[new] at a debt cost.`);
    const i = m.poses.findIndex((p, k) => !same(p, m.target[k]));
    if (i < 0) return refuse(m, "ERROR: every piece already matches the outline - nothing changed.");
    const charge = hintCharge(m.hints);
    const hinted = { ...record(m, c), hints: m.hints + 1, debt: addDebt(m.debt, charge), focus: i };
    return settle(hinted, m.poses.map((p, k) => (k === i ? m.target[i] : p)), `Hint: ${NAMES[i]} is in place. Debt +${charge} (now ${hinted.debt}).`);
  }
  const old = m.poses[c.piece];
  let pose, verb;
  if (c.k === "flip") { pose = { ...old, flip: 1 - old.flip }; verb = "flipped"; }
  else if (c.k === "turn") { pose = { ...old, rot: (old.rot + c.by) % 8 }; verb = "turned"; }
  else { let at = old.at; for (let k = 0; k < c.n; k++) at = padd(at, STEPS[c.dir]); pose = { ...old, at }; verb = "moved"; }
  if (!fits(pieceCorners(c.piece, pose))) return refuse(m, `ERROR: ${canonical(c)} would leave the board - nothing changed, no move spent.`);
  return settle({ ...record(m, c), focus: c.piece }, m.poses.map((p, k) => (k === c.piece ? pose : p)), `${NAMES[c.piece]} ${verb}.`);
}
const update = (m, raw) => step(m, parse(raw));
// The next model, or null when the command is refused (only the notice changes).
function apply(m, raw) {
  const next = update(m, raw);
  return next.history === m.history && next.moves === m.moves && next.notice !== "" && next.poses === m.poses ? null : next;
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
const goalLine = m => `GOAL: fit all 7 pieces inside the outline with no overlaps within ${budget(m)} moves. Solve, then [new] raises the level; run out and [new] eases it. Hints, undo, reset and skipping all add debt.`;
function dangerLine(m) {
  const p = progress(m);
  if (m.failed) return `DANGER: out of moves - [reset] retries this puzzle (debt +10), [new] drops a level. Debt ${m.debt} carries either way.`;
  if (m.solved) return `DANGER: none - solved, grade ${grade(m)}. [new] raises the level; [reset] retrying for a better grade costs debt +60.`;
  if (movesLeft(m) <= 5) return `DANGER: ${movesLeft(m)} moves left before this puzzle is lost (grade F, debt +50).`;
  if (p.overlaps > 0) return `DANGER: ${p.overlaps} overlapping pair(s) - a solve needs zero overlaps, and each pair costs score.`;
  if (m.hints >= MAX_HINTS) return `DANGER: hints exhausted (${MAX_HINTS}/${MAX_HINTS}) - finish by hand, or pay debt to [reset]/[new].`;
  return `DANGER: none yet - [hint] costs escalating debt (50/100/200, max ${MAX_HINTS}), [undo] +15, skipping with [new] +60.`;
}
const row = cmds => `Buttons: ${cmds.map(c => `[${c}]`).join(" ")}`;
function buttons(m) {
  if (over(m)) return row(["new", "reset"]);
  const name = NAMES[m.focus], old = m.poses[m.focus], ok = pose => fits(pieceCorners(m.focus, pose));
  const controls = [...NAMES.filter(x => x !== name), ...(m.hints < MAX_HINTS ? ["hint"] : []), ...(m.past.length ? ["undo"] : []), "new", ...(started(m) ? ["reset"] : [])];
  const steps = DIR_NAMES.filter((_, d) => ok({ ...old, at: padd(old.at, STEPS[d]) })).map(d => `${name} ${d}`);
  const more = [...(ok({ ...old, rot: (old.rot + 1) % 8 }) ? [`${name} turn`] : []), ...(ok({ ...old, rot: (old.rot + 7) % 8 }) ? [`${name} turn cw`] : []), ...(ok({ ...old, flip: 1 - old.flip }) ? [`${name} flip`] : [])];
  return `${row(controls)}\n${row([...steps, ...more])}`;
}
function view(m) {
  const p = progress(m), state = m.solved ? "solved" : m.failed ? "failed" : "playing";
  return [
    `TANGRAM  Level ${m.level}  ${state}`, goalLine(m), ...boardLines(m),
    `Score ${score(m)} · Grade ${grade(m)} · Inside the outline ${p.inside}/7 · Overlaps ${p.overlaps} · Moves ${m.moves}/${budget(m)} · Hints ${m.hints}/${MAX_HINTS} · Debt ${m.debt} · Focus ${NAMES[m.focus]}`,
    m.message, ...(m.notice ? [m.notice] : []), dangerLine(m), buttons(m), HELP,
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
    app_id: "tangram", level: m.level, debt: m.debt, grade: grade(m), score: score(m), budget: budget(m), moves_left: movesLeft(m), focus: NAMES[m.focus],
    failed: m.failed, notice: m.notice, pieces: m.poses.map((x, i) => poseText(i, x)), inside: p.inside, overlaps: p.overlaps, moves: m.moves, hints: m.hints,
    solved: m.solved, message: m.message, view_board: boardLines(m).join("\n"), hash: hash(m).toString(), history_length: m.history.length,
  };
}

// The cheapest pose of piece `from` that covers exactly the outline of
// piece `to`: a symmetric piece has several (rot, flip, at) poses with one
// shape, so the route need not undo a flip the outline does not show.
const key = poly => poly.map(([x, y]) => `${x}:${y}`).sort().join(" ");
const lowest = poly => poly.reduce((best, p) => (sign(sub(p[0], best[0])) < 0 || (isZero(sub(p[0], best[0])) && sign(sub(p[1], best[1])) < 0) ? p : best));
function cheapestPose(m, from, to) {
  const o = m.poses[from], goal = pieceCorners(to, m.target[to]), want = key(goal), low = lowest(goal);
  let best = null;
  for (let rot = 0; rot < 8; rot++) for (let flip = 0; flip < 2; flip++) {
    const here = pieceCorners(from, { rot, flip, at: o.at }), shift = psub(low, lowest(here));
    const at = padd(o.at, shift);
    if (key(pieceCorners(from, { rot, flip, at })) !== want) continue;
    const plan = steps(o, { rot, flip, at });
    if (plan && (!best || plan.cost < best.cost)) best = plan;
  }
  return best;
}
// The flip, turns and runs that take pose o to pose t, or null when the
// offset is not a whole number of steps.
function steps(o, t) {
  const dx = [t.at[0][0] - o.at[0][0], t.at[0][1] - o.at[0][1]], dy = [t.at[1][0] - o.at[1][0], t.at[1][1] - o.at[1][1]];
  const u = dx[1] / 4, v = dy[1] / 4, pr = (u + v) / 2, sq = (u - v) / 2, ex = dx[0] / 8, ey = dy[0] / 8;
  if (![pr, sq, ex, ey].every(Number.isInteger)) return null;
  const left = {};
  const need = (d, n) => { if (n) left[d] = n; };
  need(pr >= 0 ? "ne" : "sw", Math.abs(pr)); need(sq >= 0 ? "se" : "nw", Math.abs(sq));
  need(ex >= 0 ? "e" : "w", Math.abs(ex)); need(ey >= 0 ? "n" : "s", Math.abs(ey));
  const flip = t.flip !== o.flip, raw = (t.rot - o.rot + 8) % 8, cw = raw > 4, turns = cw ? 8 - raw : raw;
  const cost = (flip ? 1 : 0) + turns + Object.values(left).reduce((c, n) => c + Math.ceil(n / 12), 0);
  return { left, flip, turns, cw, cost };
}
// Commands that carry piece `from` onto the outline of piece `to`, taking
// the longest run in each direction that still fits on the board.
function route(m, from, to) {
  const name = NAMES[from], plan = cheapestPose(m, from, to);
  if (!plan) throw new Error(`no pose of ${name} covers ${NAMES[to]}`);
  let { left, flip, turns } = plan;
  const out = [];
  let cur = m;
  for (let guard = 0; guard < 200 && !over(cur); guard++) {
    // Longest runs first, across every direction still owed.
    const runs = Object.keys(left).flatMap(d => Array.from({ length: Math.min(left[d], 12) }, (_, k) => [Math.min(left[d], 12) - k, d]))
      .sort((a, b) => b[0] - a[0]).map(([n, d]) => (n > 1 ? `${name} ${d} ${n}` : `${name} ${d}`));
    const options = [...(flip ? [`${name} flip`] : []), ...(turns ? [`${name} turn${plan.cw ? " cw" : ""}`] : []), ...runs];
    if (!options.length) break;
    const c = options.find(c => apply(cur, c));
    if (!c) throw new Error(`stuck moving ${name}`);
    cur = apply(cur, c); out.push(c);
    const w = c.split(" ");
    if (w[1] === "flip") flip = false; else if (w[1] === "turn") turns--; else { const n = Number(w[2] ?? 1); left[w[1]] -= n; if (!left[w[1]]) delete left[w[1]]; }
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
  assert.equal(got.app_result.outcome, ref.solved ? "finished" : ref.failed ? "failed" : "in_progress", `${label}: outcome`);
  // The seed and puzzle number would regenerate the outline, so neither is public.
  assert.ok(!("seed" in got) && !("puzzle" in got), `${label}: seed or puzzle leaked`);
  assert.equal(app.view(), view(ref), `${label}: view`);
  checked++;
}
// The notice rides in the snapshot; a refused command changes nothing else.
const settled = snap => { const { notice, ...rest } = JSON.parse(snap); return JSON.stringify(rest); };
async function drive(app, ref, commands, label) {
  for (const cmd of commands) {
    const before = settled(app.snapshot());
    app.update(1, cmd);
    const next = update(ref, cmd);
    if (!apply(ref, cmd)) assert.equal(settled(app.snapshot()), before, `${label}: refused ${cmd} changed state`);
    ref = next;
    agree(app, ref, `${label} after ${cmd}`);
  }
  return ref;
}

// Compare both view and records to the full polygon scan after each
// preview input, complete overlap, irrational displacement and hint.
const preview = await WebWasmApp.instantiate(bytes, 0n);
const after = await drive(preview, init(0), ["L1 w 3", "L1 turn", "P flip", "S2 w 2"], "preview");
assert.ok(preview.records().view_board.includes("S"));
assert.ok(!preview.records().view_board.includes("s"));
await drive(preview, after, ["M sw 2", "hint"], "rotated preview");

const VERBS = ["e", "ne", "n", "nw", "w", "sw", "s", "se", "up", "down", "left", "right", "turn", "turn cw", "turn ccw", "flip"];
const NOISE = ["", "fly", "L3 e", "L1 e 0", "L1 e 13", "hint now", "q turn left", "P s 3 4", "L1 constructor", "undo"];
let byHand = 0;
for (const seed of [0, 1, 7, 42, 2026]) {
  // A seeded random session of moves, turns, flips, focus, hints and noise;
  // it usually runs the 36-move budget out and loses the puzzle.
  const app = await WebWasmApp.instantiate(bytes, BigInt(seed));
  let ref = init(seed);
  agree(app, ref, `seed ${seed} start`);
  let r = BigInt(seed) + 77n;
  const script = [];
  for (let k = 0; k < 60; k++) {
    r = xs(r);
    const kind = Number((r >> 20n) % 20n), piece = NAMES[Number(r % 7n)], verb = VERBS[Number((r >> 8n) % 16n)];
    const count = 1 + Number((r >> 30n) % 4n);
    if (kind === 0) script.push("hint");
    else if (kind === 1) script.push(NOISE[Number((r >> 40n) % 10n)]);
    else if (kind === 2) script.push(piece);
    else if (kind < 8 && !verb.startsWith("turn") && verb !== "flip") script.push(`${piece.toLowerCase()} ${verb} ${count}`);
    else script.push(`${piece} ${verb}`);
  }
  ref = await drive(app, ref, script, `seed ${seed}`);
  const saved = app.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 5n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(), saved, `seed ${seed}: snapshot round trip`);
  assert.equal(resumed.view(), app.view(), `seed ${seed}: restored view`);

  // Reset to the same puzzle, then play it by hand with the two large and
  // the two small triangles swapped: just as good a solution.
  ref = await drive(app, ref, ["reset"], `seed ${seed} reset`);
  const { cmds, model } = solveSwapped(ref);
  ref = await drive(app, ref, cmds, `seed ${seed} by hand`);
  assert.equal(ref.solved, model.solved);
  if (ref.solved) {
    byHand++;
    assert.equal(app.records().hints, 0, `seed ${seed}: no hints used`);
    // A solved puzzle takes only new and reset; new raises the level.
    ref = await drive(app, ref, ["hint", "L1 e", "undo", "new"], `seed ${seed} solved`);
    assert.equal(app.records().level, 2, `seed ${seed}: new after a solve raises the level`);
  }
  // Hints are capped at three per puzzle, however they are spent.
  ref = await drive(app, ref, ["hint", "hint", "undo", "hint", "hint"], `seed ${seed} hints`);
  assert.ok(app.records().hints <= 3, `seed ${seed}: at most three hints`);
}
// An outline turned by an odd multiple of 45 degrees puts every piece an
// irrational offset away, which takes more commands than the 36-move budget
// allows without hints; seeds 0 and 1 are turned evenly and must solve.
assert.ok(byHand >= 2, `the swapped route should solve the evenly turned seeds by hand (${byHand} of 5)`);

// A new puzzle, reset and illegal input.
const app = await WebWasmApp.instantiate(bytes, 9n);
await drive(app, init(9), ["L1 w 2", "new", "hint", "new", "reset", "Q n", "reset"], "new and reset");
const quiet = await WebWasmApp.instantiate(bytes, 3n);
await drive(quiet, init(3), [...NOISE, "L1", "L1 up up", "L1 flip x", "L1 e x", "P s 3", "x".repeat(201), "reset"], "illegal input");
assert.equal(quiet.records().history_length, 0, "illegal input is never taped");
assert.ok(quiet.view().startsWith("TANGRAM  Level 1  playing"));
console.log(`Tangram web WASM matched the reference after ${checked} checks across 5 seeds, ${byHand} solved by hand`);
