// Usage: node pkgs/id/apps/nurikabe/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the seeded island growth, pool
// breaking, clue placement, marking, debt, retries and level rules must match
// the browser WASM clues, marks, counters, messages and hash after every
// command; painting the hidden sea after a reset must win; and the public
// records must never reveal the layout.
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
const HELP = "sea B3, dot B3 or clear B3 marks a cell, B3 alone cycles it; check, undo, hint, next, reset, help";
const INTRO = "Paint the sea: each island holds one number and that many cells, the sea is one piece, and no 2x2 block is all sea.";
const SEA = 255, NO_CELL = 49;
// Budgets tighten as the level rises.
const strikeBudget = l => (l >= 3 ? 3 : 6 - l);
const hintCap = l => (l >= 3 ? 1 : 4 - l);
const moveBudget = l => Math.max(38, 85 - 5 * l);
const HINT_COST = 30, STRIKE_COST = 15, UNDO_COST = 5, RESET_COST = 25, FORFEIT_COST = 50, LOSS_COST = 50;
const charge = (m, cost) => Math.min(999999, m.debt + cost);
const recordLoss = m => Math.min(999999, m.losses + 1);
function puzzleModel(seed, puzzle, level, bank, debt = 0, attempt = 0, losses = 0) {
  puzzle = BigInt.asUintN(64, BigInt(puzzle));
  // A retry keeps the puzzle ID but deals a different board.
  const salt = attempt ? xs(BigInt(attempt) * 2654435761n + 97n) : 0n;
  const g = generate(puzzle ^ salt);
  return { seed: BigInt(seed), puzzle, level, bank, debt, attempt, losses, owner: g.owner, clues: g.clues,
    marks: Array(CELLS).fill(0), undo: [], moves: 0, hints: 0, strikes: 0, won: false, lost: false, message: INTRO, history: [] };
}
const init = seed => puzzleModel(seed, seed, 1, 0);
function component(ok, start) { const seen = new Set([start]); let f = [start]; while (f.length) { const nx = []; for (const c of f) for (const n of nbrs(c)) if (ok(n) && !seen.has(n)) { seen.add(n); nx.push(n); } f = nx; } return [...seen].sort((a, b) => a - b); }
const isSea = (m, c) => m.marks[c] === 1;
function seaParts(m) { let parts = 0; const seen = new Set(); for (let c = 0; c < CELLS; c++) if (isSea(m, c) && !seen.has(c)) { parts++; for (const k of component(n => isSea(m, n), c)) seen.add(k); } return parts; }
function pools(m) { let n = 0; for (let y = 0; y < N - 1; y++) for (let x = 0; x < N - 1; x++) { const b = y * N + x; if ([b, b + 1, b + N, b + N + 1].every(k => isSea(m, k))) n++; } return n; }
const seaCount = m => m.marks.filter(v => v === 1).length;
const clueCells = m => m.clues.map((v, c) => [v, c]).filter(([v]) => v > 0).map(([, c]) => c);
const islandSize = (m, c) => component(n => m.clues[n] > 0 || m.marks[n] === 2, c).length;
const islandsComplete = m => clueCells(m).filter(c => component(k => !isSea(m, k), c).length === m.clues[c]).length;
const overfilled = m => clueCells(m).some(c => islandSize(m, c) > m.clues[c]);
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
function grossScore(m) {
  const correct = m.marks.filter((v, c) => v === 1 && m.owner[c] === SEA).length;
  const wrong = seaCount(m) - correct, parts = seaParts(m);
  const earned = correct * 10 + islandsComplete(m) * 50 + (m.won ? 200 : 0);
  const owed = wrong * 15 + pools(m) * 20 + (parts > 1 ? (parts - 1) * 10 : 0);
  return earned > owed ? earned - owed : 0;
}
const score = m => Math.max(0, grossScore(m) - m.debt);
function grade(m) {
  const points = m.moves + m.hints * 5 + m.strikes * 5;
  if (m.lost) return "F";
  if (!m.won) return "-";
  return points <= 32 ? "S" : points <= 42 ? "A" : points <= 55 ? "B" : points <= 70 ? "C" : "D";
}
const MARK_WORDS = [["clear", "erase", "blank", "remove"], ["sea", "water", "flood"], ["dot", "island", "land"]];
const markCode = w => { const i = MARK_WORDS.findIndex(ws => ws.includes(w)); return i < 0 ? 3 : i; };
function parseCell(w) {
  if (w.length !== 2) return NO_CELL;
  const a = w.charCodeAt(0), b = w.charCodeAt(1);
  if (a >= 97 && a <= 103 && b >= 49 && b <= 55) return (a - 97) * N + (b - 49);
  if (a >= 49 && a <= 55 && b >= 97 && b <= 103) return (b - 97) * N + (a - 49);
  return NO_CELL;
}
const unbracket = w => (w.startsWith("[") && w.endsWith("]") && Buffer.byteLength(w) > 2 ? w.slice(1, -1) : w);
function parse(m, raw) {
  if (Buffer.byteLength(raw) > 200) return { k: "invalid" };
  const text = raw.trim().replace(/[A-Z]/g, ch => ch.toLowerCase());
  const args = text.split(" ").filter(a => a !== "").map(unbracket);
  const [first = "", second = ""] = args, one = args.length === 1;
  if (text.startsWith("{")) return event(m, raw);
  if (one && ["reset", "restart", "retry"].includes(first)) return { k: "reset" };
  if (one && ["new", "next", "skip"].includes(first)) return { k: "new" };
  if (one && ["undo", "back"].includes(first)) return { k: "undo" };
  if (one && ["hint", "h"].includes(first)) return { k: "hint" };
  if (one && ["check", "verify", "status"].includes(first)) return { k: "check" };
  if (one && ["help", "?", "commands"].includes(first)) return { k: "help" };
  if (one && parseCell(first) !== NO_CELL) return { k: "cycle", cell: parseCell(first) };
  if (args.length === 2 && markCode(first) <= 2 && parseCell(second) !== NO_CELL) return { k: "mark", cell: parseCell(second), mark: markCode(first) };
  return { k: "invalid" };
}
const hintTarget = m => m.owner.findIndex((o, c) => o === SEA && m.marks[c] !== 1);
function buttons(m) {
  if (m.won) return ["next", "reset", "help"];
  if (m.lost) return ["reset", "next", "help"];
  return [m.hints < hintCap(m.level) && hintTarget(m) >= 0 && "hint", "check",
    m.undo.length && "undo", "next", m.moves && "reset", "help"].filter(Boolean);
}
// The space between two active labels is never a hit.
function buttonCommand(m, x) {
  let start = "Buttons: ".length;
  for (const label of buttons(m)) {
    if (x >= start && x < start + label.length) return { k: label === "next" ? "new" : label };
    start += label.length + 1;
  }
  return { k: "invalid" };
}
function event(m, raw) {
  let d; try { d = JSON.parse(raw); } catch { return { k: "invalid" }; }
  if (!d || typeof d !== "object") return { k: "invalid" };
  const num = v => typeof v === "number" && Number.isInteger(v) && v >= 0;
  const valid = d.type === "pointer" && d.event === "release" && d.button === "primary" && d.is_click === true && num(d.x) && num(d.y);
  if (!valid) return { k: "invalid" };
  const { x, y } = d;
  if (y === 15) return buttonCommand(m, x);
  if (x >= 4 && y >= 1 && Math.floor((x - 4) / 2) < N && y - 1 < N) return { k: "cycle", cell: (y - 1) * N + Math.floor((x - 4) / 2) };
  return { k: "invalid" };
}
const SOLVED_DONE = "ERROR: Already solved. Next banks the score, Reset deals a variant board.";
const LOST_DONE = "ERROR: Puzzle lost. Reset deals a variant board, Next moves on eased.";
// A wrong sea or island mark is a strike; undo never refunds it.
function setMark(m, cell, mark) {
  const old = m.marks[cell], name = cellName(cell);
  if (m.won) return { ...m, message: SOLVED_DONE };
  if (m.lost) return { ...m, message: LOST_DONE };
  if (m.clues[cell] > 0) return { ...m, message: `ERROR: ${name} is numbered and cannot be marked.` };
  if (old === mark) return { ...m, message: `ERROR: ${name} is already ${mark === 1 ? "sea" : mark === 2 ? "marked as island" : "clear"}.` };
  const wrong = (mark === 1 && m.owner[cell] !== SEA) || (mark === 2 && m.owner[cell] === SEA);
  const strikes = m.strikes + (wrong ? 1 : 0), sb = strikeBudget(m.level), mb = moveBudget(m.level);
  const marks = m.marks.slice(); marks[cell] = mark;
  const p = { ...m, marks, undo: [...m.undo, { cell, mark: old }], moves: m.moves + 1, strikes, debt: charge(m, wrong ? STRIKE_COST : 0) };
  if (solved(p)) { const done = { ...p, won: true }; return { ...done, message: `Solved in ${done.moves} moves. Grade ${grade(done)} - Next banks ${score(done)}.` }; }
  if (strikes >= sb || p.moves > mb) {
    const reason = strikes >= sb ? `Strike ${strikes}/${sb}` : `Out of moves (${mb})`;
    return { ...p, lost: true, losses: recordLoss(p), debt: charge(p, LOSS_COST),
      message: `${reason}: puzzle lost, grade F, loss recorded (debt +${LOSS_COST}). Reset deals a variant board, Next moves on eased.` };
  }
  if (wrong) return { ...p, message: `Strike ${strikes}/${sb}: ${name} is ${mark === 1 ? "not sea" : "sea, not island"}.` };
  if (pools(p) > 0) return { ...p, message: `Pool! A 2x2 block of sea at ${name}.` };
  if (overfilled(p)) return { ...p, message: `An island is overfull after ${name}.` };
  return { ...p, message: mark === 1 ? `${name} is sea.` : mark === 2 ? `${name} is marked as island.` : `Cleared ${name}.` };
}
const MARK = ["clear", "sea", "dot"];
const sameMarks = (a, b) => a.marks.every((v, i) => v === b.marks[i]);
const notice = (m, text) => ({ model: { ...m, message: text }, tape: "" });
function checkText(m) {
  const overfull = clueCells(m).filter(c => islandSize(m, c) > m.clues[c]).length;
  if (m.won) return `Check: solved, grade ${grade(m)}. Next banks ${score(m)}.`;
  if (m.lost) return "Check: lost, grade F. Reset deals a variant board, Next moves on eased.";
  return `Check: sea parts ${seaParts(m)}, pools ${pools(m)}, overfull islands ${overfull}, islands complete ${islandsComplete(m)}/${clueCells(m).length}, sea cells ${seaCount(m)}.`;
}
const levelText = (l, eased) => `Level ${l}${eased ? " (eased)" : ""}: strikes ${strikeBudget(l)}, hints ${hintCap(l)}, moves ${moveBudget(l)}.`;
// Returns the next model and its tape line ("" when nothing is recorded).
function applyCmd(m, c) {
  switch (c.k) {
    case "reset": {
      if (!m.won && !m.lost && !m.moves) return notice(m, "ERROR: nothing to reset yet - this attempt is untouched. Play a mark, or next to forfeit.");
      if (m.attempt >= 999) return notice(m, "ERROR: attempt cap reached for this puzzle. Next moves on.");
      const abandoned = !m.won && !m.lost;
      const next = puzzleModel(m.seed, m.puzzle, m.level, m.bank, charge(m, RESET_COST), m.attempt + 1,
        abandoned ? recordLoss(m) : m.losses);
      const suffix = m.won ? " - unbanked score given up" : abandoned ? " - abandoned attempt recorded as a loss" : "";
      const message = `Reset: attempt ${next.attempt + 1} on a variant board at level ${m.level}, bank ${m.bank} kept, debt ${next.debt} (+${RESET_COST})${suffix}.`;
      return { model: { ...next, message }, tape: "reset" };
    }
    case "new": {
      const level = m.won ? Math.min(12, m.level + 1) : Math.max(1, m.level - 1);
      const paid = m.won ? Math.min(m.debt, grossScore(m)) : 0;
      const banked = m.won ? score(m) : 0;
      const abandoned = !m.won && !m.lost;
      const debt = abandoned ? charge(m, FORFEIT_COST) : m.debt - paid;
      const next = puzzleModel(m.seed, xs(m.puzzle), level, Math.min(9999999, m.bank + banked), debt, 0,
        abandoned ? recordLoss(m) : m.losses);
      const result = m.won ? `Banked ${banked}${paid ? ` after paying ${paid} debt` : ""}.`
        : m.lost ? `Lost puzzle left behind, no score banked, debt ${debt} stands.`
        : `Forfeit recorded as a loss, no score banked, debt ${debt} (+${FORFEIT_COST}).`;
      return { model: { ...next, message: result + " " + levelText(level, !m.won) }, tape: "new" };
    }
    case "mark": case "cycle": {
      const mark = c.k === "mark" ? c.mark : (m.marks[c.cell] + 1) % 3;
      const next = setMark(m, c.cell, mark);
      return { model: next, tape: sameMarks(next, m) ? "" : `${MARK[next.marks[c.cell]]} ${cellName(c.cell)}` };
    }
    case "hint": {
      if (m.won) return notice(m, SOLVED_DONE);
      if (m.lost) return notice(m, LOST_DONE);
      const cap = hintCap(m.level);
      if (m.hints >= cap) return notice(m, `ERROR: No hints left at level ${m.level} (cap ${cap}). Check, Undo or Reset.`);
      const target = hintTarget(m);
      if (target < 0) return notice(m, "ERROR: every true sea cell is already painted; Check for pools or wrong sea.");
      const painted = setMark(m, target, 1);
      const marked = { ...painted, hints: m.hints + 1, debt: charge(painted, HINT_COST) };
      const text = marked.won ? `Solved in ${marked.moves} moves. Grade ${grade(marked)} - Next banks ${score(marked)}.` : marked.lost ? marked.message : `Hint ${m.hints + 1}/${cap} (debt +${HINT_COST}): ${cellName(target)} is sea.`;
      return { model: { ...marked, message: text }, tape: "hint" };
    }
    case "undo": {
      if (m.won) return notice(m, SOLVED_DONE);
      if (m.lost) return notice(m, LOST_DONE);
      if (!m.undo.length) return notice(m, "ERROR: Nothing to undo.");
      const e = m.undo[m.undo.length - 1]; const marks = m.marks.slice(); marks[e.cell] = e.mark;
      return { model: { ...m, marks, undo: m.undo.slice(0, -1), debt: charge(m, UNDO_COST), message: `Undid the change to ${cellName(e.cell)} (debt +${UNDO_COST}).` }, tape: "undo" };
    }
    case "check": return notice(m, checkText(m));
    case "help": return notice(m, HELP);
    default: return notice(m, "ERROR: Not understood. Try help, or sea B3, dot B3, clear B3, B3 alone.");
  }
}
function apply(m, raw) {
  const r = applyCmd(m, parse(m, raw));
  return r.tape === "" ? { model: r.model, taped: false } : { model: { ...r.model, history: [...m.history, r.tape] }, taped: true };
}
const cellChar = (m, c) => m.clues[c] > 0 ? String(m.clues[c]) : [".", "#", "*"][m.marks[c]];
function gridLines(m) {
  const head = "   " + Array.from({ length: N }, (_, i) => " " + (i + 1)).join("");
  const rows = Array.from({ length: N }, (_, r) => String.fromCharCode(65 + r) + "  " + Array.from({ length: N }, (_, c) => " " + cellChar(m, r * N + c)).join(""));
  return [head, ...rows];
}
const islandText = m => clueCells(m).map(c => `${cellName(c)} ${islandSize(m, c)}/${m.clues[c]}${islandSize(m, c) > m.clues[c] ? "!" : ""}`);
// The legacy digest of the marks, mixed with the campaign state.
function hash(m) {
  const words = [...m.marks, m.won ? 1 : 0];
  const legacy = words.reduce((h, w) => xs(h ^ BigInt(w)), xs(m.puzzle ^ 6364136223846793005n));
  const campaign = BigInt(m.level > 0 ? m.level - 1 : 0) * 1000003n + BigInt(m.bank) * 1000033n + BigInt(m.hints) * 1000037n + (m.lost ? 1000081n : 0n) +
    BigInt(m.debt) * 1000039n + BigInt(m.attempt) * 1000061n + BigInt(m.losses) * 1000063n;
  return legacy ^ campaign;
}
function rec(m) {
  const sc = score(m);
  return {
    app_id: "nurikabe", seed: Number(m.seed), puzzle: m.puzzle.toString(),
    clues: clueCells(m).map(c => `${cellName(c)} ${m.clues[c]}`),
    cells: Array.from({ length: CELLS }, (_, c) => cellChar(m, c)).join(""),
    islands: islandText(m), sea: seaCount(m), sea_parts: seaParts(m), pools: pools(m),
    moves: m.moves, level: m.level, bank: m.bank, hints: m.hints, strikes: m.strikes,
    debt: m.debt, attempt: m.attempt + 1, losses: m.losses, won: m.won, lost: m.lost,
    grade: grade(m), score: sc, total_score: m.bank + sc,
    message: m.message, board: gridLines(m).join("\n"), hash: hash(m).toString(), history_length: m.history.length,
  };
}

const layoutText = m => m.owner.map(o => (o === SEA ? "#" : ".")).join("");
// The message rides in the snapshot; a refused command changes only that.
const settled = snap => { const { message, ...rest } = JSON.parse(snap); return JSON.stringify(rest); };
let checked = 0;
function agree(app, ref, label) {
  const got = app.records(), want = rec(ref);
  for (const key of Object.keys(want)) assert.deepEqual(got[key], want[key], `${label}: ${key}`);
  assert.equal(got.app_result.outcome, ref.won ? "won" : ref.lost ? "lost" : "in_progress", `${label}: outcome`);
  assert.equal(got.app_result.score, want.total_score, `${label}: campaign score`);
  assert.equal(app.view().split("\n").at(-1), "Buttons: " + buttons(ref).join(" "), `${label}: available buttons`);
  assert.deepEqual(JSON.parse(app.snapshot()), { version: 1, seed: want.seed, history: ref.history,
    hash: want.hash, message: ref.message }, `${label}: canonical save`);
  // The hidden layout never appears in the public records.
  assert.ok(!JSON.stringify(got).includes(layoutText(ref)), `${label}: layout leaked`);
  checked++;
}
function step(app, ref, cmd, label) {
  const before = app.snapshot();
  app.update(1, cmd);
  const r = apply(ref, cmd);
  if (!r.taped) assert.equal(settled(app.snapshot()), settled(before), `${label}: untaped ${cmd} changed state`);
  agree(app, r.model, `${label} after ${cmd}`);
  return r.model;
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
  // A seeded random session: sea, island marks, clears, cycles, clicks,
  // undo, hints, checks and the button row.
  let r = BigInt(seed) + 99n;
  const script = [];
  for (let k = 0; k < 60; k++) {
    r = xs(r);
    const cell = Number(r % 49n), kind = Number((r >> 16n) % 12n);
    const name = cellName(cell).toLowerCase();
    if (kind < 4) script.push(`sea ${name}`);
    else if (kind === 4) script.push(`dot ${name}`);
    else if (kind === 5) script.push(`clear ${name}`);
    else if (kind === 6) script.push(name);
    else if (kind === 7) script.push("undo");
    else if (kind === 8) script.push(["hint", "Check", "[help]"][cell % 3]);
    else if (kind === 9) script.push(click(9 + 7 * (cell % 7), 15));
    else script.push(click(4 + 2 * (cell % 7) + (kind === 11 ? 1 : 0), 1 + Math.floor(cell / 7)));
  }
  const { app, ref } = await drive(seed, script, `seed ${seed}`);
  const saved = app.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 5n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(), saved, `seed ${seed}: snapshot round trip`);
  assert.equal(resumed.view(), app.view(), `seed ${seed}: restored view`);

  // After a reset, painting the hidden sea wins; then edits stop.
  let cont = step(app, ref, "reset", `seed ${seed} solve`);
  resumed.update(1, "reset");
  // The pre-reset solution is invalid on a variant. Derive this one
  // independently from the new attempt, even when reset was refused.
  const solve = cont.owner.map((o, c) => `${o === SEA ? "sea" : "clear"} ${cellName(c).toLowerCase()}`);
  for (const cmd of solve) { cont = step(app, cont, cmd, `seed ${seed} solve`); resumed.update(1, cmd); }
  assert.equal(app.records().won, true, `seed ${seed}: painting the sea should win`);
  assert.equal(resumed.records().hash, app.records().hash, `seed ${seed}: restored game diverged`);
  for (const cmd of ["dot a1", "undo", "hint"]) cont = step(app, cont, cmd, `seed ${seed} solved`);
  // Next banks the score and raises the level.
  cont = step(app, cont, "next", `seed ${seed} next`);
  assert.equal(app.records().level, cont.level, `seed ${seed}: next level`);
}

// Fixed campaign examples keep the port accountable beyond random sessions.
const undo = await drive(0, ["sea a1", "sea a2", click(21, 15)], "undo debt");
assert.equal(undo.app.records().score, 5);
const retry = await drive(0, ["hint", "undo", "reset", "reset"], "retry debt");
assert.equal(retry.ref.attempt, 1);
assert.equal(retry.ref.debt, 60);
assert.equal(retry.ref.losses, 1);
assert.deepEqual(retry.app.records().clues, ["B1 6", "B6 5", "D4 4", "F1 4", "G5 1"]);
const loss = await drive(0, ["sea a5", "sea a6", "sea a7", "sea b3", "sea b7", "check", "next"], "strike loss");
assert.equal(loss.ref.losses, 1);
assert.equal(loss.ref.debt, 125);
const solution = init(0).owner.flatMap((o, c) => o === SEA ? ["sea " + cellName(c)] : []);
const bank = await drive(0, ["hint", ...solution, "next", "skip"], "debt paid before banking");
assert.equal(bank.ref.bank, 690);
assert.equal(bank.ref.level, 1);
assert.equal(bank.ref.debt, 50);
await drive(0, [click(13, 15), click(14, 15), click(9, 15), "h", "[hint]", "hint", click(9, 15),
  click(9, 8), click(31, 15)], "active labels and gaps");

// New puzzles, reset and every kind of refused input.
await drive(3, ["new", "sea a1", "new", "b2", "reset", "dot c3", "skip", "3c", "[Undo]"], "new and reset");
await drive(0, ["", "h1", "a8", "a4", "sea a4", "clear a1", "sea", "paint a1", "sea a1 b1", "undo", "reset", "fly", "{bad", click(3, 1), click(40, 1), click(4, 9), click(4, 0), click(60, 15)], "refused input");
const app = await WebWasmApp.instantiate(bytes, 0n);
assert.ok(app.view().includes("NURIKABE 7x7"));
console.log(`Nurikabe web WASM matched the reference after ${checked} checks across 5 seeds`);
