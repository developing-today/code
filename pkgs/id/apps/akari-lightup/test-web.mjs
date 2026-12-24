// Usage: node pkgs/id/apps/akari-lightup/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the seeded walls, bulb lighting,
// wall numbers and the unique-answer solver must match the browser WASM walls,
// light, glare, messages and hash after every command; placing the hidden
// bulbs must win; and the public records must never reveal the answer.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/akari-lightup-web.wasm", import.meta.url));

// --- reference generator and solver ---
const N = 7, CELLS = 49;
const xs = s => { if (s === 0n) s = 88172645463325252n; const M=(1n<<64n)-1n; let a = s ^ ((s << 13n) & M); let b = a ^ (a >> 7n); return b ^ ((b << 17n) & M); };
const nbrs = c => { const x=c%N, y=Math.floor(c/N), o=[]; if (x<N-1) o.push(c+1); if (y<N-1) o.push(c+N); if (x>0) o.push(c-1); if (y>0) o.push(c-N); return o; };
// cells seen from c along the four rays until a wall (right, down, left, up)
function rays(black, c){ const out=[]; for (const [dx,dy] of [[1,0],[0,1],[-1,0],[0,-1]]){ let x=c%N+dx, y=Math.floor(c/N)+dy; while (x>=0&&y>=0&&x<N&&y<N&&!black[y*N+x]){ out.push(y*N+x); x+=dx; y+=dy; } } return out; }
function generate(puzzle){
  let r = BigInt.asUintN(64, BigInt(puzzle)) ^ 7046029254386353131n;
  // walls: each cell black with chance 1 in 5, mirrored for symmetry
  const black = Array(CELLS).fill(false);
  for (let c = 0; c <= 24; c++) { r = xs(r); if (r % 4n === 0n) { black[c] = true; black[48 - c] = true; } }
  // bulbs: walk the white cells in a shuffled order, lighting each dark one
  const order = []; for (let c=0;c<CELLS;c++) order.push(c);
  for (let i = CELLS - 1; i > 0; i--) { r = xs(r); const j = Number(r % BigInt(i + 1)); [order[i], order[j]] = [order[j], order[i]]; }
  const bulb = Array(CELLS).fill(false), lit = Array(CELLS).fill(false);
  for (const c of order) { if (black[c] || lit[c]) continue; bulb[c] = true; lit[c] = true; for (const k of rays(black, c)) lit[k] = true; }
  // every wall shows its count of neighbouring bulbs
  const clue = black.map((b, c) => b ? nbrs(c).filter(n => bulb[n]).length : -1);
  return { black, clue, bulb };
}
// count solutions up to two: decide white cells in index order, bulb first
function solutionCount(g){
  const white=[]; for(let c=0;c<CELLS;c++) if(!g.black[c]) white.push(c);
  const R = Array.from({length:CELLS},(_,c)=>g.black[c]?[]:rays(g.black,c));
  const feasible = (st, i) => {
    for(let c=0;c<CELLS;c++) if(g.black[c]){ const ns=nbrs(c).filter(x=>!g.black[x]); const b=ns.filter(x=>st[x]===1).length, u=ns.filter(x=>st[x]===0).length; if(b>g.clue[c]||b+u<g.clue[c]) return false; }
    for(let k=0;k<i;k++){ const c=white[k]; if(st[c]===2 && !R[c].some(x=>st[x]!==2)) return false; }
    return true;
  };
  function from(st, i, found){
    if (found >= 2) return found;
    if (i === white.length) return found + 1;
    const c = white[i];
    let withBulb = found;
    if (!R[c].some(x=>st[x]===1)) { const s1=st.slice(); s1[c]=1; if (feasible(s1,i+1)) withBulb = from(s1,i+1,found); }
    const s2=st.slice(); s2[c]=2;
    return feasible(s2,i+1) ? from(s2,i+1,withBulb) : withBulb;
  }
  return from(Array(CELLS).fill(0), 0, 0);
}
function uniquePuzzle(puzzle){ let p = BigInt.asUintN(64, BigInt(puzzle)); for (let k=0;;k++){ const g=generate(p); if (k>=39 || solutionCount(g)===1) return { ...g, number: p }; p = xs(p); } }

// --- reference game ---
const cellName = c => String.fromCharCode(65 + Math.floor(c / N)) + (c % N + 1);
const HELP = "bulb B3, mark B3 or clear B3 sets a cell, B3 alone toggles a bulb, undo, new, reset";
const INTRO = "Light every white cell: bulbs shine along rows and columns to the walls, never on another bulb, and each wall's number counts its bulbs.";
function puzzleModel(seed, puzzle) {
  const g = uniquePuzzle(puzzle);
  return { seed: BigInt(seed), puzzle: g.number, g, marks: Array(CELLS).fill(0), undo: [], moves: 0, won: false, message: INTRO, history: [] };
}
const init = seed => puzzleModel(seed, seed);
const R = m => (m._r ??= Array.from({ length: CELLS }, (_, c) => (m.g.black[c] ? [] : rays(m.g.black, c))));
const isBulb = (m, c) => m.marks[c] === 1;
const isLit = (m, c) => !m.g.black[c] && (isBulb(m, c) || R(m)[c].some(k => isBulb(m, k)));
const whiteCount = m => m.g.black.filter(b => !b).length;
const litCount = m => Array.from({ length: CELLS }, (_, c) => c).filter(c => isLit(m, c)).length;
const glares = (m, c) => isBulb(m, c) && R(m)[c].some(k => isBulb(m, k));
const glareCount = m => Array.from({ length: CELLS }, (_, c) => c).filter(c => glares(m, c)).length;
const wallCells = m => Array.from({ length: CELLS }, (_, c) => c).filter(c => m.g.black[c]);
const wallBulbs = (m, c) => nbrs(c).filter(n => isBulb(m, n)).length;
const wallsRight = m => wallCells(m).filter(c => wallBulbs(m, c) === m.g.clue[c]).length;
const solved = m => litCount(m) === whiteCount(m) && glareCount(m) === 0 && wallsRight(m) === wallCells(m).length;
const WORDS = ["clear", "bulb", "mark"];
function parseCell(w) { if (w.length !== 2) return -1; const r = w.charCodeAt(0) - 97, c = w.charCodeAt(1) - 49; return r >= 0 && r < N && c >= 0 && c < N ? r * N + c : -1; }
function parse(raw) {
  if (Buffer.byteLength(raw) > 200) return null;
  const text = raw.trim().replace(/[A-Z]/g, ch => ch.toLowerCase());
  const args = text.split(" ").filter(a => a !== "");
  if (text.startsWith("{")) return event(raw);
  if (text === "reset") return { k: "reset" };
  if (text === "new") return { k: "new" };
  if (text === "undo") return { k: "undo" };
  if (args.length === 1 && parseCell(args[0]) >= 0) return { k: "toggle", cell: parseCell(args[0]) };
  if (args.length === 2 && WORDS.includes(args[0]) && parseCell(args[1]) >= 0) return { k: "set", cell: parseCell(args[1]), mark: WORDS.indexOf(args[0]) };
  return null;
}
function event(raw) {
  let d; try { d = JSON.parse(raw); } catch { return null; }
  if (!d || typeof d !== "object") return null;
  const num = v => typeof v === "number" && Number.isInteger(v) && v >= 0;
  if (!(d.type === "pointer" && d.event === "release" && d.button === "primary" && d.is_click === true && num(d.x) && num(d.y))) return null;
  const { x, y } = d;
  if (x >= 4 && y >= 1 && Math.floor((x - 4) / 2) < N && y - 1 < N) return { k: "toggle", cell: (y - 1) * N + Math.floor((x - 4) / 2) };
  return null;
}
function setMark(m, cell, mark) {
  const old = m.marks[cell];
  if (m.won || m.g.black[cell] || old === mark) return null;
  const marks = m.marks.slice(); marks[cell] = mark;
  const p = { ...m, marks, undo: [...m.undo, { cell, mark: old }], moves: m.moves + 1 };
  if (solved(p)) return { ...p, won: true, message: `Solved in ${p.moves} moves.` };
  const name = cellName(cell);
  const msg = mark === 1 ? (glares(p, cell) ? `The bulb at ${name} shines on another bulb.` : `Bulb at ${name}.`) : mark === 2 ? `${name} is marked as no bulb.` : `Cleared ${name}.`;
  return { ...p, message: msg };
}
function applyCmd(m, cmd) {
  switch (cmd.k) {
    case "reset": return init(m.seed);
    case "new": return { ...puzzleModel(m.seed, xs(m.puzzle)), message: "New puzzle." };
    case "set": return setMark(m, cmd.cell, cmd.mark);
    case "toggle": return setMark(m, cmd.cell, m.marks[cmd.cell] === 1 ? 0 : 1);
    case "undo": { if (m.won || !m.undo.length) return null; const e = m.undo[m.undo.length - 1]; const marks = m.marks.slice(); marks[e.cell] = e.mark; return { ...m, marks, undo: m.undo.slice(0, -1), message: `Undid the change to ${cellName(e.cell)}.` }; }
  }
}
function canonical(cmd, next) {
  switch (cmd.k) {
    case "new": return "new";
    case "undo": return "undo";
    default: return `${WORDS[next.marks[cmd.cell]]} ${cellName(cmd.cell)}`;
  }
}
const plain = m => { const { _r, ...rest } = m; return rest; };
const same = (a, b) => JSON.stringify(plain(a), (k, v) => typeof v === "bigint" ? v.toString() : v) === JSON.stringify(plain(b), (k, v) => typeof v === "bigint" ? v.toString() : v);
function apply(m, raw) {
  const cmd = parse(raw); if (!cmd) return null;
  const next = applyCmd(m, cmd); if (!next) return null;
  if (cmd.k === "reset") return same(next, m) ? null : next;
  const out = { ...next, history: [...m.history, canonical(cmd, next)] }; delete out._r; return out;
}
function cellChar(m, c) {
  if (m.g.black[c]) return String(m.g.clue[c]);
  if (isBulb(m, c)) return glares(m, c) ? "!" : "@";
  if (m.marks[c] === 2) return "x";
  return isLit(m, c) ? "+" : ".";
}
function gridLines(m) {
  const head = "   " + Array.from({ length: N }, (_, i) => " " + (i + 1)).join("");
  const rows = Array.from({ length: N }, (_, r) => String.fromCharCode(65 + r) + "  " + Array.from({ length: N }, (_, c) => " " + cellChar(m, r * N + c)).join(""));
  return [head, ...rows];
}
function view(m) {
  const st = m.won ? "solved" : "solving";
  return [`AKARI 7x7  seed=${m.seed}  puzzle ${m.puzzle}  ${st}`, ...gridLines(m), `Lit ${litCount(m)}/${whiteCount(m)} · Glare ${glareCount(m)} · Walls right ${wallsRight(m)}/${wallCells(m).length} · Moves ${m.moves}`, m.message, HELP].join("\n");
}
function hash(m) {
  const words = [...m.marks, m.won ? 1 : 0];
  return words.reduce((h, w) => xs(h ^ BigInt(w)), xs(m.puzzle ^ 6364136223846793005n));
}
function rec(m) {
  return {
    app_id: "akari-lightup", seed: Number(m.seed), puzzle: m.puzzle.toString(),
    walls: wallCells(m).map(c => `${cellName(c)} ${m.g.clue[c]}`),
    cells: Array.from({ length: CELLS }, (_, c) => cellChar(m, c)).join(""),
    lit: litCount(m), white: whiteCount(m), glare: glareCount(m), walls_right: wallsRight(m),
    moves: m.moves, won: m.won, message: m.message, board: gridLines(m).join("\n"), hash: hash(m).toString(), history_length: m.history.length,
  };
}
let checked = 0;
function agree(app, ref, label) {
  const got = app.records(), want = rec(ref);
  for (const key of Object.keys(want)) assert.deepEqual(got[key], want[key], `${label}: ${key}`);
  assert.equal(got.app_result.outcome, ref.won ? "won" : "in_progress", `${label}: outcome`);
  // The hidden answer never appears in the public records.
  assert.ok(!JSON.stringify(got).includes(ref.g.bulb.map(b => (b ? "@" : ".")).join("")), `${label}: answer leaked`);
  checked++;
}
async function drive(seed, commands, label) {
  const app = await WebWasmApp.instantiate(bytes, BigInt(seed));
  let ref = init(seed);
  agree(app, ref, `${label} start`);
  for (const cmd of commands) {
    const before = app.snapshot();
    app.update(1, cmd);
    const next = apply(ref, cmd);
    if (next) ref = next;
    else assert.equal(app.snapshot(), before, `${label}: rejected ${cmd} changed state`);
    agree(app, ref, `${label} after ${cmd}`);
  }
  return { app, ref };
}

const click = (x, y) => JSON.stringify({ type: "pointer", event: "release", button: "primary", is_click: true, x, y });
for (const seed of [0, 1, 7, 42, 2026]) {
  // A seeded random session: bulbs, no-bulb marks, clears, toggles, clicks, undo.
  let r = BigInt(seed) + 99n;
  const script = [];
  for (let k = 0; k < 60; k++) {
    r = xs(r);
    const cell = Number(r % 49n), kind = Number((r >> 16n) % 10n);
    const name = cellName(cell).toLowerCase();
    if (kind < 4) script.push(`bulb ${name}`);
    else if (kind === 4) script.push(`mark ${name}`);
    else if (kind === 5) script.push(`clear ${name}`);
    else if (kind === 6) script.push(name);
    else if (kind === 7) script.push("undo");
    else script.push(click(4 + 2 * (cell % 7) + (kind === 9 ? 1 : 0), 1 + Math.floor(cell / 7)));
  }
  const { app, ref } = await drive(seed, script, `seed ${seed}`);
  const saved = app.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 5n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(), saved, `seed ${seed}: snapshot round trip`);
  assert.equal(resumed.view(), app.view(), `seed ${seed}: restored view`);

  // Placing the hidden bulbs and clearing every other cell wins, then edits stop.
  const solve = ref.g.bulb.map((b, c) => [b, c]).filter(([, c]) => !ref.g.black[c]).map(([b, c]) => `${b ? "bulb" : "clear"} ${cellName(c).toLowerCase()}`);
  let cont = ref;
  for (const cmd of solve) { app.update(1, cmd); resumed.update(1, cmd); cont = apply(cont, cmd) ?? cont; }
  agree(app, cont, `seed ${seed} solved`);
  assert.equal(app.records().won, true, `seed ${seed}: placing the answer should win`);
  assert.equal(resumed.records().hash, app.records().hash, `seed ${seed}: restored game diverged`);
  const before = app.snapshot();
  app.update(1, "mark b3");
  app.update(1, "undo");
  assert.equal(app.snapshot(), before, `seed ${seed}: a solved grid must not change`);
}

// New puzzles, reset and illegal input.
await drive(3, ["new", "bulb a1", "new", "b2", "reset", "mark c3"], "new and reset");
const app = await WebWasmApp.instantiate(bytes, 0n);
for (const bad of ["", "h1", "a8", "a2", "bulb a2", "clear a1", "bulb", "lamp a1", "bulb a1 b1", "undo", "reset", "fly", click(3, 1), click(40, 1), click(4, 9), click(4, 0)]) {
  const before = app.snapshot();
  app.update(1, bad);
  assert.equal(app.snapshot(), before, `illegal command changed state: ${bad}`);
}
assert.ok(app.view().includes("AKARI 7x7"));
console.log(`Akari Light Up web WASM matched the reference after ${checked} checks across 5 seeds`);
