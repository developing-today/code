// Usage: node pkgs/id/apps/kenken/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the seeded latin square, cage
// growth, cage labels, move, mistake, hint and score rules must match the
// browser WASM cages, grid, counters, messages and hash after every command;
// entering the hidden solution must win; and the records never reveal it.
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
const MSG0 = "Fill every row and column with 1 to 6 so each cage hits its target.";
function puzzleModel(seed, puzzle) {
  const g = generate(puzzle);
  return { seed, puzzle, g, values: Array(36).fill(0), notes: Array(36).fill(0), selected: 36, undo: [], moves: 0, hints: 0, mistakes: 0, banked: 0, wins: 0, won: false, message: MSG0, history: [] };
}
const init = seed => puzzleModel(BigInt(seed), BigInt(seed));
const clashes = (v, c) => v[c] !== 0 && v.some((w, i) => i !== c && w === v[c] && (Math.floor(i / 6) === Math.floor(c / 6) || i % 6 === c % 6));
const conflicts = v => v.filter((_x, i) => clashes(v, i)).length;
const filled = v => v.filter(x => x).length;
const solved = m => filled(m.values) === 36 && conflicts(m.values) === 0 && m.g.cages.every(c => cageHolds(c, m.values));
const cageOf = (m, cell) => m.g.cages[m.g.owner[cell]];
// A cage is broken once it can no longer hit its target.
function cageBroken(cage, values) {
  const vals = cage.cells.map(c => values[c]), empty = vals.filter(v => v === 0).length, set = vals.length - empty;
  const sum = vals.reduce((a, b) => a + b, 0);
  if (empty === 0) return !cageHolds(cage, values);
  if (cage.op === 1) return sum + empty > cage.target;
  if (cage.op === 3) { const p = vals.reduce((a, v) => (v ? a * v : a), 1); return p > cage.target || cage.target % p !== 0; }
  if (cage.op === 2 && set === 1) return sum + cage.target > 6 && sum <= cage.target;
  if (cage.op === 4 && set === 1) return cage.target === 0 || (sum * cage.target > 6 && sum % cage.target !== 0);
  return false;
}
const cagesComplete = m => m.g.cages.filter(c => cageHolds(c, m.values)).length;
const brokenCages = m => m.g.cages.filter(c => cageBroken(c, m.values)).length;
// Live score: clean cells and cages earn; hints, mistakes and moves cost.
function puzzleScore(m) {
  const earned = (filled(m.values) - conflicts(m.values)) * 10 + cagesComplete(m) * 25 + (m.won ? 250 : 0);
  const penalties = m.hints * 30 + m.mistakes * 10 + m.moves;
  return earned > penalties ? earned - penalties : 0;
}
const score = m => m.banked + puzzleScore(m);
const NEXT = "Press next (or [Next]) for another puzzle.";
// A digit that repeats or breaks its cage is a mistake (-10).
function place(m, cell, d) {
  const old = m.values[cell];
  if (m.won || old === d) return m;
  const values = [...m.values]; values[cell] = d;
  const cage = cageOf(m, cell), name = cellName(cell);
  const clash = d !== 0 && clashes(values, cell), broken = d !== 0 && cageBroken(cage, values);
  const p = { ...m, values, undo: [...m.undo, { cell, value: old, notes: m.notes[cell] }], moves: m.moves + 1, mistakes: m.mistakes + (clash || broken ? 1 : 0) };
  if (solved(p)) { const done = { ...p, won: true, wins: m.wins + 1 }; return { ...done, message: `Solved in ${done.moves} moves. Score ${score(done)}. ${NEXT}` }; }
  if (d === 0) return { ...p, message: `Cleared ${name}.` };
  if (clash && broken) return { ...p, message: `${name} is ${d}, which repeats in its row or column and breaks cage ${label(cage)}. Mistake -10.` };
  if (clash) return { ...p, message: `${name} is ${d}, which repeats in its row or column. Mistake -10.` };
  if (broken) return { ...p, message: `${name} is ${d}, which breaks cage ${label(cage)} — it can no longer hit its target. Mistake -10.` };
  if (cageHolds(cage, values)) return { ...p, message: `${name} is ${d} — cage ${label(cage)} complete.` };
  return { ...p, message: `${name} is ${d}.` };
}
// A hint fills the first cell it can fill cleanly, else corrects a wrong one.
function hintCell(m) {
  const sol = m.g.sol;
  const clean = c => { const v = [...m.values]; v[c] = sol[c]; return sol[c] !== m.values[c] && !clashes(v, c) && !cageBroken(cageOf(m, c), v); };
  const first = keep => { for (let c = 0; c < 36; c++) if (keep(c)) return c; return 36; };
  const a = first(c => m.values[c] === 0 && clean(c));
  if (a < 36) return a;
  const b = first(c => m.values[c] !== 0 && clean(c));
  return b < 36 ? b : first(c => m.values[c] !== sol[c]);
}
function hint(m) {
  const cell = hintCell(m);
  if (m.won || cell === 36) return m;
  const d = m.g.sol[cell];
  const base = { ...place(m, cell, d), hints: m.hints + 1, mistakes: m.mistakes };
  const warn = clashes(base.values, cell) || cageBroken(cageOf(base, cell), base.values) ? " It still conflicts — an earlier entry needs fixing (check)." : "";
  return { ...base, message: base.won ? `Hint (-30): ${cellName(cell)} is ${d}. Solved! Score ${score(base)}. ${NEXT}` : `Hint (-30): ${cellName(cell)} is ${d}. Score ${score(base)}.${warn}` };
}
const checkText = m => m.won ? `Check: solved, score ${score(m)}. ${NEXT}`
  : `Check: ${conflicts(m.values)} conflicts, ${brokenCages(m)} broken cages, ${cagesComplete(m)}/${m.g.cages.length} cages complete, ${36 - filled(m.values)} cells empty. Score ${score(m)}.`;
const parseCell = w => /^[a-f][1-6]$/.test(w) ? (w.charCodeAt(0) - 97) * 6 + (w.charCodeAt(1) - 49) : 36;
const parseDigit = w => /^[0-6]$/.test(w) ? Number(w) : 7;
const parseMask = w => /^[1-6]{1,6}$/.test(w) ? [...w].reduce((m, ch) => m | (1 << Number(ch)), 0) : 0;
function parse(raw) {
  if (Buffer.byteLength(raw) > 200) return { k: "invalid" };
  const t = raw.trim().replace(/[A-Z]/g, ch => ch.toLowerCase()), a = t.split(" ").filter(Boolean);
  if (t.startsWith("{")) {
    let d; try { d = JSON.parse(raw); } catch { return { k: "invalid" }; }
    const ok = d && d.type === "pointer" && d.event === "release" && d.button === "primary" && d.is_click === true && Number.isInteger(d.x) && Number.isInteger(d.y) && d.x >= 0 && d.y >= 0;
    if (!ok || d.x < 2 || d.y < 3 || Math.floor((d.x - 2) / 7) >= 6 || Math.floor((d.y - 3) / 3) >= 6) return { k: "invalid" };
    return { k: "select", cell: Math.floor((d.y - 3) / 3) * 6 + Math.floor((d.x - 2) / 7) };
  }
  if (["reset", "restart", "[reset]"].includes(t)) return { k: "reset" };
  if (["new", "next", "[next]"].includes(t)) return { k: "new" };
  if (["undo", "[undo]"].includes(t)) return { k: "undo" };
  if (["hint", "[hint]"].includes(t)) return { k: "hint" };
  if (t === "check") return { k: "check" };
  if (a.length === 1 && parseDigit(a[0]) <= 6) return { k: "setsel", d: parseDigit(a[0]) };
  if (a.length === 2 && parseCell(a[0]) < 36 && parseDigit(a[1]) <= 6) return { k: "set", cell: parseCell(a[0]), d: parseDigit(a[1]) };
  if (a.length === 2 && a[0] === "clear" && parseCell(a[1]) < 36) return { k: "set", cell: parseCell(a[1]), d: 0 };
  if (a.length === 2 && a[0] === "select" && parseCell(a[1]) < 36) return { k: "select", cell: parseCell(a[1]) };
  if (a.length === 3 && a[0] === "note" && parseCell(a[1]) < 36 && parseMask(a[2])) return { k: "note", cell: parseCell(a[1]), mask: parseMask(a[2]) };
  return { k: "invalid" };
}
const isFresh = m => filled(m.values) === 0 && m.notes.every(x => x === 0) && m.selected === 36 && m.moves === 0 && m.hints === 0 && m.mistakes === 0 && !m.won;
function step(m, c) {
  switch (c.k) {
    case "reset": return isFresh(m) ? m : { ...puzzleModel(m.seed, m.puzzle), banked: m.banked, wins: m.wins, message: `Restarted this puzzle. Banked ${m.banked} kept.` };
    case "new": {
      const fresh = puzzleModel(m.seed, xs(m.puzzle));
      return m.won ? { ...fresh, banked: score(m), wins: m.wins, message: `Banked ${score(m)} points. Next puzzle — good luck!` } : { ...fresh, banked: m.banked, wins: m.wins, message: `New puzzle. Banked ${m.banked} kept.` };
    }
    case "set": return place(m, c.cell, c.d);
    case "setsel": return m.selected === 36 ? m : place(m, m.selected, c.d);
    case "note": {
      if (m.won || m.values[c.cell] !== 0) return m;
      const notes = [...m.notes]; notes[c.cell] = m.notes[c.cell] ^ c.mask;
      return { ...m, notes, undo: [...m.undo, { cell: c.cell, value: 0, notes: m.notes[c.cell] }], message: `Pencil marks in ${cellName(c.cell)}: ${maskDigits(notes[c.cell])}.` };
    }
    case "select": return c.cell === m.selected ? m : { ...m, selected: c.cell, message: `Selected ${cellName(c.cell)}.` };
    case "undo": {
      if (m.won || !m.undo.length) return m;
      const e = m.undo[m.undo.length - 1], values = [...m.values], notes = [...m.notes];
      values[e.cell] = e.value; notes[e.cell] = e.notes;
      return { ...m, values, notes, undo: m.undo.slice(0, -1), message: `Undid the last change to ${cellName(e.cell)}.` };
    }
    case "hint": return hint(m);
    case "check": return { ...m, message: checkText(m) };
    default: return m;
  }
}
function canonical(m, c) {
  switch (c.k) {
    case "set": return `${cellName(c.cell)} ${c.d}`;
    case "setsel": return `${cellName(m.selected)} ${c.d}`;
    case "note": return `note ${cellName(c.cell)} ${maskDigits(c.mask)}`;
    case "select": return `select ${cellName(c.cell)}`;
    default: return c.k;
  }
}
// Returns the next model, or null when the command changes nothing.
function apply(m, raw) {
  const c = parse(raw), next = step(m, c);
  if (same(next, m)) return null;
  return { ...next, history: [...m.history, canonical(m, c)] };
}
function same(a, b) {
  return a.puzzle === b.puzzle && a.values.join() === b.values.join() && a.notes.join() === b.notes.join() && a.selected === b.selected &&
    JSON.stringify(a.undo) === JSON.stringify(b.undo) && a.moves === b.moves && a.hints === b.hints && a.mistakes === b.mistakes &&
    a.banked === b.banked && a.wins === b.wins && a.won === b.won && a.message === b.message && a.history.length === b.history.length;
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
    conflicts: conflicts(m.values), broken_cages: brokenCages(m), cages_complete: cagesComplete(m), moves: m.moves, score: score(m), puzzle_score: puzzleScore(m),
    banked: m.banked, hints: m.hints, mistakes: m.mistakes, wins: m.wins, won: m.won, message: m.message, board: grid(m), hash: hash(m), history_length: m.history.length };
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
  // A seeded random session: placements, clashes, notes, selection, undo,
  // hints and checks.
  let r = BigInt(seed) + 99n;
  const script = [];
  for (let k = 0; k < 60; k++) {
    r = xs(r);
    const cell = Number(r % 36n), d = Number((r >> 8n) % 7n), kind = Number((r >> 16n) % 12n);
    const name = cellName(cell).toLowerCase();
    if (kind < 5) script.push(`${name} ${d}`);
    else if (kind === 5) script.push(`note ${name} ${String(d || 3)}${String(((d + 2) % 6) + 1)}`);
    else if (kind === 6) script.push(`select ${name}`, String(d));
    else if (kind === 7) script.push("undo");
    else if (kind === 8) script.push(click(3 + 7 * (cell % 6), 4 + 3 * Math.floor(cell / 6)));
    else if (kind === 9) script.push(`clear ${name}`);
    else script.push(kind === 10 ? "[Hint]" : "check");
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
  // Next banks the solved puzzle's score into a fresh puzzle.
  app.update(1, "next");
  cont = apply(cont, "next");
  agree(app, cont, `seed ${seed} next`);
  assert.ok(app.records().banked > 0, `seed ${seed}: next should bank the score`);
}

// A new puzzle, reset and illegal input.
await drive(3, ["new", "a1 2", "new", "b2 3", "reset", "c3 4", "Restart", "hint", "check", "check", "[Undo]"], "new and reset");
const app = await WebWasmApp.instantiate(bytes, 9n);
for (const bad of ["", "g1 2", "a7 2", "a1 7", "a1 0", "5", "clear a1", "note a1 7", "note a1", "select z9", "undo", "reset", "fly", click(1, 3), click(60, 3), click(5, 2)]) {
  const before = app.snapshot();
  app.update(1, bad);
  assert.equal(app.snapshot(), before, `illegal command changed state: ${bad}`);
}
assert.ok(app.view().includes("KENKEN 6x6"));
console.log(`KenKen web WASM matched the reference after ${checked} checks across 5 seeds`);
