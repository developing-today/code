// Usage: node pkgs/id/apps/skyscrapers-puzzle/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the seeded latin square, the edge
// clues, the answer-counting solver that adds givens, and the move rules must
// match the browser WASM clues, givens, grid, messages and hash after every
// command; entering the hidden solution must win; and the public records must
// never reveal the solution.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/skyscrapers-puzzle-web.wasm", import.meta.url));
const M = (1n << 64n) - 1n;
const xs = s => { s = s === 0n ? 88172645463325252n : s; const a = (s ^ (s << 13n)) & M; const b = (a ^ (a >> 7n)) & M; return (b ^ (b << 17n)) & M; };
function perm(n, r) {
  const p = [...Array(n).keys()];
  for (let i = n - 1; i >= 1; i--) { r = xs(r); const j = Number(r % BigInt(i + 1)); [p[i], p[j]] = [p[j], p[i]]; }
  return [p, r];
}
const N = 5, CELLS = 25;
// Towers seen along a line of heights, counting each one taller than all before it.
const seen = hs => { let top = 0, n = 0; for (const h of hs) if (h > top) { top = h; n++; } return n; };
const rowOf = (v, y) => v.slice(y * N, y * N + N);
const colOf = (v, x) => [0, 1, 2, 3, 4].map(y => v[y * N + x]);
function cluesOf(sol) {
  const top = [], bottom = [], left = [], right = [];
  for (let i = 0; i < N; i++) {
    const c = colOf(sol, i), r = rowOf(sol, i);
    top.push(seen(c)); bottom.push(seen([...c].reverse())); left.push(seen(r)); right.push(seen([...r].reverse()));
  }
  return { top, bottom, left, right };
}
// Counts answers up to two, filling cells in reading order.
function solve(clues, start) {
  const found = [], v = Array(CELLS).fill(0);
  const fits = (c, d) => {
    const y = Math.floor(c / N), x = c % N;
    if (d > N - clues.left[y] + 1 + x || d > N - clues.right[y] + 1 + (N - 1 - x) || d > N - clues.top[x] + 1 + y || d > N - clues.bottom[x] + 1 + (N - 1 - y)) return false;
    for (let k = 0; k < x; k++) if (v[y * N + k] === d) return false;
    for (let k = 0; k < y; k++) if (v[k * N + x] === d) return false;
    v[c] = d;
    const row = rowOf(v, y).slice(0, x + 1), col = colOf(v, x).slice(0, y + 1);
    let ok = prefixOk(row, clues.left[y]) && prefixOk(col, clues.top[x]);
    if (ok && x === N - 1) ok = seen([...row].reverse()) === clues.right[y];
    if (ok && y === N - 1) ok = seen([...col].reverse()) === clues.bottom[x];
    v[c] = 0;
    return ok;
  };
  const go = c => {
    if (found.length >= 2) return;
    if (c === CELLS) { found.push([...v]); return; }
    for (let d = 1; d <= N; d++) {
      if (found.length >= 2) return;
      if (start[c] !== 0 && start[c] !== d) continue;
      if (!fits(c, d)) continue;
      v[c] = d; go(c + 1); v[c] = 0;
    }
  };
  go(0);
  return found;
}
const prefixOk = (hs, clue) => { const n = seen(hs); return n <= clue && (Math.max(...hs) < N || n === clue); };
function generate(puzzle) {
  let r = BigInt(puzzle) ^ 11400714819323198485n;
  let rows, cols, syms;
  [rows, r] = perm(N, r); [cols, r] = perm(N, r); [syms, r] = perm(N, r);
  const sol = [];
  for (let a = 0; a < N; a++) for (let b = 0; b < N; b++) sol.push(syms[(rows[a] + cols[b]) % N] + 1);
  const clues = cluesOf(sol);
  const givens = Array(CELLS).fill(false);
  for (let round = 0; round < CELLS; round++) {
    const found = solve(clues, sol.map((d, c) => (givens[c] ? d : 0)));
    if (found.length < 2) break;
    const other = found[0].every((d, c) => d === sol[c]) ? found[1] : found[0];
    givens[other.findIndex((d, c) => d !== sol[c])] = true;
  }
  return { sol, clues, givens };
}
const INTRO = "Place heights 1 to 5 once in every row and column so each edge clue counts the towers seen from it.";
const cellName = c => `${String.fromCharCode(65 + Math.floor(c / N))}${(c % N) + 1}`;
const maskDigits = m => { const d = [1, 2, 3, 4, 5].filter(k => m & (1 << k)); return d.length ? d.join("") : "none"; };
function puzzleModel(seed, puzzle) {
  const g = generate(puzzle);
  return { seed, puzzle, g, values: g.sol.map((d, c) => (g.givens[c] ? d : 0)), notes: Array(CELLS).fill(0), selected: CELLS, undo: [], moves: 0, won: false, message: INTRO, history: [] };
}
const init = seed => puzzleModel(BigInt(seed), BigInt(seed));
const clashes = (v, c) => v[c] !== 0 && v.some((w, i) => i !== c && w === v[c] && (Math.floor(i / N) === Math.floor(c / N) || i % N === c % N));
const conflicts = v => v.filter((_x, i) => clashes(v, i)).length;
const filled = v => v.filter(x => x).length;
// The four clue lines as [clue, heights read from that edge].
const lines = (m) => {
  const out = [], v = m.values, cl = m.g.clues;
  for (let i = 0; i < N; i++) {
    const col = [0, 1, 2, 3, 4].map(y => v[y * N + i]), row = v.slice(i * N, i * N + N);
    out.push([cl.top[i], col], [cl.bottom[i], [...col].reverse()], [cl.left[i], row], [cl.right[i], [...row].reverse()]);
  }
  return out;
};
const cluesOff = m => lines(m).filter(([c, hs]) => hs.every(h => h) && seen(hs) !== c).length;
const solved = m => filled(m.values) === CELLS && conflicts(m.values) === 0 && cluesOff(m) === 0;
function place(m, cell, d) {
  const old = m.values[cell];
  if (m.won || m.g.givens[cell] || old === d) return null;
  const values = [...m.values]; values[cell] = d;
  const p = { ...m, values, undo: [...m.undo, { cell, value: old, notes: m.notes[cell] }], moves: m.moves + 1 };
  if (solved(p)) return { ...p, won: true, message: `Solved in ${p.moves} moves.` };
  if (d === 0) return { ...p, message: `Cleared ${cellName(cell)}.` };
  if (clashes(values, cell)) return { ...p, message: `${cellName(cell)} is ${d}, which repeats in its row or column.` };
  return { ...p, message: `${cellName(cell)} is ${d}.` };
}
const parseCell = w => /^[a-e][1-5]$/.test(w) ? (w.charCodeAt(0) - 97) * N + (w.charCodeAt(1) - 49) : CELLS;
const parseDigit = w => /^[0-5]$/.test(w) ? Number(w) : 6;
const parseMask = w => /^[1-5]{1,5}$/.test(w) ? [...w].reduce((m, ch) => m | (1 << Number(ch)), 0) : 0;
// Returns the next model, or null when rejected.
function apply(m, raw) {
  if (Buffer.byteLength(raw, "utf8") > 200) return null;
  const t0 = raw.trim();
  if (t0.startsWith("{")) {
    let d; try { d = JSON.parse(raw); } catch { return null; }
    const ok = d && d.type === "pointer" && d.event === "release" && d.button === "primary" && d.is_click === true && Number.isInteger(d.x) && Number.isInteger(d.y) && d.x >= 0 && d.y >= 0;
    if (!ok || d.x < 6 || d.x > 20 || d.y < 4 || d.y > 8) return null;
    return select(m, (d.y - 4) * N + Math.floor((d.x - 6) / 3));
  }
  const t = t0.toLowerCase(), a = t.split(" ").filter(Boolean);
  let next = null, entry;
  if (t === "reset") { const n = init(m.seed); return same(n, m) ? null : n; }
  if (t === "new") { next = { ...puzzleModel(m.seed, xs(m.puzzle)), message: "New puzzle." }; entry = "new"; }
  else if (t === "undo") {
    if (m.won || !m.undo.length) return null;
    const e = m.undo[m.undo.length - 1], values = [...m.values], notes = [...m.notes];
    values[e.cell] = e.value; notes[e.cell] = e.notes;
    next = { ...m, values, notes, undo: m.undo.slice(0, -1), message: `Undid the last change to ${cellName(e.cell)}.` }; entry = "undo";
  } else if (a.length === 1 && parseDigit(a[0]) <= N) {
    if (m.selected === CELLS) return null;
    next = place(m, m.selected, parseDigit(a[0])); entry = `${cellName(m.selected)} ${parseDigit(a[0])}`;
  } else if (a.length === 2 && parseCell(a[0]) < CELLS && parseDigit(a[1]) <= N) {
    next = place(m, parseCell(a[0]), parseDigit(a[1])); entry = `${cellName(parseCell(a[0]))} ${parseDigit(a[1])}`;
  } else if (a.length === 2 && a[0] === "clear" && parseCell(a[1]) < CELLS) {
    next = place(m, parseCell(a[1]), 0); entry = `${cellName(parseCell(a[1]))} 0`;
  } else if (a.length === 2 && a[0] === "select" && parseCell(a[1]) < CELLS) {
    return select(m, parseCell(a[1]));
  } else if (a.length === 3 && a[0] === "note" && parseCell(a[1]) < CELLS && parseMask(a[2])) {
    const c = parseCell(a[1]), mask = parseMask(a[2]);
    if (m.won || m.values[c] !== 0) return null;
    const notes = [...m.notes]; notes[c] = m.notes[c] ^ mask;
    next = { ...m, notes, undo: [...m.undo, { cell: c, value: 0, notes: m.notes[c] }], message: `Pencil marks in ${cellName(c)}: ${maskDigits(notes[c])}.` };
    entry = `note ${cellName(c)} ${maskDigits(mask)}`;
  } else return null;
  if (!next || same(next, m)) return null;
  return { ...next, history: [...m.history, entry] };
}
function select(m, c) {
  if (c === m.selected) return null;
  return { ...m, selected: c, message: `Selected ${cellName(c)}.`, history: [...m.history, `select ${cellName(c)}`] };
}
function same(a, b) {
  return a.puzzle === b.puzzle && a.values.join() === b.values.join() && a.notes.join() === b.notes.join() && a.selected === b.selected &&
    a.undo.length === b.undo.length && a.moves === b.moves && a.won === b.won && a.message === b.message && a.history.length === b.history.length;
}
function hash(m) {
  let h = xs(m.puzzle ^ 7046029254386353131n);
  for (const w of [...m.values, ...m.notes, m.selected, m.won ? 1 : 0]) h = xs(h ^ BigInt(w));
  return h.toString();
}
function grid(m) {
  const cell = c => {
    const v = m.values[c], shown = v === 0 ? (m.notes[c] ? "*" : ".") : String(v);
    if (c === m.selected) return `[${shown}]`;
    if (m.g.givens[c]) return `(${shown})`;
    return ` ${shown} `;
  };
  const edge = ds => "      " + ds.map(d => ` ${d} `).join("");
  const border = "     +" + "-".repeat(3 * N) + "+";
  const out = [edge([1, 2, 3, 4, 5]), edge(m.g.clues.top), border];
  for (let y = 0; y < N; y++) out.push(`${String.fromCharCode(65 + y)}  ${m.g.clues.left[y]} |${[0, 1, 2, 3, 4].map(x => cell(y * N + x)).join("")}| ${m.g.clues.right[y]}`);
  out.push(border, edge(m.g.clues.bottom));
  return out.map(l => l.trimEnd());
}
function view(m) {
  const state = m.won ? "solved" : "playing";
  return [`SKYSCRAPERS 5x5  seed=${m.seed}  puzzle ${m.puzzle}  ${state}`, ...grid(m), `Filled ${filled(m.values)}/25 · Conflicts ${conflicts(m.values)} · Clues off ${cluesOff(m)} · Moves ${m.moves}`, m.message, HELP].join("\n");
}
const HELP = "B3 5 places a height, B3 0 or clear B3 empties a cell, note B3 125 toggles pencil marks, select B3 then 5, undo, new, reset";
function rec(m) {
  const cl = m.g.clues;
  return { puzzle: m.puzzle.toString(), top: cl.top.join(""), bottom: cl.bottom.join(""), left: cl.left.join(""), right: cl.right.join(""),
    givens: m.g.givens.map((g, c) => (g ? cellName(c) : null)).filter(Boolean), values: m.values.join(""),
    notes: m.notes.map(x => (x ? maskDigits(x) : "")), selected: m.selected === CELLS ? null : cellName(m.selected), filled: filled(m.values),
    conflicts: conflicts(m.values), clues_off: cluesOff(m), moves: m.moves, won: m.won, message: m.message, board: grid(m).join("\n"), hash: hash(m), history_length: m.history.length };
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
  assert.equal(app.view(), view(ref), `${label}: view`);
  for (const cmd of commands) {
    const before = app.snapshot();
    app.update(1, cmd);
    const next = apply(ref, cmd);
    if (next) ref = next;
    else assert.equal(app.snapshot(), before, `${label}: rejected ${cmd} changed state`);
    agree(app, ref, `${label} after ${cmd}`);
  }
  assert.equal(app.view(), view(ref), `${label}: view`);
  return { app, ref };
}
const click = (x, y) => JSON.stringify({ type: "pointer", event: "release", button: "primary", is_click: true, x, y });
for (const seed of [0, 1, 6, 34, 42, 2026]) {
  // A seeded random session: placements, clashes, notes, selection, undo, givens.
  let r = BigInt(seed) + 99n;
  const script = [];
  for (let k = 0; k < 60; k++) {
    r = xs(r);
    const cell = Number(r % 25n), d = Number((r >> 8n) % 6n), kind = Number((r >> 16n) % 10n);
    const name = cellName(cell).toLowerCase();
    if (kind < 5) script.push(`${name} ${d}`);
    else if (kind === 5) script.push(`note ${name} ${String(d || 3)}${String(((d + 2) % 5) + 1)}`);
    else if (kind === 6) script.push(`select ${name}`, String(d));
    else if (kind === 7) script.push("undo");
    else if (kind === 8) script.push(click(7 + 3 * (cell % 5), 4 + Math.floor(cell / 5)));
    else script.push(`clear ${name}`);
  }
  const { app, ref } = await drive(seed, script, `seed ${seed}`);
  const saved = app.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 5n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(), saved, `seed ${seed}: snapshot round trip`);
  assert.equal(resumed.view(), app.view(), `seed ${seed}: restored view`);
  // Entering the hidden solution over the session wins, and then edits stop.
  const solve = ref.g.sol.map((d, c) => `${cellName(c).toLowerCase()} ${d}`);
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
// Several new puzzles, reset and illegal input.
await drive(3, ["new", "a1 2", "new", "b2 3", "new", "new", "reset", "c3 4"], "new and reset");
const app = await WebWasmApp.instantiate(bytes, 9n);
for (const bad of ["", "f1 2", "a6 2", "a1 6", "a1 0", "5", "clear a1", "note a1 6", "note a1", "select z9", "undo", "reset", "fly", click(5, 4), click(21, 4), click(7, 3), click(7, 9)]) {
  const before = app.snapshot();
  app.update(1, bad);
  assert.equal(app.snapshot(), before, `illegal command changed state: ${bad}`);
}
assert.ok(app.view().includes("SKYSCRAPERS 5x5"));
// Every deal the reference makes has one answer under its clues and givens.
for (let s = 0; s < 200; s++) {
  const g = generate(s * 7919);
  const found = solve(g.clues, g.sol.map((d, c) => (g.givens[c] ? d : 0)));
  assert.deepEqual(found, [g.sol], `deal ${s * 7919} is not unique`);
}
console.log(`Skyscrapers web WASM matched the reference after ${checked} checks across 6 seeds`);
