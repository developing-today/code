// Usage: node pkgs/id/apps/kuromasu/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the seeded shading, the numbered
// sight counts and the budgeted uniqueness search must match the browser WASM
// numbers, marks, counters, messages and hash after every command; shading the
// hidden cells must win; every deal must have exactly one answer; and the
// public records must never reveal the hidden shading.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/kuromasu-web.wasm", import.meta.url));

// --- reference generator and solver ---
const N = 7, CELLS = 49;
const M64 = (1n << 64n) - 1n;
const xs = s => { if (s === 0n) s = 88172645463325252n; let a = s ^ ((s << 13n) & M64); let b = a ^ (a >> 7n); return b ^ ((b << 17n) & M64); };
const nbrs = c => { const x = c % N, y = Math.floor(c / N), o = []; if (x < N - 1) o.push(c + 1); if (y < N - 1) o.push(c + N); if (x > 0) o.push(c - 1); if (y > 0) o.push(c - N); return o; };
function component(ok, start) { const seen = Array(CELLS).fill(false); seen[start] = true; let f = [start]; while (f.length) { const nx = []; for (const c of f) for (const n of nbrs(c)) if (ok(n) && !seen[n]) { seen[n] = true; nx.push(n); } f = nx; } return seen.filter(Boolean).length; }
function parts(ok) { let p = 0; const seen = Array(CELLS).fill(false); for (let c = 0; c < CELLS; c++) if (ok(c) && !seen[c]) { p++; const s2 = Array(CELLS).fill(false); s2[c] = true; let f = [c]; seen[c] = true; while (f.length) { const nx = []; for (const k of f) for (const n of nbrs(k)) if (ok(n) && !s2[n]) { s2[n] = true; seen[n] = true; nx.push(n); } f = nx; } } return p; }
function perm(r, n) { const items = Array.from({ length: n }, (_, i) => i); for (let i = n - 1; i >= 1; i--) { r = xs(r); const j = Number(r % BigInt(i + 1)); [items[i], items[j]] = [items[j], items[i]]; } return { items, r }; }
// Steps right, down, left, up.
const DIRS = [[1, 0], [0, 1], [-1, 0], [0, -1]];
// Cells seen from c, the cell itself included, walking while pass(k) holds.
function sight(c, pass) {
  let n = 1;
  for (const [dx, dy] of DIRS) {
    let x = (c % N) + dx, y = Math.floor(c / N) + dy;
    while (x >= 0 && x < N && y >= 0 && y < N && pass(y * N + x)) { n++; x += dx; y += dy; }
  }
  return n;
}
// state: 0 undecided, 1 black, 2 white.
function fits(state, c, clues) {
  if (state[c] === 1) {
    if ((c % N > 0 && state[c - 1] === 1) || (c >= N && state[c - N] === 1)) return false;
    const open = k => state[k] !== 1;
    const total = state.filter(v => v !== 1).length;
    let start = c === 0 ? 1 : 0; while (state[start] === 1) start++;
    if (component(open, start) !== total) return false;
  }
  const x = c % N, y = Math.floor(c / N);
  for (let i = 0; i < N; i++) {
    for (const k of [y * N + i, i * N + x]) {
      const want = clues[k];
      if (want === 0) continue;
      const hi = sight(k, j => state[j] !== 1), lo = sight(k, j => state[j] === 2);
      if (lo > want || hi < want) return false;
    }
  }
  return true;
}
const BUDGET = 1000;
// Up to limit solutions, or null once the search has visited BUDGET cells.
function solve(clues, limit, budget = BUDGET) {
  const found = [];
  let visits = 0, over = false;
  const state = Array(CELLS).fill(0);
  function go(c) {
    visits++;
    if (visits > budget) { over = true; return; }
    if (found.length >= limit) return;
    if (c === CELLS) { found.push(state.map(v => v === 1)); return; }
    const opts = clues[c] > 0 ? [2] : [2, 1];
    for (const v of opts) {
      state[c] = v;
      if (fits(state, c, clues)) go(c + 1);
      if (found.length >= limit || over) break;
    }
    state[c] = 0;
  }
  go(0);
  return over ? null : found;
}
const counts = shade => Array.from({ length: CELLS }, (_, c) => (shade[c] ? 0 : sight(c, k => !shade[k])));
function generate(puzzle) {
  let r = xs(BigInt.asUintN(64, BigInt(puzzle)) ^ 11400714819323198485n);
  const target = 9 + Number(r % 5n);
  const shade = Array(CELLS).fill(false);
  let count = 0;
  for (let k = 0; k < 80; k++) {
    r = xs(r);
    const c = Number(r % 49n);
    if (count >= target || shade[c] || nbrs(c).some(n => shade[n])) continue;
    shade[c] = true;
    if (parts(k2 => !shade[k2]) === 1) count++; else shade[c] = false;
  }
  const seen = counts(shade);
  const whites = Array.from({ length: CELLS }, (_, c) => c).filter(c => !shade[c]);
  const order = perm(r, whites.length);
  const clues = Array(CELLS).fill(0);
  for (const i of order.items.slice(0, 6)) clues[whites[i]] = seen[whites[i]];
  let next = 6;
  for (let round = 0; round < CELLS; round++) {
    const sols = solve(clues, 2);
    if (sols === null) {
      while (clues[whites[order.items[next]]] > 0) next++;
      const c = whites[order.items[next]];
      clues[c] = seen[c];
      continue;
    }
    const alt = sols.find(s => s.some((v, c) => v !== shade[c]));
    if (!alt) break;
    let pick = -1;
    for (let c = 0; c < CELLS && pick < 0; c++) if (!shade[c] && alt[c]) pick = c;
    if (pick < 0) { const other = counts(alt); for (let c = 0; c < CELLS && pick < 0; c++) if (!shade[c] && !alt[c] && clues[c] === 0 && other[c] !== seen[c]) pick = c; }
    clues[pick] = seen[pick];
  }
  return { clues, shade };
}

// --- reference game ---
const cellName = c => String.fromCharCode(65 + Math.floor(c / N)) + (c % N + 1);
const HELP = "shade B3, keep B3 or clear B3 marks a cell, B3 alone cycles it, hint (-150), undo, next, new, reset";
const GOAL = "Goal: every number sees exactly its count of white cells, shaded cells never touch, and the white cells stay connected.";
const BUTTONS = "[Hint] [Undo] [Next] [Reset]";
const HINT_COST = 150;
const SOLVED_NOTE = "Solved. Type next for another puzzle.";
const INTRO = "Shade cells so each number sees exactly that many white cells along its row and column, itself included, no two shaded cells touch, and the white cells stay connected.";
function puzzleModel(seed, puzzle) {
  const g = generate(puzzle);
  return { seed: BigInt(seed), puzzle: BigInt.asUintN(64, BigInt(puzzle)), clues: g.clues, shade: g.shade, marks: Array(CELLS).fill(0), undo: [], moves: 0, hints: 0, won: false, message: INTRO, history: [] };
}
const init = seed => puzzleModel(seed, seed);
const white = (m, c) => m.marks[c] !== 1;
const shadedCount = m => m.marks.filter(v => v === 1).length;
const seenFrom = (m, c) => sight(c, k => white(m, k));
const clueCells = m => Array.from({ length: CELLS }, (_, c) => c).filter(c => m.clues[c] > 0);
const cluesOff = m => clueCells(m).filter(c => seenFrom(m, c) !== m.clues[c]).length;
const short = (m, c) => m.clues[c] > 0 && seenFrom(m, c) < m.clues[c];
function touches(m, c) { if (m.marks[c] !== 1) return false; const x = c % N; return (x > 0 && m.marks[c - 1] === 1) || (x < N - 1 && m.marks[c + 1] === 1) || (c >= N && m.marks[c - N] === 1) || (c + N < CELLS && m.marks[c + N] === 1); }
function touching(m) { let t = 0; for (let c = 0; c < CELLS; c++) if (m.marks[c] === 1) { if (c % N < N - 1 && m.marks[c + 1] === 1) t++; if (c + N < CELLS && m.marks[c + N] === 1) t++; } return t; }
const whiteParts = m => parts(c => white(m, c));
const solved = m => cluesOff(m) === 0 && touching(m) === 0 && whiteParts(m) === 1;
const shortCount = m => clueCells(m).filter(c => short(m, c)).length;
// Live score from the visible board only, so it never leaks the answer.
function score(m) {
  const parts = whiteParts(m);
  return (clueCells(m).length - cluesOff(m)) * 100 - touching(m) * 75 - (parts > 1 ? parts - 1 : 0) * 75 - shortCount(m) * 50 - m.hints * HINT_COST - m.moves * 2 + (m.won ? 1000 : 0);
}
function warningText(m) {
  const out = [];
  if (touching(m) > 0) out.push("shaded cells touch");
  if (shortCount(m) > 0) out.push("a number sees too few white cells");
  if (whiteParts(m) > 1) out.push(`white cells are split into ${whiteParts(m)} parts`);
  return out.join("; ");
}
const MARK = ["clear", "shade", "keep"];
function parseCell(w) { if (w.length !== 2) return -1; const r = w.charCodeAt(0) - 97, c = w.charCodeAt(1) - 49; return r >= 0 && r < N && c >= 0 && c < N ? r * N + c : -1; }
function parse(raw) {
  if (Buffer.byteLength(raw) > 200) return { k: "invalid" };
  const text = raw.trim().replace(/[A-Z]/g, ch => ch.toLowerCase());
  const args = text.split(" ").filter(a => a !== "");
  if (text.startsWith("{")) return event(raw);
  if (["reset", "new", "next", "hint", "undo"].includes(text)) return { k: text };
  if (args.length === 1 && parseCell(args[0]) >= 0) return { k: "cycle", cell: parseCell(args[0]) };
  if (args.length === 2 && MARK.includes(args[0]) && parseCell(args[1]) >= 0) return { k: "mark", cell: parseCell(args[1]), mark: MARK.indexOf(args[0]) };
  return { k: "invalid" };
}
function event(raw) {
  let d; try { d = JSON.parse(raw); } catch { return { k: "invalid" }; }
  if (!d || typeof d !== "object") return { k: "invalid" };
  const num = v => typeof v === "number" && Number.isInteger(v) && v >= 0;
  if (!(d.type === "pointer" && d.event === "release" && d.button === "primary" && d.is_click === true && num(d.x) && num(d.y))) return { k: "invalid" };
  const { x, y } = d;
  if (x >= 3 && y >= 1 && Math.floor((x - 3) / 3) < N && y - 1 < N) return { k: "cycle", cell: (y - 1) * N + Math.floor((x - 3) / 3) };
  return { k: "invalid" };
}
function setMark(m, cell, mark) {
  const old = m.marks[cell];
  if (m.won || m.clues[cell] > 0 || old === mark) return m;
  const marks = m.marks.slice(); marks[cell] = mark;
  const p = { ...m, marks, undo: [...m.undo, { cell, mark: old }], moves: m.moves + 1 };
  if (solved(p)) { const w = { ...p, won: true }; return { ...w, message: `Solved in ${w.moves} moves. Score ${score(w)}. Type next for another puzzle.` }; }
  const base = mark === 1 ? `${cellName(cell)} is shaded.` : mark === 2 ? `${cellName(cell)} is kept white.` : `Cleared ${cellName(cell)}.`;
  const warn = warningText(p);
  return { ...p, message: warn ? `${base} Warning: ${warn}.` : base };
}
// A hint clears a wrong shade, else shades a missing one, else keeps a white cell.
function hintTarget(m) {
  const all = Array.from({ length: CELLS }, (_, c) => c);
  const wrong = all.find(c => m.marks[c] === 1 && !m.shade[c]);
  if (wrong !== undefined) return { cell: wrong, mark: 0 };
  const missing = all.find(c => m.shade[c] && m.marks[c] !== 1);
  if (missing !== undefined) return { cell: missing, mark: 1 };
  const unknown = all.find(c => !m.shade[c] && m.clues[c] === 0 && m.marks[c] === 0);
  return unknown !== undefined ? { cell: unknown, mark: 2 } : null;
}
function hint(m) {
  const t = hintTarget(m);
  if (m.won || !t) return m;
  const marked = setMark({ ...m, hints: m.hints + 1 }, t.cell, t.mark);
  if (marked.won) return { ...marked, message: `${marked.message} Hint cost ${HINT_COST}.` };
  const what = t.mark === 1 ? "is shaded" : t.mark === 2 ? "stays white" : "is not shaded (cleared)";
  const warn = warningText(marked);
  return { ...marked, message: `Hint (-${HINT_COST}): ${cellName(t.cell)} ${what}. Score ${score(marked)}.${warn ? ` Warning: ${warn}.` : ""}` };
}
function applyCmd(m, cmd) {
  switch (cmd.k) {
    case "reset": {
      if (m.marks.every(v => v === 0) && m.moves === 0 && m.hints === 0 && !m.won) return m;
      const fresh = puzzleModel(m.seed, m.puzzle);
      return { ...fresh, message: `Puzzle reset. Score ${score(fresh)}.` };
    }
    case "new": return { ...puzzleModel(m.seed, xs(m.puzzle)), message: "New puzzle." };
    case "next": return { ...puzzleModel(m.seed, xs(m.puzzle)), message: "Next puzzle." };
    case "hint": return hint(m);
    case "mark": return setMark(m, cmd.cell, cmd.mark);
    case "cycle": return setMark(m, cmd.cell, (m.marks[cmd.cell] + 1) % 3);
    case "undo": { if (m.won || !m.undo.length) return m; const e = m.undo[m.undo.length - 1]; const marks = m.marks.slice(); marks[e.cell] = e.mark; return { ...m, marks, undo: m.undo.slice(0, -1), message: `Undid the change to ${cellName(e.cell)}.` }; }
    default: return m;
  }
}
// Why a command changed nothing: shown as the message, never taped.
function feedback(m, cmd) {
  switch (cmd.k) {
    case "invalid": return "Not a command. Try shade B3, keep B3, hint, undo, next or reset.";
    case "undo": return m.won ? SOLVED_NOTE : "Nothing to undo.";
    case "hint": return m.won ? SOLVED_NOTE : "No hint needed.";
    case "reset": return "Already a fresh puzzle.";
    case "mark": case "cycle": return m.won ? SOLVED_NOTE : m.clues[cmd.cell] > 0 ? `${cellName(cmd.cell)} holds a number and stays white.` : "That mark is already there.";
    default: return "";
  }
}
function canonical(cmd, next) {
  if (["reset", "new", "next", "hint", "undo"].includes(cmd.k)) return cmd.k;
  return `${MARK[next.marks[cmd.cell]]} ${cellName(cmd.cell)}`;
}
const same = (a, b) => JSON.stringify(a, (k, v) => (typeof v === "bigint" ? v.toString() : v)) === JSON.stringify(b, (k, v) => (typeof v === "bigint" ? v.toString() : v));
function update(m, raw) {
  const cmd = parse(raw), next = applyCmd(m, cmd);
  if (same(next, m)) {
    const note = feedback(m, cmd);
    return note === "" || note === m.message ? m : { ...m, message: note };
  }
  return { ...next, history: [...m.history, canonical(cmd, next)] };
}
function cellText(m, c) {
  if (m.clues[c] > 0) return (short(m, c) ? "!" : " ") + String(m.clues[c]).padStart(2, " ");
  if (m.marks[c] === 1) return touches(m, c) ? "!##" : " ##";
  return m.marks[c] === 2 ? "  o" : "  .";
}
function gridLines(m) {
  const cols = Array.from({ length: N }, (_, i) => i);
  const head = "   " + cols.map(i => "  " + (i + 1)).join("");
  return [head, ...cols.map(row => String.fromCharCode(65 + row) + "  " + cols.map(col => cellText(m, row * N + col)).join(""))];
}
function hash(m) {
  const words = [...m.marks, m.won ? 1 : 0];
  let h = xs(m.puzzle ^ 1442695040888963407n);
  for (const w of words) h = xs(h ^ BigInt(w));
  return h;
}
const status = m => `Score ${score(m)} · Shaded ${shadedCount(m)} · Clues off ${cluesOff(m)} · Touching ${touching(m)} · White parts ${whiteParts(m)} · Hints ${m.hints} · Moves ${m.moves}`;
function view(m) {
  const title = `KUROMASU 7x7  seed=${m.seed}  puzzle ${m.puzzle}  ${m.won ? "solved" : "solving"}`;
  return [title, ...gridLines(m), status(m), m.message, GOAL, BUTTONS, HELP].join("\n");
}
const solveCommands = m => m.shade.map((s, c) => [s, c]).filter(([s]) => s).map(([, c]) => `shade ${cellName(c)}`);
const play = (seed, cmds) => cmds.reduce((m, c) => update(m, c), init(seed));
const shadeText = m => m.shade.map(s => (s ? "#" : ".")).join("");

function rec(m) {
  return {
    app_id: "kuromasu", seed: Number(m.seed), puzzle: m.puzzle.toString(),
    clues: m.clues.join(","),
    cells: m.marks.map(v => [".", "#", "o"][v]).join(""),
    shaded: shadedCount(m), clues_off: cluesOff(m), touching: touching(m), white_parts: whiteParts(m),
    moves: m.moves, hints: m.hints, score: score(m), won: m.won, message: m.message, board: gridLines(m).join("\n"), hash: hash(m).toString(), history_length: m.history.length,
  };
}

// Feedback for a refused command changes only the message, which the snapshot carries.
const settled = snap => { const { message, ...rest } = JSON.parse(snap); return JSON.stringify(rest); };
let checked = 0;
function agree(app, ref, label) {
  const got = app.records(), want = rec(ref);
  for (const key of Object.keys(want)) assert.deepEqual(got[key], want[key], `${label}: ${key}`);
  assert.equal(got.app_result.outcome, ref.won ? "won" : "in_progress", `${label}: outcome`);
  assert.equal(app.view(), view(ref), `${label}: view`);
  // The hidden shading never appears in the public records unless the player's own marks match it.
  if (want.cells !== shadeText(ref)) assert.ok(!JSON.stringify(got).includes(shadeText(ref)), `${label}: shading leaked`);
  checked++;
}
async function drive(seed, commands, label) {
  const app = await WebWasmApp.instantiate(bytes, BigInt(seed));
  let ref = init(seed);
  agree(app, ref, `${label} start`);
  for (const cmd of commands) {
    const before = app.snapshot();
    app.update(1, cmd);
    const next = update(ref, cmd);
    if (next.history === ref.history) assert.equal(settled(app.snapshot()), settled(before), `${label}: untaped ${cmd} changed state`);
    ref = next;
    agree(app, ref, `${label} after ${cmd}`);
  }
  return { app, ref };
}

const click = (x, y) => JSON.stringify({ type: "pointer", event: "release", button: "primary", is_click: true, x, y });
for (const seed of [0, 1, 7, 42, 2026]) {
  // A seeded random session: shading, keep marks, clears, cycles, clicks, undo, hints.
  let r = BigInt(seed) + 99n;
  const script = [];
  for (let k = 0; k < 60; k++) {
    r = xs(r);
    const cell = Number(r % 49n), kind = Number((r >> 16n) % 10n);
    const name = cellName(cell).toLowerCase();
    if (kind < 4) script.push(`shade ${name}`);
    else if (kind === 4) script.push(`keep ${name}`);
    else if (kind === 5) script.push(`clear ${name}`);
    else if (kind === 6) script.push(name);
    else if (kind === 7) script.push(k % 3 ? "undo" : "hint");
    else script.push(click(3 + 3 * (cell % 7) + Number((r >> 24n) % 3n), 1 + Math.floor(cell / 7)));
  }
  const { app, ref } = await drive(seed, script, `seed ${seed}`);
  const saved = app.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 5n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(), saved, `seed ${seed}: snapshot round trip`);
  assert.equal(resumed.view(), app.view(), `seed ${seed}: restored view`);

  // Shading the hidden cells and clearing every other mark wins, then edits stop.
  const solution = ref.shade.map((s, c) => `${s ? "shade" : "clear"} ${cellName(c).toLowerCase()}`);
  let cont = ref;
  for (const cmd of solution) { app.update(1, cmd); resumed.update(1, cmd); cont = update(cont, cmd); agree(app, cont, `seed ${seed} solving`); }
  assert.equal(app.records().won, true, `seed ${seed}: shading the hidden cells should win`);
  assert.equal(resumed.records().hash, app.records().hash, `seed ${seed}: restored game diverged`);
  const before = settled(app.snapshot());
  for (const cmd of ["keep a1", "undo", "hint"]) { app.update(1, cmd); cont = update(cont, cmd); agree(app, cont, `seed ${seed} solved`); }
  assert.equal(settled(app.snapshot()), before, `seed ${seed}: a solved grid must not change`);
  app.update(1, "next");
  agree(app, update(cont, "next"), `seed ${seed} next`);
}

// Every one of 40 seeded puzzles has exactly one answer, its hidden shading,
// even with a search budget far above the generator's, and shading it wins.
for (let i = 0; i < 40; i++) {
  const s = i * 104729 + 5, m = init(s);
  const found = solve(m.clues, 2, 5000000);
  assert.ok(found && found.length === 1 && found[0].every((v, c) => v === m.shade[c]), `seed ${s} should have one answer`);
  assert.ok(m.clues.every((n, c) => n === 0 || (!m.shade[c] && n === sight(c, k => !m.shade[k]))), `seed ${s} numbers should match the shading`);
  assert.ok(play(s, solveCommands(m)).won, `seed ${s} should solve`);
  checked++;
}

// New puzzles, reset and illegal input.
await drive(3, ["new", "shade a1", "new", "b2", "reset", "keep c3", "reset", "reset", "next"], "new and reset");
// Refused input answers with a notice and changes nothing else.
await drive(0, ["", "h1", "a8", "shade", "clear a1", "paint a1", "shade a1 b1", "undo", "reset", "fly", "shade a4", "a4", click(2, 1), click(40, 1), click(3, 9), click(3, 0), click(12, 1)], "refused input");
const app = await WebWasmApp.instantiate(bytes, 0n);
assert.ok(app.view().includes("KUROMASU 7x7"));
console.log(`Kuromasu web WASM matched the reference after ${checked} checks across 5 seeds`);
