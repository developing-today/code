// Usage: node pkgs/id/apps/nurikabe/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the seeded island growth, pool
// breaking, clue placement and marking rules must match the browser WASM
// clues, marks, counters, messages and hash after every command; painting the
// hidden sea must win; and the public records must never reveal the layout.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/nurikabe-web.wasm", import.meta.url));

// --- reference generator ---
const N = 7, CELLS = 49, MAXI = 8;
const xs = s => { if (s === 0n) s = 88172645463325252n; const M=(1n<<64n)-1n; let a = s ^ ((s << 13n) & M); let b = a ^ (a >> 7n); return b ^ ((b << 17n) & M); };
const nbrs = c => { const x=c%N, y=Math.floor(c/N), o=[]; if (x<N-1) o.push(c+1); if (y<N-1) o.push(c+N); if (x>0) o.push(c-1); if (y>0) o.push(c-N); return o; };
function poolCells(owner){ const out=[]; for (let c=0;c<CELLS;c++){ const x=c%N,y=Math.floor(c/N); const blocks=[]; for (const [dx,dy] of [[0,0],[-1,0],[0,-1],[-1,-1]]){ const bx=x+dx,by=y+dy; if (bx>=0&&by>=0&&bx<N-1&&by<N-1) blocks.push(by*N+bx);} if (blocks.some(b=>[b,b+1,b+N,b+N+1].every(k=>owner[k]===255))) out.push(c);} return out; }
function seaConnected(owner){ const sea=[]; for (let c=0;c<CELLS;c++) if (owner[c]===255) sea.push(c); if (!sea.length) return false; const seen=new Set([sea[0]]); let front=[sea[0]]; while(front.length){ const nx=[]; for (const c of front) for (const n of nbrs(c)) if (owner[n]===255 && !seen.has(n)){ seen.add(n); nx.push(n);} front=nx;} return seen.size===sea.length; }
function adjIslands(owner,c){ return [...new Set(nbrs(c).map(n=>owner[n]).filter(o=>o!==255))]; }
function tryLand(st, c){
  const adj = adjIslands(st.owner,c);
  if (st.owner[c]!==255 || adj.length>=2) return null;
  if (adj.length===1 && st.sizes[adj[0]]>=MAXI) return null;
  const id = adj.length ? adj[0] : st.sizes.length;
  const owner = st.owner.slice(); owner[c]=id;
  if (!seaConnected(owner)) return null;
  const sizes = st.sizes.slice(); if (adj.length) sizes[id]++; else sizes.push(1);
  return { owner, sizes };
}
function generate(puzzle){ return generateDepth(BigInt.asUintN(64, BigInt(puzzle)), 0); }
function generateDepth(puzzle, depth){
  let r = puzzle ^ 11400714819323198485n;
  let st = null;
  for (let attempt=0; attempt<16; attempt++){
    st = { owner: Array(CELLS).fill(255), sizes: [] };
    // phase A: seed islands and grow them toward a target size
    for (let k=0; k<6; k++){
      r = xs(r); const start = Number(r % 49n);
      if (st.owner[start]!==255 || adjIslands(st.owner,start).length) continue;
      const t = tryLand(st,start); if (!t) continue; st = t;
      const id = st.sizes.length-1;
      r = xs(r); const target = 2 + Number(r % 4n);
      for (let g=0; g<12 && st.sizes[id]<target; g++){
        const cand=[]; for (let c=0;c<CELLS;c++) if (st.owner[c]===id) for (const n of nbrs(c)) if (st.owner[n]===255 && !cand.includes(n)) cand.push(n);
        if (!cand.length) break;
        r = xs(r); const t2 = tryLand(st, cand[Number(r % BigInt(cand.length))]); if (t2) st=t2;
      }
    }
    // phase B: break every 2x2 sea pool, extending islands where possible
    let tries=0;
    while (true){
      const pools = poolCells(st.owner);
      if (!pools.length) return finish(st);
      if (tries >= 200) break;
      const ext = pools.filter(c=>{ const a=adjIslands(st.owner,c); return a.length===1 && st.sizes[a[0]]<4; });
      const list = ext.length ? ext : pools;
      r = xs(r); tries++;
      const t = tryLand(st, list[Number(r % BigInt(list.length))]); if (t) st=t;
    }
  }
  return depth < 3 ? generateDepth(xs(puzzle), depth + 1) : finish(st);
}
// clue of each island at its lowest cell index
function finish(st){ const clues = Array(CELLS).fill(0); st.sizes.forEach((z,id)=>{ const c = st.owner.indexOf(id); clues[c]=z; }); return { owner: st.owner, clues }; }

// --- reference game ---
const cellName = c => String.fromCharCode(65 + Math.floor(c / N)) + (c % N + 1);
const HELP = "sea B3, dot B3 or clear B3 marks a cell, B3 alone cycles it, undo, new, reset";
const INTRO = "Paint the sea: each island holds one number and that many cells, the sea is one piece, and no 2x2 block is all sea.";
function puzzleModel(seed, puzzle) {
  const g = generate(puzzle);
  return { seed: BigInt(seed), puzzle: BigInt.asUintN(64, BigInt(puzzle)), owner: g.owner, clues: g.clues, marks: Array(CELLS).fill(0), undo: [], moves: 0, won: false, message: INTRO, history: [] };
}
const init = seed => puzzleModel(seed, seed);
function component(ok, start) { const seen = new Set([start]); let f = [start]; while (f.length) { const nx = []; for (const c of f) for (const n of nbrs(c)) if (ok(n) && !seen.has(n)) { seen.add(n); nx.push(n); } f = nx; } return [...seen].sort((a, b) => a - b); }
const isSea = (m, c) => m.marks[c] === 1;
function seaParts(m) { let parts = 0; const seen = new Set(); for (let c = 0; c < CELLS; c++) if (isSea(m, c) && !seen.has(c)) { parts++; for (const k of component(n => isSea(m, n), c)) seen.add(k); } return parts; }
function pools(m) { let n = 0; for (let y = 0; y < N - 1; y++) for (let x = 0; x < N - 1; x++) { const b = y * N + x; if ([b, b + 1, b + N, b + N + 1].every(k => isSea(m, k))) n++; } return n; }
const seaCount = m => m.marks.filter(v => v === 1).length;
const clueCells = m => m.clues.map((v, c) => [v, c]).filter(([v]) => v > 0).map(([, c]) => c);
const islandSize = (m, c) => component(n => m.clues[n] > 0 || m.marks[n] === 2, c).length;
function solved(m) {
  if (seaCount(m) === 0 || seaParts(m) !== 1 || pools(m) !== 0) return false;
  const seen = new Set();
  for (let c = 0; c < CELLS; c++) {
    if (isSea(m, c) || seen.has(c)) continue;
    const comp = component(n => !isSea(m, n), c); comp.forEach(k => seen.add(k));
    const cl = comp.filter(k => m.clues[k] > 0);
    if (cl.length !== 1 || m.clues[cl[0]] !== comp.length) return false;
  }
  return true;
}
const MARK = ["clear", "sea", "dot"];
function parseCell(w) { if (w.length !== 2) return -1; const r = w.charCodeAt(0) - 97, c = w.charCodeAt(1) - 49; return r >= 0 && r < N && c >= 0 && c < N ? r * N + c : -1; }
function parse(raw) {
  if (Buffer.byteLength(raw) > 200) return null;
  const text = raw.trim().replace(/[A-Z]/g, ch => ch.toLowerCase());
  const args = text.split(" ").filter(a => a !== "");
  if (text.startsWith("{")) return event(raw);
  if (text === "reset") return { k: "reset" };
  if (text === "new") return { k: "new" };
  if (text === "undo") return { k: "undo" };
  if (args.length === 1 && parseCell(args[0]) >= 0) return { k: "cycle", cell: parseCell(args[0]) };
  if (args.length === 2 && MARK.includes(args[0]) && parseCell(args[1]) >= 0) return { k: "mark", cell: parseCell(args[1]), mark: MARK.indexOf(args[0]) };
  return null;
}
function event(raw) {
  let d; try { d = JSON.parse(raw); } catch { return null; }
  if (!d || typeof d !== "object") return null;
  const num = v => typeof v === "number" && Number.isInteger(v) && v >= 0;
  if (!(d.type === "pointer" && d.event === "release" && d.button === "primary" && d.is_click === true && num(d.x) && num(d.y))) return null;
  const { x, y } = d;
  if (x >= 4 && y >= 1 && Math.floor((x - 4) / 2) < N && y - 1 < N) return { k: "cycle", cell: (y - 1) * N + Math.floor((x - 4) / 2) };
  return null;
}
function setMark(m, cell, mark) {
  const old = m.marks[cell];
  if (m.won || m.clues[cell] > 0 || old === mark) return null;
  const marks = m.marks.slice(); marks[cell] = mark;
  const p = { ...m, marks, undo: [...m.undo, { cell, mark: old }], moves: m.moves + 1 };
  if (solved(p)) return { ...p, won: true, message: `Solved in ${p.moves} moves.` };
  const msg = mark === 1 ? `${cellName(cell)} is sea.` : mark === 2 ? `${cellName(cell)} is marked as island.` : `Cleared ${cellName(cell)}.`;
  return { ...p, message: msg };
}
function applyCmd(m, cmd) {
  switch (cmd.k) {
    case "reset": return init(m.seed);
    case "new": return { ...puzzleModel(m.seed, xs(m.puzzle)), message: "New puzzle." };
    case "mark": return setMark(m, cmd.cell, cmd.mark);
    case "cycle": return setMark(m, cmd.cell, (m.marks[cmd.cell] + 1) % 3);
    case "undo": { if (m.won || !m.undo.length) return null; const e = m.undo[m.undo.length - 1]; const marks = m.marks.slice(); marks[e.cell] = e.mark; return { ...m, marks, undo: m.undo.slice(0, -1), message: `Undid the change to ${cellName(e.cell)}.` }; }
  }
}
function canonical(m, cmd, next) {
  switch (cmd.k) {
    case "new": return "new";
    case "undo": return "undo";
    default: return `${MARK[next.marks[cmd.cell]]} ${cellName(cmd.cell)}`;
  }
}
function apply(m, raw) {
  const cmd = parse(raw); if (!cmd) return null;
  const next = applyCmd(m, cmd); if (!next) return null;
  if (cmd.k === "reset") return same(next, m) ? null : next;
  return { ...next, history: [...m.history, canonical(m, cmd, next)] };
}
const same = (a, b) => JSON.stringify(a, (k, v) => typeof v === "bigint" ? v.toString() : v) === JSON.stringify(b, (k, v) => typeof v === "bigint" ? v.toString() : v);
const cellChar = (m, c) => m.clues[c] > 0 ? String(m.clues[c]) : [".", "#", "*"][m.marks[c]];
function gridLines(m) {
  const head = "   " + Array.from({ length: N }, (_, i) => " " + (i + 1)).join("");
  const rows = Array.from({ length: N }, (_, r) => String.fromCharCode(65 + r) + "  " + Array.from({ length: N }, (_, c) => " " + cellChar(m, r * N + c)).join(""));
  return [head, ...rows];
}
const islandText = m => clueCells(m).map(c => `${cellName(c)} ${islandSize(m, c)}/${m.clues[c]}`);
function view(m) {
  const st = m.won ? "solved" : "solving";
  return [`NURIKABE 7x7  seed=${m.seed}  puzzle ${m.puzzle}  ${st}`, ...gridLines(m), `Islands: ${islandText(m).join(", ")}`, `Sea ${seaCount(m)} · Sea parts ${seaParts(m)} · Pools ${pools(m)} · Moves ${m.moves}`, m.message, HELP].join("\n");
}
function hash(m) {
  const words = [...m.marks, m.won ? 1 : 0];
  return words.reduce((h, w) => xs(h ^ BigInt(w)), xs(m.puzzle ^ 6364136223846793005n));
}
function rec(m) {
  return {
    app_id: "nurikabe", seed: Number(m.seed), puzzle: m.puzzle.toString(),
    clues: clueCells(m).map(c => `${cellName(c)} ${m.clues[c]}`),
    cells: Array.from({ length: CELLS }, (_, c) => cellChar(m, c)).join(""),
    islands: islandText(m), sea: seaCount(m), sea_parts: seaParts(m), pools: pools(m),
    moves: m.moves, won: m.won, message: m.message, board: gridLines(m).join("\n"), hash: hash(m).toString(), history_length: m.history.length,
  };
}

const layoutText = m => m.owner.map(o => (o === 255 ? "#" : ".")).join("");
let checked = 0;
function agree(app, ref, label) {
  const got = app.records(), want = rec(ref);
  for (const key of Object.keys(want)) assert.deepEqual(got[key], want[key], `${label}: ${key}`);
  assert.equal(got.app_result.outcome, ref.won ? "won" : "in_progress", `${label}: outcome`);
  // The hidden layout never appears in the public records.
  assert.ok(!JSON.stringify(got).includes(layoutText(ref)), `${label}: layout leaked`);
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
  // A seeded random session: sea, island marks, clears, cycles, clicks, undo.
  let r = BigInt(seed) + 99n;
  const script = [];
  for (let k = 0; k < 60; k++) {
    r = xs(r);
    const cell = Number(r % 49n), kind = Number((r >> 16n) % 10n);
    const name = cellName(cell).toLowerCase();
    if (kind < 4) script.push(`sea ${name}`);
    else if (kind === 4) script.push(`dot ${name}`);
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

  // Painting the hidden sea and clearing every other mark wins, then edits stop.
  const solve = ref.owner.map((o, c) => `${o === 255 ? "sea" : "clear"} ${cellName(c).toLowerCase()}`);
  let cont = ref;
  for (const cmd of solve) { app.update(1, cmd); resumed.update(1, cmd); cont = apply(cont, cmd) ?? cont; }
  agree(app, cont, `seed ${seed} solved`);
  assert.equal(app.records().won, true, `seed ${seed}: painting the sea should win`);
  assert.equal(resumed.records().hash, app.records().hash, `seed ${seed}: restored game diverged`);
  const before = app.snapshot();
  app.update(1, "dot a1");
  app.update(1, "undo");
  assert.equal(app.snapshot(), before, `seed ${seed}: a solved grid must not change`);
}

// New puzzles, reset and illegal input.
await drive(3, ["new", "sea a1", "new", "b2", "reset", "dot c3"], "new and reset");
const app = await WebWasmApp.instantiate(bytes, 0n);
for (const bad of ["", "h1", "a8", "a4", "sea a4", "clear a1", "sea", "paint a1", "sea a1 b1", "undo", "reset", "fly", click(3, 1), click(40, 1), click(4, 9), click(4, 0)]) {
  const before = app.snapshot();
  app.update(1, bad);
  assert.equal(app.snapshot(), before, `illegal command changed state: ${bad}`);
}
assert.ok(app.view().includes("NURIKABE 7x7"));
console.log(`Nurikabe web WASM matched the reference after ${checked} checks across 5 seeds`);
