// Usage: node pkgs/id/apps/kenken/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the seeded latin square, cage
// growth, cage labels and move rules must match the browser WASM cages, grid,
// messages and hash after every command; entering the hidden solution must
// win; and the public records must never reveal the solution.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/kenken-web.wasm", import.meta.url));

const M = (1n << 64n) - 1n;
const xs = s => { s = s === 0n ? 88172645463325252n : s; const a = (s ^ (s << 13n)) & M; const b = (a ^ (a >> 7n)) & M; return (b ^ (b << 17n)) & M; };
function perm(n, r) {
  const p = [...Array(n).keys()];
  for (let i = n - 1; i >= 1; i--) { r = xs(r); const j = Number(r % BigInt(i + 1)); [p[i], p[j]] = [p[j], p[i]]; }
  return [p, r];
}
const OPS = ["", "+", "-", "x", "/"];
function generate(seed) {
  let r = BigInt(seed) ^ 15111065706836454659n;
  let rows, cols, syms;
  [rows, r] = perm(6, r); [cols, r] = perm(6, r); [syms, r] = perm(6, r);
  const sol = [];
  for (let a = 0; a < 6; a++) for (let b = 0; b < 6; b++) sol.push(syms[(rows[a] + cols[b]) % 6] + 1);
  const owner = Array(36).fill(-1), cages = [];
  for (let cell = 0; cell < 36; cell++) {
    if (owner[cell] >= 0) continue;
    r = xs(r);
    const roll = Number(r % 20n);
    const size = roll < 2 ? 1 : roll < 11 ? 2 : roll < 18 ? 3 : 4;
    const id = cages.length, cells = [cell];
    owner[cell] = id;
    while (cells.length < size) {
      const cand = [];
      for (const m of cells) {
        const y = Math.floor(m / 6), x = m % 6;
        for (const [dx, dy] of [[1, 0], [0, 1], [-1, 0], [0, -1]]) {
          const nx = x + dx, ny = y + dy;
          if (nx < 0 || nx > 5 || ny < 0 || ny > 5) continue;
          const n = ny * 6 + nx;
          if (owner[n] < 0 && !cand.includes(n)) cand.push(n);
        }
      }
      if (!cand.length) break;
      r = xs(r);
      const pick = cand[Number(r % BigInt(cand.length))];
      owner[pick] = id; cells.push(pick);
    }
    cages.push({ cells });
  }
  for (const cage of cages) {
    const vals = cage.cells.map(c => sol[c]);
    if (vals.length === 1) { cage.op = 0; cage.target = vals[0]; continue; }
    r = xs(r);
    if (vals.length === 2) {
      const hi = Math.max(...vals), lo = Math.min(...vals), k = Number(r % 4n);
      if (k === 0 && hi % lo === 0) { cage.op = 4; cage.target = hi / lo; }
      else if (k <= 1) { cage.op = 2; cage.target = hi - lo; }
      else if (k === 2) { cage.op = 1; cage.target = hi + lo; }
      else { cage.op = 3; cage.target = hi * lo; }
    } else if (r % 2n === 0n) { cage.op = 1; cage.target = vals.reduce((a, b) => a + b, 0); }
    else { cage.op = 3; cage.target = vals.reduce((a, b) => a * b, 1); }
  }
  return { sol, owner, cages };
}
const label = c => `${c.target}${OPS[c.op]}`;
function cageHolds(cage, values) {
  const v = cage.cells.map(c => values[c]);
  if (v.some(d => d === 0)) return false;
  if (cage.op === 0) return v[0] === cage.target;
  if (cage.op === 1) return v.reduce((a, b) => a + b, 0) === cage.target;
  if (cage.op === 3) return v.reduce((a, b) => a * b, 1) === cage.target;
  const hi = Math.max(...v), lo = Math.min(...v);
  return cage.op === 2 ? hi - lo === cage.target : lo * cage.target === hi;
}
const cellName = c => `${String.fromCharCode(65 + Math.floor(c / 6))}${(c % 6) + 1}`;
const maskDigits = m => { const d = [1, 2, 3, 4, 5, 6].filter(k => m & (1 << k)); return d.length ? d.join("") : "none"; };
function puzzleModel(seed, puzzle) {
  const g = generate(puzzle);
  return { seed, puzzle, g, values: Array(36).fill(0), notes: Array(36).fill(0), selected: 36, undo: [], moves: 0, won: false,
    message: "Fill every row and column with 1 to 6 so each cage hits its target.", history: [] };
}
const init = seed => puzzleModel(BigInt(seed), BigInt(seed));
const clashes = (v, c) => v[c] !== 0 && v.some((w, i) => i !== c && w === v[c] && (Math.floor(i / 6) === Math.floor(c / 6) || i % 6 === c % 6));
const conflicts = v => v.filter((_x, i) => clashes(v, i)).length;
const filled = v => v.filter(x => x).length;
const solved = m => filled(m.values) === 36 && conflicts(m.values) === 0 && m.g.cages.every(c => cageHolds(c, m.values));
function place(m, cell, d) {
  const old = m.values[cell];
  if (m.won || old === d) return null;
  const values = [...m.values]; values[cell] = d;
  const p = { ...m, values, undo: [...m.undo, { cell, value: old, notes: m.notes[cell] }], moves: m.moves + 1 };
  if (solved(p)) return { ...p, won: true, message: `Solved in ${p.moves} moves.` };
  if (d === 0) return { ...p, message: `Cleared ${cellName(cell)}.` };
  if (clashes(values, cell)) return { ...p, message: `${cellName(cell)} is ${d}, which repeats in its row or column.` };
  return { ...p, message: `${cellName(cell)} is ${d}.` };
}
const parseCell = w => /^[a-f][1-6]$/.test(w) ? (w.charCodeAt(0) - 97) * 6 + (w.charCodeAt(1) - 49) : 36;
const parseDigit = w => /^[0-6]$/.test(w) ? Number(w) : 7;
const parseMask = w => /^[1-6]{1,6}$/.test(w) ? [...w].reduce((m, ch) => m | (1 << Number(ch)), 0) : 0;
// Returns the next model, or null when rejected.
function apply(m, raw) {
  if (raw.length > 200) return null;
  if (raw.trim().startsWith("{")) {
    let d; try { d = JSON.parse(raw); } catch { return null; }
    const ok = d.type === "pointer" && d.event === "release" && d.button === "primary" && d.is_click === true && Number.isInteger(d.x) && Number.isInteger(d.y) && d.x >= 0 && d.y >= 0;
    if (!ok || d.x < 2 || d.y < 3 || Math.floor((d.x - 2) / 7) >= 6 || Math.floor((d.y - 3) / 3) >= 6) return null;
    return select(m, Math.floor((d.y - 3) / 3) * 6 + Math.floor((d.x - 2) / 7));
  }
  const t = raw.trim().toLowerCase(), a = t.split(" ").filter(Boolean);
  let next = null, entry;
  if (t === "reset") { const n = init(m.seed); return same(n, m) ? null : n; }
  if (t === "new") { next = { ...puzzleModel(m.seed, xs(m.puzzle)), message: "New puzzle." }; entry = "new"; }
  else if (t === "undo") {
    if (m.won || !m.undo.length) return null;
    const e = m.undo[m.undo.length - 1], values = [...m.values], notes = [...m.notes];
    values[e.cell] = e.value; notes[e.cell] = e.notes;
    next = { ...m, values, notes, undo: m.undo.slice(0, -1), message: `Undid the last change to ${cellName(e.cell)}.` }; entry = "undo";
  } else if (a.length === 1 && parseDigit(a[0]) <= 6) {
    if (m.selected === 36) return null;
    next = place(m, m.selected, parseDigit(a[0])); entry = `${cellName(m.selected)} ${parseDigit(a[0])}`;
  } else if (a.length === 2 && parseCell(a[0]) < 36 && parseDigit(a[1]) <= 6) {
    next = place(m, parseCell(a[0]), parseDigit(a[1])); entry = `${cellName(parseCell(a[0]))} ${parseDigit(a[1])}`;
  } else if (a.length === 2 && a[0] === "clear" && parseCell(a[1]) < 36) {
    next = place(m, parseCell(a[1]), 0); entry = `${cellName(parseCell(a[1]))} 0`;
  } else if (a.length === 2 && a[0] === "select" && parseCell(a[1]) < 36) {
    return select(m, parseCell(a[1]));
  } else if (a.length === 3 && a[0] === "note" && parseCell(a[1]) < 36 && parseMask(a[2])) {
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
  let h = xs(m.puzzle ^ 6364136223846793005n);
  for (const w of [...m.values, ...m.notes, m.selected, m.won ? 1 : 0]) h = xs(h ^ BigInt(w));
  return h.toString();
}
const pad = (s, w) => s.padEnd(w, " ");
function grid(m) {
  const own = m.g.owner;
  const border = row => "  " + [0, 1, 2, 3, 4, 5].map(col => { const c = row * 6 + col; return row > 0 && row < 6 && own[c] === own[c - 6] ? "+      " : "+------"; }).join("") + "+";
  const wall = c => (c % 6 > 0 && own[c] === own[c - 1] ? " " : "|");
  const lab = c => { const cage = m.g.cages[own[c]]; return cage.cells[0] === c ? label(cage) : ""; };
  const val = c => {
    const v = m.values[c], shown = v === 0 ? "." : String(v);
    if (c === m.selected) return ` [${shown}]  `;
    if (v === 0 && m.notes[c]) return pad(maskDigits(m.notes[c]), 6);
    return `  ${shown}   `;
  };
  const lines = ["  " + [1, 2, 3, 4, 5, 6].map(d => `   ${d}   `).join("")];
  for (let row = 0; row < 6; row++) {
    const cells = [0, 1, 2, 3, 4, 5].map(col => row * 6 + col);
    lines.push(border(row), "  " + cells.map(c => wall(c) + pad(lab(c), 6)).join("") + "|", String.fromCharCode(65 + row) + " " + cells.map(c => wall(c) + val(c)).join("") + "|");
  }
  lines.push(border(6));
  return lines.join("\n");
}
function rec(m) {
  return { puzzle: m.puzzle.toString(), cages: m.g.cages.map(c => `${c.cells.map(cellName).join(" ")}: ${label(c)}`), values: m.values.join(""),
    notes: m.notes.map(x => (x ? maskDigits(x) : "")), selected: m.selected === 36 ? null : cellName(m.selected), filled: filled(m.values),
    conflicts: conflicts(m.values), moves: m.moves, won: m.won, message: m.message, board: grid(m), hash: hash(m), history_length: m.history.length };
}

let checked = 0;
function agree(app, ref, label) {
  const got = app.records(), want = rec(ref);
  for (const key of Object.keys(want)) assert.deepEqual(got[key], want[key], `${label}: ${key}`);
  assert.equal(got.app_result.outcome, ref.won ? "won" : "in_progress", `${label}: outcome`);
  // The hidden solution never appears in the public records.
  assert.ok(!JSON.stringify(got).includes(ref.g.sol.join("")) || ref.won || ref.values.join("") === ref.g.sol.join(""), `${label}: solution leaked`);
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
    const cell = Number(r % 36n), d = Number((r >> 8n) % 7n), kind = Number((r >> 16n) % 10n);
    const name = cellName(cell).toLowerCase();
    if (kind < 5) script.push(`${name} ${d}`);
    else if (kind === 5) script.push(`note ${name} ${String(d || 3)}${String(((d + 2) % 6) + 1)}`);
    else if (kind === 6) script.push(`select ${name}`, String(d));
    else if (kind === 7) script.push("undo");
    else if (kind === 8) script.push(click(3 + 7 * (cell % 6), 4 + 3 * Math.floor(cell / 6)));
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

// A new puzzle, reset and illegal input.
await drive(3, ["new", "a1 2", "new", "b2 3", "reset", "c3 4"], "new and reset");
const app = await WebWasmApp.instantiate(bytes, 9n);
for (const bad of ["", "g1 2", "a7 2", "a1 7", "a1 0", "5", "clear a1", "note a1 7", "note a1", "select z9", "undo", "reset", "fly", click(1, 3), click(60, 3), click(5, 2)]) {
  const before = app.snapshot();
  app.update(1, bad);
  assert.equal(app.snapshot(), before, `illegal command changed state: ${bad}`);
}
assert.ok(app.view().includes("KENKEN 6x6"));
console.log(`KenKen web WASM matched the reference after ${checked} checks across 5 seeds`);
