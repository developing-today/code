// Usage: node pkgs/id/apps/killer-sudoku/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the seeded solution, cage growth,
// the givens and unique-answer solver, and the move rules must match the
// browser WASM cages, grid, messages and hash after every command; entering
// the hidden solution must win; and the public records must never reveal it.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

const bytes = await readFile(new URL("./web/killer-sudoku-web.wasm", import.meta.url));

const N = 9, CELLS = 81;
const xs = s => { if (s === 0n) s = 88172645463325252n; const M=(1n<<64n)-1n; let a = s ^ ((s << 13n) & M); let b = a ^ (a >> 7n); return b ^ ((b << 17n) & M); };
const nbrs = c => { const x=c%N, y=Math.floor(c/N), o=[]; if (x<N-1) o.push(c+1); if (y<N-1) o.push(c+N); if (x>0) o.push(c-1); if (y>0) o.push(c-N); return o; };
const boxOf = c => Math.floor(Math.floor(c / 9) / 3) * 3 + Math.floor((c % 9) / 3);
// Fisher-Yates over 0..n-1 (i from n-1 down to 1, j = r % (i+1))
function shuffle(n, r){ const o=[...Array(n).keys()]; for (let i=n-1;i>0;i--){ r=xs(r); const j=Number(r%BigInt(i+1)); [o[i],o[j]]=[o[j],o[i]]; } return { o, r }; }
function makeSolution(r){
  const bands = shuffle(3, r); r = bands.r;
  const rowIn = []; for (let b=0;b<3;b++){ const s=shuffle(3,r); r=s.r; rowIn.push(s.o); }
  const stacks = shuffle(3, r); r = stacks.r;
  const colIn = []; for (let b=0;b<3;b++){ const s=shuffle(3,r); r=s.r; colIn.push(s.o); }
  const digits = shuffle(9, r); r = digits.r;
  const sol = [];
  for (let c=0;c<CELLS;c++){ const i=Math.floor(c/9), j=c%9; const R=bands.o[Math.floor(i/3)]*3+rowIn[Math.floor(i/3)][i%3]; const C=stacks.o[Math.floor(j/3)]*3+colIn[Math.floor(j/3)][j%3]; sol.push(digits.o[(3*(R%3)+Math.floor(R/3)+C)%9]+1); }
  return { sol, r };
}
function makeCages(sol, r){
  const owner = Array(CELLS).fill(255), cages = [];
  for (let c=0;c<CELLS;c++){
    if (owner[c]!==255) continue;
    r = xs(r); const roll = Number(r % 20n);
    const size = roll < 7 ? 2 : roll < 14 ? 3 : roll < 18 ? 4 : 5;
    const id = cages.length; owner[c]=id; const cells=[c];
    while (cells.length < size){
      const cand=[]; for (const m of cells) for (const n of nbrs(m)) if (owner[n]===255 && !cand.includes(n) && !cells.some(k=>sol[k]===sol[n])) cand.push(n);
      if (!cand.length) break;
      r = xs(r); const p = cand[Number(r % BigInt(cand.length))]; owner[p]=id; cells.push(p);
    }
    cages.push({ cells, target: cells.reduce((s,k)=>s+sol[k],0) });
  }
  return { owner, cages, r };
}
const pop = m => { let n=0; for (let d=1; d<=9; d++) if (m & (1<<d)) n++; return n; };
// sums of the k smallest and k largest digits in mask (bits 1..9), or null
function extremes(mask, k){ const ds=[]; for (let d=1; d<=9; d++) if (mask & (1<<d)) ds.push(d); if (ds.length<k) return null; let lo=0, hi=0; for (let i=0;i<k;i++){ lo+=ds[i]; hi+=ds[ds.length-1-i]; } return { lo, hi }; }
function startGrid(g, vals){
  const st={ vals: vals.slice(), row:Array(9).fill(0), col:Array(9).fill(0), box:Array(9).fill(0), cu:Array(g.cages.length).fill(0), cs:Array(g.cages.length).fill(0), ce:g.cages.map(c=>c.cells.length) };
  for (let c=0;c<CELLS;c++) if (vals[c]) { st.vals[c]=0; put(g, st, c, vals[c]); }
  return st;
}
function put(g, st, c, d){ const bit=1<<d, o=g.owner[c]; st.vals[c]=d; st.row[Math.floor(c/9)]|=bit; st.col[c%9]|=bit; st.box[boxOf(c)]|=bit; st.cu[o]|=bit; st.cs[o]+=d; st.ce[o]-=1; }
const clone = st => ({ vals: st.vals.slice(), row: st.row.slice(), col: st.col.slice(), box: st.box.slice(), cu: st.cu.slice(), cs: st.cs.slice(), ce: st.ce.slice() });
// digits an empty cell can take: free in its row, column, box and cage, with the cage total still reachable
function cand(g, st, c){
  const o=g.owner[c]; const used=st.row[Math.floor(c/9)]|st.col[c%9]|st.box[boxOf(c)]|st.cu[o];
  const need=g.cages[o].target-st.cs[o], k=st.ce[o]-1; let out=0;
  for (let d=1; d<=9; d++){
    if ((used & (1<<d)) || d > need) continue;
    const rest=need-d;
    if (k===0) { if (rest===0) out|=1<<d; continue; }
    const e=extremes(0b1111111110 & ~st.cu[o] & ~(1<<d), k);
    if (e && rest>=e.lo && rest<=e.hi) out|=1<<d;
  }
  return out;
}
// counts answers up to two, branching on the first empty cell with the fewest candidates
function solve(g, vals){
  const found=[];
  function go(st){
    if (found.length>=2) return;
    let best=-1, bm=0, bn=10;
    for (let c=0;c<CELLS;c++){ if (st.vals[c]) continue; const m=cand(g,st,c), n=pop(m); if (n<bn){ best=c; bm=m; bn=n; if (n<=1) break; } }
    if (best<0){ found.push(st.vals.slice()); return; }
    if (bn===0) return;
    for (let d=1; d<=9; d++) if (bm & (1<<d)) { if (found.length>=2) return; const nx=clone(st); put(g,nx,best,d); go(nx); }
  }
  go(startGrid(g, vals));
  return found;
}
// twelve random givens, then one more at the first cell where a second answer differs, until the answer is unique
function generate(puzzle){
  let r = BigInt.asUintN(64, BigInt(puzzle)) ^ 2685821657736338717n;
  const s = makeSolution(r);
  const k = makeCages(s.sol, s.r);
  const g = { sol: s.sol, owner: k.owner, cages: k.cages, givens: Array(CELLS).fill(false) };
  r = k.r; let placed = 0;
  while (placed < 12) { r = xs(r); const c = Number(r % 81n); if (!g.givens[c]) { g.givens[c] = true; placed++; } }
  for (let round=0; round<81; round++){
    const found = solve(g, g.sol.map((d,c)=> g.givens[c] ? d : 0));
    if (found.length < 2) break;
    const other = found[0].every((d,c)=>d===g.sol[c]) ? found[1] : found[0];
    g.givens[other.findIndex((d,i)=>d!==g.sol[i])] = true;
  }
  return g;
}
const cellName = c => String.fromCharCode(65 + Math.floor(c / N)) + (c % N + 1);
const HELP = "B3 5 places a digit, B3 0 or clear B3 empties a cell, note B3 125 toggles pencil marks, select B3 then 5, undo, new, reset";
const INTRO = "Fill every row, column and box with 1 to 9 so each cage adds up to its total without repeating a digit.";
function puzzleModel(seed, puzzle) {
  const g = generate(puzzle);
  return { seed: BigInt(seed), puzzle: BigInt.asUintN(64, BigInt(puzzle)), g, values: g.sol.map((d, c) => (g.givens[c] ? d : 0)), notes: Array(CELLS).fill(0), selected: CELLS, undo: [], moves: 0, won: false, message: INTRO, history: [] };
}
const init = seed => puzzleModel(seed, seed);
const maskDigits = m => { const ds = []; for (let d = 1; d <= 9; d++) if (m & (1 << d)) ds.push(d); return ds.length ? ds.join("") : "none"; };
const sees = (g, a, b) => a !== b && (Math.floor(a / 9) === Math.floor(b / 9) || a % 9 === b % 9 || boxOf(a) === boxOf(b) || g.owner[a] === g.owner[b]);
const clashes = (m, c) => m.values[c] !== 0 && m.values.some((v, k) => v === m.values[c] && sees(m.g, c, k));
const conflicts = m => m.values.filter((_, c) => clashes(m, c)).length;
const filled = m => m.values.filter(v => v).length;
const cageSum = (m, cage) => cage.cells.reduce((s, k) => s + m.values[k], 0);
const solved = m => filled(m) === CELLS && conflicts(m) === 0 && m.g.cages.every(cage => cageSum(m, cage) === cage.target);
function parseCell(w) { if (w.length !== 2) return -1; const r = w.charCodeAt(0) - 97, c = w.charCodeAt(1) - 49; return r >= 0 && r < N && c >= 0 && c < N ? r * N + c : -1; }
const parseDigit = w => (w.length === 1 && w >= "0" && w <= "9" ? Number(w) : 10);
const parseMask = w => (w.length >= 1 && w.length <= 9 && [...w].every(ch => ch >= "1" && ch <= "9") ? [...w].reduce((m, ch) => m | (1 << Number(ch)), 0) : 0);
function parse(raw) {
  if (Buffer.byteLength(raw) > 200) return null;
  const text = raw.trim().replace(/[A-Z]/g, ch => ch.toLowerCase());
  const a = text.split(" ").filter(x => x !== "");
  if (text.startsWith("{")) return event(raw);
  if (text === "reset") return { k: "reset" };
  if (text === "new") return { k: "new" };
  if (text === "undo") return { k: "undo" };
  if (a.length === 1 && parseDigit(a[0]) <= 9) return { k: "setsel", d: parseDigit(a[0]) };
  if (a.length === 2 && parseCell(a[0]) >= 0 && parseDigit(a[1]) <= 9) return { k: "set", cell: parseCell(a[0]), d: parseDigit(a[1]) };
  if (a.length === 2 && a[0] === "clear" && parseCell(a[1]) >= 0) return { k: "set", cell: parseCell(a[1]), d: 0 };
  if (a.length === 2 && a[0] === "select" && parseCell(a[1]) >= 0) return { k: "select", cell: parseCell(a[1]) };
  if (a.length === 3 && a[0] === "note" && parseCell(a[1]) >= 0 && parseMask(a[2])) return { k: "note", cell: parseCell(a[1]), mask: parseMask(a[2]) };
  return null;
}
function event(raw) {
  let d; try { d = JSON.parse(raw); } catch { return null; }
  if (!d || typeof d !== "object") return null;
  const num = v => typeof v === "number" && Number.isInteger(v) && v >= 0;
  if (!(d.type === "pointer" && d.event === "release" && d.button === "primary" && d.is_click === true && num(d.x) && num(d.y))) return null;
  const { x, y } = d;
  if (x >= 2 && y >= 2 && Math.floor((x - 2) / 4) < N && Math.floor((y - 2) / 3) < N) return { k: "select", cell: Math.floor((y - 2) / 3) * N + Math.floor((x - 2) / 4) };
  return null;
}
function place(m, cell, d) {
  const old = m.values[cell];
  if (m.won || m.g.givens[cell] || old === d) return null;
  const values = m.values.slice(); values[cell] = d;
  const p = { ...m, values, undo: [...m.undo, { cell, value: old, notes: m.notes[cell] }], moves: m.moves + 1 };
  const name = cellName(cell);
  if (solved(p)) return { ...p, won: true, message: `Solved in ${p.moves} moves.` };
  if (d === 0) return { ...p, message: `Cleared ${name}.` };
  if (clashes(p, cell)) return { ...p, message: `${name} is ${d}, which repeats in its row, column, box or cage.` };
  return { ...p, message: `${name} is ${d}.` };
}
function applyCmd(m, cmd) {
  switch (cmd.k) {
    case "reset": return init(m.seed);
    case "new": return { ...puzzleModel(m.seed, xs(m.puzzle)), message: "New puzzle." };
    case "set": return place(m, cmd.cell, cmd.d);
    case "setsel": return m.selected === CELLS ? null : place(m, m.selected, cmd.d);
    case "select": return cmd.cell === m.selected ? null : { ...m, selected: cmd.cell, message: `Selected ${cellName(cmd.cell)}.` };
    case "note": {
      const cur = m.notes[cmd.cell];
      if (m.won || m.values[cmd.cell] !== 0) return null;
      const notes = m.notes.slice(); notes[cmd.cell] = cur ^ cmd.mask;
      return { ...m, notes, undo: [...m.undo, { cell: cmd.cell, value: 0, notes: cur }], message: `Pencil marks in ${cellName(cmd.cell)}: ${maskDigits(cur ^ cmd.mask)}.` };
    }
    case "undo": {
      if (m.won || !m.undo.length) return null;
      const e = m.undo[m.undo.length - 1];
      const values = m.values.slice(); values[e.cell] = e.value;
      const notes = m.notes.slice(); notes[e.cell] = e.notes;
      return { ...m, values, notes, undo: m.undo.slice(0, -1), message: `Undid the last change to ${cellName(e.cell)}.` };
    }
  }
}
function canonical(m, cmd) {
  switch (cmd.k) {
    case "new": return "new";
    case "undo": return "undo";
    case "set": return `${cellName(cmd.cell)} ${cmd.d}`;
    case "setsel": return `${cellName(m.selected)} ${cmd.d}`;
    case "select": return `select ${cellName(cmd.cell)}`;
    case "note": return `note ${cellName(cmd.cell)} ${maskDigits(cmd.mask)}`;
  }
}
const same = (a, b) => JSON.stringify(a, (k, v) => (typeof v === "bigint" ? v.toString() : v)) === JSON.stringify(b, (k, v) => (typeof v === "bigint" ? v.toString() : v));
function apply(m, raw) {
  const cmd = parse(raw); if (!cmd) return null;
  const next = applyCmd(m, cmd); if (!next) return null;
  if (cmd.k === "reset") return same(next, m) ? null : next;
  return { ...next, history: [...m.history, canonical(m, cmd)] };
}
const pad = (t, w) => (t.length >= w ? t : t + " ".repeat(w - t.length));
function gridLines(m) {
  const o = m.g.owner;
  const seg = (r, c) => { const cell = r * 9 + c; const cage = r === 0 || r === 9 || o[cell] !== o[cell - 9]; const box = r % 3 === 0; return cage ? (box ? "===" : "---") : box ? " . " : "   "; };
  const wall = cell => { const x = cell % 9; const cage = x === 0 || o[cell] !== o[cell - 1]; const box = x % 3 === 0; return cage ? (box ? "#" : "|") : box ? ":" : " "; };
  const label = cell => { const cage = m.g.cages[o[cell]]; return cage.cells[0] === cell ? String(cage.target) : ""; };
  const val = cell => { const v = m.values[cell], s = v ? String(v) : "."; return cell === m.selected ? `[${s}]` : m.g.givens[cell] ? `(${s})` : ` ${s} `; };
  const lines = ["  " + [...Array(9).keys()].map(c => `  ${c + 1} `).join("")];
  const border = r => "  " + [...Array(9).keys()].map(c => "+" + seg(r, c)).join("") + "+";
  for (let r = 0; r < 9; r++) {
    const cells = [...Array(9).keys()].map(c => r * 9 + c);
    lines.push(border(r), "  " + cells.map(c => wall(c) + pad(label(c), 3)).join("") + "#", String.fromCharCode(65 + r) + " " + cells.map(c => wall(c) + val(c)).join("") + "#");
  }
  lines.push(border(9));
  return lines;
}
function cageLine(m) {
  if (m.selected === CELLS) return "Select a cell to see its cage total.";
  const cage = m.g.cages[m.g.owner[m.selected]];
  const done = cage.cells.filter(k => m.values[k]).length;
  const marks = m.notes[m.selected] ? ` · Notes ${maskDigits(m.notes[m.selected])}` : "";
  return `Cage of ${cellName(m.selected)}: ${cageSum(m, cage)} of ${cage.target}, ${done} of ${cage.cells.length} cells filled${marks}`;
}
function view(m) {
  const st = m.won ? "solved" : "playing";
  return [`KILLER SUDOKU 9x9  seed=${m.seed}  puzzle ${m.puzzle}  ${st}`, ...gridLines(m), `Filled ${filled(m)}/81 · Conflicts ${conflicts(m)} · Moves ${m.moves}`, cageLine(m), m.message, HELP].join("\n");
}
function hash(m) {
  const words = [...m.values, ...m.notes, m.selected, m.won ? 1 : 0];
  return words.reduce((h, w) => xs(h ^ BigInt(w)), xs(m.puzzle ^ 6364136223846793005n));
}
function rec(m) {
  return {
    app_id: "killer-sudoku", seed: Number(m.seed), puzzle: m.puzzle.toString(),
    cages: m.g.cages.map(cage => `${cage.cells.map(cellName).join(" ")}: ${cageSum(m, cage)}/${cage.target}`),
    givens: m.g.givens.map((b, c) => [b, c]).filter(([b]) => b).map(([, c]) => cellName(c)),
    values: m.values.join(""), notes: m.notes.map(x => (x ? maskDigits(x) : "")), selected: m.selected === CELLS ? null : cellName(m.selected),
    filled: filled(m), conflicts: conflicts(m), moves: m.moves, won: m.won, message: m.message, board: gridLines(m).join("\n"), hash: hash(m).toString(), history_length: m.history.length,
  };
}

let checked = 0;
function agree(app, ref, label) {
  const got = app.records(), want = rec(ref);
  for (const key of Object.keys(want)) assert.deepEqual(got[key], want[key], `${label}: ${key}`);
  assert.equal(got.app_result.outcome, ref.won ? "won" : "in_progress", `${label}: outcome`);
  // The hidden solution never appears in the public records.
  assert.ok(!JSON.stringify(got).includes(ref.g.sol.join("")) || ref.values.join("") === ref.g.sol.join(""), `${label}: solution leaked`);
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
  // A seeded random session: placements, clashes, notes, selection, undo.
  let r = BigInt(seed) + 99n;
  const script = [];
  for (let k = 0; k < 60; k++) {
    r = xs(r);
    const cell = Number(r % 81n), d = Number((r >> 8n) % 10n), kind = Number((r >> 16n) % 10n);
    const name = cellName(cell).toLowerCase();
    if (kind < 5) script.push(`${name} ${d}`);
    else if (kind === 5) script.push(`note ${name} ${String(d || 3)}${String(((d + 4) % 9) + 1)}`);
    else if (kind === 6) script.push(`select ${name}`, String(d));
    else if (kind === 7) script.push("undo");
    else if (kind === 8) script.push(click(3 + 4 * (cell % 9), 3 + 3 * Math.floor(cell / 9)));
    else script.push(`clear ${name}`);
  }
  const { app, ref } = await drive(seed, script, `seed ${seed}`);
  const saved = app.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 5n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(), saved, `seed ${seed}: snapshot round trip`);
  assert.equal(resumed.view(), app.view(), `seed ${seed}: restored view`);

  // Entering the hidden solution over the session wins, and then edits stop.
  const solve = ref.g.sol.map((d, c) => `${cellName(c).toLowerCase()} ${d}`).filter((_cmd, c) => !ref.g.givens[c]);
  let cont = ref;
  for (const cmd of solve) { app.update(1, cmd); resumed.update(1, cmd); cont = apply(cont, cmd) ?? cont; }
  agree(app, cont, `seed ${seed} solved`);
  assert.equal(app.records().won, true, `seed ${seed}: solution should win`);
  assert.equal(resumed.records().hash, app.records().hash, `seed ${seed}: restored game diverged`);
  const before = app.snapshot();
  app.update(1, "a1 1");
  app.update(1, "undo");
  assert.equal(app.snapshot(), before, `seed ${seed}: a solved grid must not change`);
}

// A new puzzle, reset and illegal input.
await drive(3, ["new", "a1 2", "new", "b2 3", "reset", "c3 4"], "new and reset");
const app = await WebWasmApp.instantiate(bytes, 9n);
for (const bad of ["", "j1 2", "a0 2", "a1 10", "a1 0", "5", "clear a1", "note a1 0", "note a1", "select z9", "undo", "reset", "fly", click(1, 3), click(60, 3), click(5, 1)]) {
  const before = app.snapshot();
  app.update(1, bad);
  assert.equal(app.snapshot(), before, `illegal command changed state: ${bad}`);
}
assert.ok(app.view().includes("KILLER SUDOKU 9x9"));
console.log(`Killer Sudoku web WASM matched the reference after ${checked} checks across 5 seeds`);
