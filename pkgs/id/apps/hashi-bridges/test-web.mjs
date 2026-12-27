// Usage: node pkgs/id/apps/hashi-bridges/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the seeded island network, the
// bridge, selection, hint, mistake, move-budget and level rules must match the
// browser WASM numbers, bridges, counters, messages, view and hash after every
// command; setting the hidden bridges must win; and the records never reveal them.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/hashi-bridges-web.wasm", import.meta.url));

// --- reference network ---
const N = 7, CELLS = 49, NONE = 49;
const M64 = (1n << 64n) - 1n;
const xs = s => { if (s === 0n) s = 88172645463325252n; let a = s ^ ((s << 13n) & M64); let b = a ^ (a >> 7n); return b ^ ((b << 17n) & M64); };
const DX = [1, 0, -1, 0], DY = [0, 1, 0, -1];
// The cells from c stepping len times in dir, or null when it leaves the grid.
function path(c, dir, len) {
  const out = []; let x = c % N, y = Math.floor(c / N);
  for (let i = 0; i < len; i++) { x += DX[dir]; y += DY[dir]; if (x < 0 || x >= N || y < 0 || y >= N) return null; out.push(y * N + x); }
  return out;
}
// The nearest island right of (dir 0) or below (dir 1) c, or NONE.
function next(isl, c, dir) {
  let x = c % N, y = Math.floor(c / N);
  for (;;) { x += DX[dir]; y += DY[dir]; if (x >= N || y >= N) return NONE; if (isl[y * N + x]) return y * N + x; }
}
const between = (a, b, dir) => { const out = []; for (let k = a + (dir === 0 ? 1 : N); k < b; k += dir === 0 ? 1 : N) out.push(k); return out; };
// 0 free, 1 under a horizontal bridge, 2 under a vertical one.
function occupied(isl, right, down) {
  const occ = Array(CELLS).fill(0);
  for (let c = 0; c < CELLS; c++) {
    if (!isl[c]) continue;
    if (right[c] > 0) for (const k of between(c, next(isl, c, 0), 0)) occ[k] = 1;
    if (down[c] > 0) for (const k of between(c, next(isl, c, 1), 1)) occ[k] = 2;
  }
  return occ;
}
function degrees(isl, right, down) {
  const deg = Array(CELLS).fill(0);
  for (let c = 0; c < CELLS; c++) {
    if (!isl[c]) continue;
    if (right[c] > 0) { deg[c] += right[c]; deg[next(isl, c, 0)] += right[c]; }
    if (down[c] > 0) { deg[c] += down[c]; deg[next(isl, c, 1)] += down[c]; }
  }
  return deg;
}
// How many separate pieces the islands form through bridges.
function pieces(isl, right, down) {
  const link = Array.from({ length: CELLS }, () => []);
  for (let c = 0; c < CELLS; c++) {
    if (!isl[c]) continue;
    for (const dir of [0, 1]) { const n = (dir === 0 ? right : down)[c]; if (n > 0) { const b = next(isl, c, dir); link[c].push(b); link[b].push(c); } }
  }
  const seen = Array(CELLS).fill(false); let p = 0;
  for (let c = 0; c < CELLS; c++) {
    if (!isl[c] || seen[c]) continue;
    p++; seen[c] = true; let f = [c];
    while (f.length) { const nx = []; for (const k of f) for (const n of link[k]) if (!seen[n]) { seen[n] = true; nx.push(n); } f = nx; }
  }
  return p;
}
function generate(puzzle) {
  let r = xs(BigInt.asUintN(64, BigInt(puzzle)) ^ 11400714819323198485n);
  const target = 8 + Number(r % 5n);
  const isl = Array(CELLS).fill(false), right = Array(CELLS).fill(0), down = Array(CELLS).fill(0);
  r = xs(r); isl[Number(r % 49n)] = true;
  let count = 1;
  for (let k = 0; k < 200; k++) {
    if (count >= target) continue;
    const list = isl.map((v, c) => (v ? c : -1)).filter(c => c >= 0);
    r = xs(r); const a = list[Number(r % BigInt(list.length))];
    r = xs(r); const dir = Number(r % 4n);
    r = xs(r); const len = 2 + Number(r % 4n);
    r = xs(r); const n = 1 + Number(r % 2n);
    const cells = path(a, dir, len);
    if (!cells) continue;
    const occ = occupied(isl, right, down);
    if (cells.some(c => isl[c] || occ[c] > 0)) continue;
    const b = cells[cells.length - 1];
    isl[b] = true; count++;
    if (dir === 0) right[a] = n; else if (dir === 1) down[a] = n; else if (dir === 2) right[b] = n; else down[b] = n;
  }
  for (let c = 0; c < CELLS; c++) {
    if (!isl[c]) continue;
    for (const dir of [0, 1]) {
      r = xs(r);
      const roll = Number(r % 6n);
      const nb = next(isl, c, dir);
      const have = (dir === 0 ? right : down)[c];
      if (roll >= 2 || nb === NONE || have > 0) continue;
      const occ = occupied(isl, right, down);
      if (between(c, nb, dir).some(k => occ[k] > 0)) continue;
      (dir === 0 ? right : down)[c] = roll + 1;
    }
  }
  const deg = degrees(isl, right, down);
  return { numbers: deg.map((d, c) => (isl[c] ? d : 0)), right, down };
}

// --- reference game ---
const cellName = c => String.fromCharCode(65 + Math.floor(c / N)) + (c % N + 1);
const HELP = "A1 then A5 (or a click on each) cycles a bridge · bridge A1 A5 2 · clear A1 A5 · select A1 · deselect · hint (-150, capped) · undo · restart (same puzzle, -100) · next (after solving) · new · reset";
const GOAL = "GOAL: every island gets exactly its number of bridges, bridges never cross, and all islands link into one network before the move budget runs out.";
const INTRO = "Join the islands with bridges in rows and columns, at most two between a pair and never crossing, so each island has its number of bridges and every island links up.";
const SOLVED_NOTE = "Already solved — type next for the next puzzle, restart to replay it, or new to skip ahead.";
const LOST_NOTE = "Out of moves — this puzzle is lost (grade F). Type restart to retry the same puzzle, new to skip it, or reset to start over.";
function puzzleModel(seed, puzzle) {
  const g = generate(puzzle);
  return { seed: BigInt(seed), puzzle: BigInt.asUintN(64, BigInt(puzzle)), numbers: g.numbers, answerRight: g.right, answerDown: g.down, right: Array(CELLS).fill(0), down: Array(CELLS).fill(0), selected: NONE, undo: [], moves: 0, hints: 0, mistakes: 0, banked: 0, level: 1, restarts: 0, lost: false, won: false, message: INTRO, history: [] };
}
const init = seed => puzzleModel(seed, seed);
const isl = m => m.numbers.map(v => v > 0);
const degreesOf = m => degrees(isl(m), m.right, m.down);
const islandCount = m => m.numbers.filter(v => v > 0).length;
const doneCount = m => { const d = degreesOf(m); return m.numbers.filter((v, c) => v > 0 && d[c] === v).length; };
const bridgeCount = m => m.right.reduce((a, b) => a + b, 0) + m.down.reduce((a, b) => a + b, 0);
const piecesOf = m => pieces(isl(m), m.right, m.down);
const solved = m => doneCount(m) === islandCount(m) && piecesOf(m) === 1;
// Live score from what the player can see, less hint, mistake and restart charges.
function score(m) {
  const deg = degreesOf(m);
  const progress = m.numbers.reduce((s, v, c) => (v === 0 ? s : s + Math.min(deg[c], v) * 10), 0);
  const earned = progress + doneCount(m) * 50 + (m.won ? 500 : 0), penalty = m.hints * 150 + m.mistakes * 25 + m.restarts * 100;
  return earned > penalty ? earned - penalty : 0;
}
const totalScore = m => m.banked + (m.won ? score(m) : 0);
const parSlots = m => [...m.answerRight, ...m.answerDown].filter(n => n > 0).length;
const moveBudget = m => parSlots(m) + (m.level >= 6 ? 4 : 16 - m.level * 2);
const hintCap = m => (m.level >= 6 ? 1 : m.level >= 3 ? 2 : 3);
const movesLeft = m => Math.max(0, moveBudget(m) - m.moves);
const maxScore = m => m.numbers.reduce((s, v) => s + v * 10, 0) + islandCount(m) * 50 + 500;
function grade(m) {
  const pct = maxScore(m) === 0 ? 0 : Math.floor((score(m) * 100) / maxScore(m));
  if (m.lost || !m.won) return "F";
  if (pct >= 90 && m.hints === 0 && m.mistakes === 0 && m.restarts === 0) return "S";
  return pct >= 85 ? "A" : pct >= 70 ? "B" : pct >= 55 ? "C" : pct >= 40 ? "D" : pct >= 25 ? "E" : "F";
}
// The bridge slot joining a and b, read from the lower-numbered one; to is NONE when they are not neighbours.
function slot(m, a, b) {
  const lo = Math.min(a, b), hi = Math.max(a, b), s = isl(m);
  if (lo === hi || !s[lo] || !s[hi]) return { from: lo, dir: 0, to: NONE };
  if (next(s, lo, 0) === hi && Math.floor(lo / N) === Math.floor(hi / N)) return { from: lo, dir: 0, to: hi };
  if (next(s, lo, 1) === hi) return { from: lo, dir: 1, to: hi };
  return { from: lo, dir: 0, to: NONE };
}
const bridgeAt = (m, sl) => (sl.dir === 0 ? m.right : m.down)[sl.from];
const word = n => (n === 0 ? "no bridge" : n === 1 ? "1 bridge" : "2 bridges");
const feedback = (m, text) => ({ ...m, message: `NOTICE: ${text}` });
const mistake = (m, text) => ({ ...m, mistakes: m.mistakes + 1, message: `ERROR: ${text}` });
const crossingBlocked = (m, sl) => { const occ = occupied(isl(m), m.right, m.down); return between(sl.from, sl.to, sl.dir).some(k => occ[k] > 0 && occ[k] !== sl.dir + 1); };
function setBridge(m, sl, n) {
  const old = bridgeAt(m, sl);
  if (m.won) return feedback(m, SOLVED_NOTE);
  if (m.lost) return feedback(m, LOST_NOTE);
  if (sl.to === NONE) return mistake(m, "Those islands are not neighbours, so no bridge can join them. (-25)");
  if (n > 2) return mistake(m, "A pair of islands takes at most 2 bridges. (-25)");
  if (n === old) return feedback(m, `${cellName(sl.from)} to ${cellName(sl.to)} already has ${word(n)}.`);
  if (n > 0 && crossingBlocked(m, sl)) return mistake(m, `${cellName(sl.from)} to ${cellName(sl.to)} would cross another bridge, so it was not placed. (-25)`);
  const right = m.right.slice(), down = m.down.slice();
  (sl.dir === 0 ? right : down)[sl.from] = n;
  const p = { ...m, right, down, selected: NONE, undo: [...m.undo, { from: sl.from, dir: sl.dir, n: old }], moves: m.moves + 1 };
  if (solved(p)) { const w = { ...p, won: true }; return { ...w, message: `NOTICE: Solved in ${p.moves} moves! Score ${score(w)} · Grade ${grade(w)}. Type next for the next puzzle.` }; }
  if (p.moves >= moveBudget(m)) return { ...p, lost: true, message: `ERROR: Out of moves (${moveBudget(m)} used) and the network is not solved — puzzle lost, grade F. Type restart to retry the same puzzle (-100), new to skip it, or reset.` };
  const deg = degreesOf(p), over = c => deg[c] > p.numbers[c];
  const warn = over(sl.from) ? ` Warning: ${cellName(sl.from)} now has ${deg[sl.from]} bridges, over its ${p.numbers[sl.from]}.`
    : over(sl.to) ? ` Warning: ${cellName(sl.to)} now has ${deg[sl.to]} bridges, over its ${p.numbers[sl.to]}.`
    : doneCount(p) === islandCount(p) ? ` Every island has its number, but the network is in ${piecesOf(p)} separate pieces — they must all link into one.` : "";
  return { ...p, message: `NOTICE: ${cellName(sl.from)} to ${cellName(sl.to)} now has ${word(n)}.${warn}` };
}
function choose(m, c) {
  if (m.won) return feedback(m, SOLVED_NOTE);
  if (m.lost) return feedback(m, LOST_NOTE);
  if (m.numbers[c] === 0) return feedback(m, `${cellName(c)} is open water — pick a numbered island.`);
  if (m.selected === c) return feedback(m, `${cellName(c)} is already selected.`);
  return { ...m, selected: c, message: `NOTICE: ${cellName(c)} selected.` };
}
function deselect(m) {
  if (m.won) return feedback(m, SOLVED_NOTE);
  if (m.lost) return feedback(m, LOST_NOTE);
  if (m.selected === NONE) return feedback(m, "Nothing is selected.");
  return { ...m, selected: NONE, message: "NOTICE: Selection cleared." };
}
function pick(m, c) {
  if (m.won) return feedback(m, SOLVED_NOTE);
  if (m.lost) return feedback(m, LOST_NOTE);
  if (m.selected === NONE) return choose(m, c);
  if (m.selected === c || m.numbers[c] === 0) return deselect(m);
  const sl = slot(m, m.selected, c);
  return sl.to === NONE ? choose(m, c) : setBridge(m, sl, (bridgeAt(m, sl) + 1) % 3);
}
// The first bridge in reading order that differs from the hidden network and can be set.
function findHint(m) {
  const s = isl(m);
  for (let c = 0; c < CELLS; c++) for (const dir of [0, 1]) {
    const nb = s[c] ? next(s, c, dir) : NONE;
    if (nb === NONE) continue;
    const sl = { from: c, dir, to: nb }, want = (dir === 0 ? m.answerRight : m.answerDown)[c];
    if (want === bridgeAt(m, sl) || (want > 0 && crossingBlocked(m, sl))) continue;
    return { ...sl, n: want };
  }
  return null;
}
function hint(m) {
  if (m.won) return feedback(m, SOLVED_NOTE);
  if (m.lost) return feedback(m, LOST_NOTE);
  if (m.hints >= hintCap(m)) return feedback(m, `Hint cap reached (${hintCap(m)} at level ${m.level}) — no charge, solve the rest yourself or restart.`);
  const f = findHint(m);
  if (!f) return feedback(m, "No hint can be placed without crossing a bridge you have — remove the crossing bridge first. No charge.");
  const ch = { ...setBridge(m, f, f.n), hints: m.hints + 1 };
  if (ch.won) return { ...ch, message: `NOTICE: Hint placed the last bridge. Solved in ${ch.moves} moves! Score ${score(ch)} · Grade ${grade(ch)}. Type next for the next puzzle.` };
  if (ch.lost) return ch;
  return { ...ch, message: `NOTICE: Hint (-150): ${cellName(f.from)} to ${cellName(f.to)} now has ${word(f.n)} in the hidden network. Score ${score(ch)}.` };
}
function dealNext(m, label) {
  const banked = totalScore(m);
  const dealt = { ...puzzleModel(m.seed, xs(m.puzzle)), banked, level: m.level + 1 };
  return { ...dealt, message: `NOTICE: ${label} Level ${dealt.level} · ${moveBudget(dealt)} moves (par ${parSlots(dealt)}) · hint cap ${hintCap(dealt)}. Banked total ${banked} points.` };
}
function parseCell(w) { if (w.length !== 2) return NONE; const r = w.charCodeAt(0) - 97, c = w.charCodeAt(1) - 49; return r >= 0 && r < N && c >= 0 && c < N ? r * N + c : NONE; }
function parse(raw) {
  if (Buffer.byteLength(raw) > 200) return { k: "invalid" };
  const text = raw.trim().replace(/[A-Z]/g, ch => ch.toLowerCase());
  const args = text.split(" ").filter(a => a !== "");
  if (text.startsWith("{")) return event(raw);
  const words = { "": "ignore", reset: "reset", new: "new", next: "next", hint: "hint", restart: "restart", mistake: "invalid", undo: "undo", deselect: "deselect" };
  if (Object.hasOwn(words, text)) return { k: words[text] };
  const cell = i => parseCell(args[i] ?? "");
  if (args.length === 1 && cell(0) !== NONE) return { k: "pick", cell: cell(0) };
  if (args.length === 2 && args[0] === "select" && cell(1) !== NONE) return { k: "choose", cell: cell(1) };
  if (args.length === 2 && cell(0) !== NONE && cell(1) !== NONE) return { k: "cycle", a: cell(0), b: cell(1) };
  if (args.length === 3 && args[0] === "clear" && cell(1) !== NONE && cell(2) !== NONE) return { k: "set", a: cell(1), b: cell(2), n: 0 };
  if (args.length === 4 && args[0] === "bridge" && cell(1) !== NONE && cell(2) !== NONE && /^[0-2]$/.test(args[3])) return { k: "set", a: cell(1), b: cell(2), n: Number(args[3]) };
  return { k: "invalid" };
}
function event(raw) {
  let d; try { d = JSON.parse(raw); } catch { return { k: "ignore" }; }
  if (!d || typeof d !== "object") return { k: "ignore" };
  const num = v => typeof v === "number" && Number.isInteger(v) && v >= 0;
  if (!(d.type === "pointer" && d.event === "release" && d.button === "primary" && d.is_click === true && num(d.x) && num(d.y))) return { k: "ignore" };
  const { x, y } = d;
  if (x >= 3 && y >= 1 && Math.floor((x - 3) / 3) < N && y - 1 < N) return { k: "pick", cell: (y - 1) * N + Math.floor((x - 3) / 3) };
  return { k: "ignore" };
}
const NOT_NEIGHBOURS = (a, b) => `${cellName(a)} and ${cellName(b)} are not neighbouring islands, so no bridge can join them. (-25)`;
function applyCmd(m, c) {
  switch (c.k) {
    case "reset": return init(m.seed);
    case "new": return dealNext(m, "New puzzle.");
    case "next": return m.won ? dealNext(m, "Next puzzle.") : feedback(m, m.lost ? LOST_NOTE : "Solve this puzzle first — or type new to skip it.");
    case "hint": return hint(m);
    case "restart":
      if (m.moves === 0 && m.hints === 0 && m.mistakes === 0 && !m.won && !m.lost) return feedback(m, "Already at the start of this puzzle — nothing to restart.");
      return { ...puzzleModel(m.seed, m.puzzle), banked: m.banked, level: m.level, restarts: m.restarts + 1, message: `NOTICE: Restarted the same puzzle at level ${m.level} (-100, banked total kept). ${moveBudget(m)} moves, hint cap ${hintCap(m)}.` };
    case "pick": return pick(m, c.cell);
    case "choose": return choose(m, c.cell);
    case "deselect": return deselect(m);
    case "cycle": case "set": {
      const sl = slot(m, c.a, c.b);
      if (sl.to === NONE && !m.won && !m.lost) return mistake(m, NOT_NEIGHBOURS(c.a, c.b));
      return setBridge(m, sl, c.k === "set" ? c.n : (bridgeAt(m, sl) + 1) % 3);
    }
    case "undo": {
      if (m.won) return feedback(m, SOLVED_NOTE);
      if (m.lost) return feedback(m, LOST_NOTE);
      if (!m.undo.length) return feedback(m, "Nothing to undo.");
      const e = m.undo[m.undo.length - 1];
      const right = m.right.slice(), down = m.down.slice();
      (e.dir === 0 ? right : down)[e.from] = e.n;
      const to = next(isl(m), e.from, e.dir);
      return { ...m, right, down, selected: NONE, undo: m.undo.slice(0, -1), message: `NOTICE: Undid the change to ${cellName(e.from)} to ${cellName(to)}. Hint and mistake charges stand.` };
    }
    case "invalid": return m.won ? feedback(m, SOLVED_NOTE) : m.lost ? feedback(m, LOST_NOTE) : mistake(m, "I don't understand that. Try a cell like A1, bridge A1 A5 2, hint, undo or next. (-25)");
    default: return m;
  }
}
const lastBridgeText = nx => {
  const e = nx.undo[nx.undo.length - 1];
  return `bridge ${cellName(e.from)} ${cellName(next(isl(nx), e.from, e.dir))} ${(e.dir === 0 ? nx.right : nx.down)[e.from]}`;
};
// What a command did, in a form that replays the same way from any selection.
function canonical(m, c, nx) {
  switch (c.k) {
    case "invalid": return "mistake";
    case "cycle": return nx.moves === m.moves ? `${cellName(c.a)} ${cellName(c.b)}` : lastBridgeText(nx);
    case "set": return nx.moves === m.moves ? `bridge ${cellName(c.a)} ${cellName(c.b)} ${c.n}` : lastBridgeText(nx);
    case "pick":
      if (nx.moves !== m.moves) return lastBridgeText(nx);
      if (nx.selected !== m.selected && nx.selected !== NONE) return `select ${cellName(nx.selected)}`;
      return nx.selected !== m.selected ? "deselect" : cellName(c.cell);
    case "choose": return `select ${cellName(c.cell)}`;
    default: return c.k;
  }
}
const same = (a, b) => JSON.stringify(a, (k, v) => (typeof v === "bigint" ? v.toString() : v)) === JSON.stringify(b, (k, v) => (typeof v === "bigint" ? v.toString() : v));
function update(m, raw) {
  const c = parse(raw), nx = applyCmd(m, c);
  if (same(nx, m)) return m;
  if (c.k === "reset") return nx;
  return { ...nx, history: [...m.history, canonical(m, c, nx)] };
}
function cellText(m, c, occ, deg) {
  const v = m.numbers[c];
  if (v > 0) {
    if (m.selected === c) return `[${v}]`;
    if (deg[c] > v) return `!${v}!`;
    if (deg[c] === v) return `(${v})`;
    return ` ${v} `;
  }
  if (occ[c] === 1) { const a = rowStart(m, c); return m.right[a] === 2 ? "===" : "---"; }
  if (occ[c] === 2) { const a = colStart(m, c); return m.down[a] === 2 ? " H " : " | "; }
  return " . ";
}
function rowStart(m, c) { let k = c; while (m.numbers[k] === 0) k--; return k; }
function colStart(m, c) { let k = c; while (m.numbers[k] === 0) k -= N; return k; }
function gridLines(m) {
  const occ = occupied(isl(m), m.right, m.down), deg = degreesOf(m);
  const cols = Array.from({ length: N }, (_, i) => i);
  const head = "   " + cols.map(i => "  " + (i + 1)).join("");
  return [head, ...cols.map(row => String.fromCharCode(65 + row) + "  " + cols.map(col => cellText(m, row * N + col, occ, deg)).join(""))];
}
function hash(m) {
  const words = [...m.right, ...m.down, m.selected, m.won ? 1 : 0];
  let h = xs(m.puzzle ^ 3935559000370003845n);
  for (const w of words) h = xs(h ^ BigInt(w));
  return h;
}
function status(m) {
  const total = m.banked > 0 || m.won ? ` · Total ${totalScore(m)}` : "", gradeText = m.won || m.lost ? ` · Grade ${grade(m)}` : "";
  return `Level ${m.level} · Islands done ${doneCount(m)}/${islandCount(m)} · Bridges ${bridgeCount(m)} · Pieces ${piecesOf(m)} · Moves ${m.moves}/${moveBudget(m)} · Score ${score(m)}${total}${gradeText}`;
}
const danger = m => `DANGER: level ${m.level} · ${movesLeft(m)} of ${moveBudget(m)} moves left (par ${parSlots(m)}) · hints ${m.hints}/${hintCap(m)} used · run out of moves and the puzzle is lost (grade F); restart keeps this puzzle for -100.`;
const buttons = m => `Buttons: ${m.won ? "[next] [restart] [new] [reset]" : m.lost ? "[restart] [new] [reset]" : m.selected !== NONE ? "[hint] [undo] [deselect] [restart] [new] [reset]" : "[hint] [undo] [restart] [new] [reset]"}`;
function view(m) {
  const title = `HASHI BRIDGES 7x7  seed=${m.seed}  puzzle ${m.puzzle}  ${m.won ? "solved" : m.lost ? "lost" : "solving"}`;
  return [title, ...gridLines(m), status(m), GOAL, danger(m), m.message, buttons(m), HELP].join("\n");
}
function solveCommands(m) {
  const s = isl(m), out = [];
  for (let c = 0; c < CELLS; c++) {
    if (m.answerRight[c] > 0) out.push(`bridge ${cellName(c)} ${cellName(next(s, c, 0))} ${m.answerRight[c]}`);
    if (m.answerDown[c] > 0) out.push(`bridge ${cellName(c)} ${cellName(next(s, c, 1))} ${m.answerDown[c]}`);
  }
  return out;
}
const play = (seed, cmds) => cmds.reduce((m, c) => update(m, c), init(seed));
const numberText = m => m.numbers.join("");
const answerText = m => m.answerRight.join("") + "/" + m.answerDown.join("");

function rec(m) {
  return {
    app_id: "hashi-bridges", seed: Number(m.seed), puzzle: m.puzzle.toString(),
    numbers: numberText(m), bridges: m.right.join("") + "/" + m.down.join(""), selected: m.selected === NONE ? "" : cellName(m.selected),
    islands: islandCount(m), islands_done: doneCount(m), bridge_count: bridgeCount(m), pieces: piecesOf(m),
    moves: m.moves, score: score(m), total_score: totalScore(m), hints: m.hints, mistakes: m.mistakes, won: m.won, lost: m.lost, level: m.level,
    move_budget: moveBudget(m), moves_left: movesLeft(m), hint_cap: hintCap(m), restarts: m.restarts, grade: m.won || m.lost ? grade(m) : "",
    message: m.message, board: gridLines(m).join("\n"), hash: hash(m).toString(), history_length: m.history.length,
  };
}

let checked = 0;
function agree(app, ref, label) {
  const got = app.records(), want = rec(ref);
  for (const key of Object.keys(want)) assert.deepEqual(got[key], want[key], `${label}: ${key}`);
  assert.equal(got.app_result.outcome, ref.won ? "won" : ref.lost ? "lost" : "in_progress", `${label}: outcome`);
  assert.equal(app.view(), view(ref), `${label}: view`);
  // The hidden network never appears in the public records unless the player's own bridges match it.
  if (want.bridges !== answerText(ref)) assert.ok(!JSON.stringify(got).includes(answerText(ref)), `${label}: network leaked`);
  checked++;
}
function step(app, ref, cmd, label) {
  const before = app.snapshot();
  app.update(1, cmd);
  const nx = update(ref, cmd);
  if (nx === ref) assert.equal(app.snapshot(), before, `${label}: ignored ${cmd} changed state`);
  agree(app, nx, `${label} after ${cmd}`);
  return nx;
}
async function drive(seed, commands, label) {
  const app = await WebWasmApp.instantiate(bytes, BigInt(seed));
  let ref = init(seed);
  agree(app, ref, `${label} start`);
  for (const cmd of commands) ref = step(app, ref, cmd, label);
  return { app, ref };
}

const click = (x, y) => JSON.stringify({ type: "pointer", event: "release", button: "primary", is_click: true, x, y });
for (const seed of [0, 1, 7, 42, 2026]) {
  // A seeded random session: picks, clicks, cycles, set counts, clears,
  // selection, undo and hints, usually running the puzzle out of moves.
  const start = init(seed);
  const islands = start.numbers.map((v, c) => (v > 0 ? c : -1)).filter(c => c >= 0);
  let r = BigInt(seed) + 99n;
  const script = [];
  for (let k = 0; k < 80; k++) {
    r = xs(r);
    const kind = Number(r % 11n), a = islands[Number((r >> 8n) % BigInt(islands.length))], b = islands[Number((r >> 20n) % BigInt(islands.length))];
    const cell = Number((r >> 32n) % 49n);
    const na = cellName(a).toLowerCase(), nb = cellName(b).toLowerCase();
    if (kind < 2) script.push(na);
    else if (kind === 2) script.push(`${na} ${nb}`);
    else if (kind === 3) script.push(`bridge ${na} ${nb} ${Number((r >> 40n) % 3n)}`);
    else if (kind === 4) script.push(`clear ${na} ${nb}`);
    else if (kind === 5) script.push(`select ${na}`);
    else if (kind === 6) script.push(k % 2 ? "deselect" : "undo");
    else if (kind === 7) script.push(cellName(cell).toLowerCase());
    else if (kind === 10) script.push(k % 3 ? "hint" : "next");
    else script.push(click(3 + 3 * ((kind === 8 ? a : cell) % 7) + Number((r >> 48n) % 3n), 1 + Math.floor((kind === 8 ? a : cell) / 7)));
  }
  const { app, ref } = await drive(seed, script, `seed ${seed}`);
  const saved = app.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 5n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(), saved, `seed ${seed}: snapshot round trip`);
  assert.equal(resumed.view(), app.view(), `seed ${seed}: restored view`);

  // Restarting the puzzle and setting the hidden bridges wins; then the bridges stay put.
  let cont = ref;
  for (const cmd of ["restart", ...solveCommands(ref)]) { cont = step(app, cont, cmd, `seed ${seed} solve`); resumed.update(1, cmd); }
  assert.equal(app.records().won, true, `seed ${seed}: the hidden network should win`);
  assert.equal(resumed.records().hash, app.records().hash, `seed ${seed}: restored game diverged`);
  const bridges = app.records().bridges;
  for (const cmd of ["undo", "a1", "deselect", "hint", islands.length > 1 ? `${cellName(islands[0])} ${cellName(islands[1])}` : "undo"]) cont = step(app, cont, cmd, `seed ${seed} solved`);
  assert.equal(app.records().bridges, bridges, `seed ${seed}: a solved grid must not change`);
  // Next banks the win into a harder level.
  cont = step(app, cont, "next", `seed ${seed} next`);
  assert.equal(app.records().level, cont.level, `seed ${seed}: next level`);
}

// Every one of 60 seeded networks solves by its hidden bridges, with numbers
// matching them, islands one to eight apart from crossings, and one piece.
for (let i = 0; i < 60; i++) {
  const s = i * 104729 + 5, m = init(s);
  const isl = m.numbers.map(v => v > 0);
  const deg = degrees(isl, m.answerRight, m.answerDown);
  assert.ok(m.numbers.every((v, c) => v === (isl[c] ? deg[c] : 0)) && m.numbers.every(v => v <= 8), `seed ${s} numbers should match the network`);
  assert.equal(pieces(isl, m.answerRight, m.answerDown), 1, `seed ${s} network should be one piece`);
  assert.ok(play(s, solveCommands(m)).won, `seed ${s} should solve`);
  checked++;
}

// New puzzles, reset, and refused or garbled input (each answers with a notice or a charge).
await drive(3, ["new", "a1", "new", "b2", "reset", "select c3"], "new and reset");
await drive(0, ["", "h1", "a8", "bridge", "bridge a1 a5 3", "bridge a1 a5", "clear a1 a5", "a1 a2", "a1 d3", "undo", "reset", "fly", "deselect", "select a2", "a2", "restart", "next", click(2, 1), click(40, 1), click(3, 9), click(3, 0)], "refused input");
const app = await WebWasmApp.instantiate(bytes, 0n);
assert.ok(app.view().includes("HASHI BRIDGES 7x7"));
console.log(`Hashi Bridges web WASM matched the reference after ${checked} checks across 5 seeds`);
