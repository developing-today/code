// Usage: node pkgs/id/apps/hitori/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the seeded Latin square, hidden
// shading, repeat digits and Hitori rules must match the browser WASM digits,
// marks, counters, messages and hash after every command; shading the hidden
// cells must win; and the public records must never reveal the hidden shading.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/hitori-web.wasm", import.meta.url));

// --- reference generator ---
const N = 7, CELLS = 49;
const M64 = (1n << 64n) - 1n;
const xs = s => { if (s === 0n) s = 88172645463325252n; let a = s ^ ((s << 13n) & M64); let b = a ^ (a >> 7n); return b ^ ((b << 17n) & M64); };
const nbrs = c => { const x = c % N, y = Math.floor(c / N), o = []; if (x < N - 1) o.push(c + 1); if (y < N - 1) o.push(c + N); if (x > 0) o.push(c - 1); if (y > 0) o.push(c - N); return o; };
function component(ok, start) { const seen = new Set([start]); let f = [start]; while (f.length) { const nx = []; for (const c of f) for (const n of nbrs(c)) if (ok(n) && !seen.has(n)) { seen.add(n); nx.push(n); } f = nx; } return [...seen].sort((a, b) => a - b); }
function parts(ok) { let p = 0; const seen = new Set(); for (let c = 0; c < CELLS; c++) if (ok(c) && !seen.has(c)) { p++; for (const k of component(ok, c)) seen.add(k); } return p; }
function perm(r, n) { const items = Array.from({ length: n }, (_, i) => i); for (let i = n - 1; i >= 1; i--) { r = xs(r); const j = Number(r % BigInt(i + 1)); [items[i], items[j]] = [items[j], items[i]]; } return { items, r }; }
function generate(puzzle) {
  const r0 = BigInt.asUintN(64, BigInt(puzzle)) ^ 11400714819323198485n;
  const rows = perm(r0, N), cols = perm(rows.r, N), syms = perm(cols.r, N);
  const latin = Array.from({ length: CELLS }, (_, c) => syms.items[(rows.items[Math.floor(c / N)] + cols.items[c % N]) % N] + 1);
  let r = xs(syms.r);
  const target = 11 + Number(r % 5n);
  const shade = Array(CELLS).fill(false);
  let count = 0;
  for (let k = 0; k < 80; k++) {
    r = xs(r);
    const c = Number(r % 49n);
    if (count >= target || shade[c] || nbrs(c).some(n => shade[n])) continue;
    shade[c] = true;
    if (parts(k2 => !shade[k2]) === 1) count++; else shade[c] = false;
  }
  const digits = latin.slice();
  for (let c = 0; c < CELLS; c++) {
    if (!shade[c]) continue;
    const x = c % N, y = Math.floor(c / N), cands = [];
    for (let i = 0; i < N; i++) { const k = y * N + i; if (!shade[k] && !cands.includes(latin[k])) cands.push(latin[k]); }
    for (let i = 0; i < N; i++) { const k = i * N + x; if (!shade[k] && !cands.includes(latin[k])) cands.push(latin[k]); }
    r = xs(r);
    digits[c] = cands[Number(r % BigInt(cands.length))];
  }
  return { digits, shade };
}

// --- reference game ---
const cellName = c => String.fromCharCode(65 + Math.floor(c / N)) + (c % N + 1);
const HELP = "shade B3, keep B3 or clear B3 marks a cell, B3 alone cycles it, undo, new, reset";
const INTRO = "Shade cells so no number repeats among the white cells of a row or column, no two shaded cells touch, and the white cells stay connected.";
function puzzleModel(seed, puzzle) {
  const g = generate(puzzle);
  return { seed: BigInt(seed), puzzle: BigInt.asUintN(64, BigInt(puzzle)), digits: g.digits, shade: g.shade, marks: Array(CELLS).fill(0), undo: [], moves: 0, won: false, message: INTRO, history: [] };
}
const init = seed => puzzleModel(seed, seed);
const white = (m, c) => m.marks[c] !== 1;
const shadedCount = m => m.marks.filter(v => v === 1).length;
function repeated(m, c) {
  if (!white(m, c)) return false;
  const x = c % N, y = Math.floor(c / N);
  for (let i = 0; i < N; i++) {
    const a = y * N + i, b = i * N + x;
    if (a !== c && white(m, a) && m.digits[a] === m.digits[c]) return true;
    if (b !== c && white(m, b) && m.digits[b] === m.digits[c]) return true;
  }
  return false;
}
const repeats = m => Array.from({ length: CELLS }, (_, c) => c).filter(c => repeated(m, c)).length;
function touching(m) { let t = 0; for (let c = 0; c < CELLS; c++) if (m.marks[c] === 1) { if (c % N < N - 1 && m.marks[c + 1] === 1) t++; if (c + N < CELLS && m.marks[c + N] === 1) t++; } return t; }
const whiteParts = m => parts(c => white(m, c));
const solved = m => repeats(m) === 0 && touching(m) === 0 && whiteParts(m) === 1;
const MARK = ["clear", "shade", "keep"];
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
  if (x >= 3 && y >= 1 && Math.floor((x - 3) / 2) < N && y - 1 < N) return { k: "cycle", cell: (y - 1) * N + Math.floor((x - 3) / 2) };
  return null;
}
function setMark(m, cell, mark) {
  const old = m.marks[cell];
  if (m.won || old === mark) return null;
  const marks = m.marks.slice(); marks[cell] = mark;
  const p = { ...m, marks, undo: [...m.undo, { cell, mark: old }], moves: m.moves + 1 };
  if (solved(p)) return { ...p, won: true, message: `Solved in ${p.moves} moves.` };
  const msg = mark === 1 ? `${cellName(cell)} is shaded.` : mark === 2 ? `${cellName(cell)} is kept white.` : `Cleared ${cellName(cell)}.`;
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
function canonical(cmd, next) {
  if (cmd.k === "new") return "new";
  if (cmd.k === "undo") return "undo";
  return `${MARK[next.marks[cmd.cell]]} ${cellName(cmd.cell)}`;
}
const same = (a, b) => JSON.stringify(a, (k, v) => (typeof v === "bigint" ? v.toString() : v)) === JSON.stringify(b, (k, v) => (typeof v === "bigint" ? v.toString() : v));
function update(m, raw) {
  const cmd = parse(raw); if (!cmd) return m;
  const next = applyCmd(m, cmd); if (!next || same(next, m)) return m;
  if (cmd.k === "reset") return next;
  return { ...next, history: [...m.history, canonical(cmd, next)] };
}
const marker = (m, c) => (m.marks[c] === 1 ? "#" : repeated(m, c) ? "!" : m.marks[c] === 2 ? "o" : " ");
function gridLines(m) {
  const cols = Array.from({ length: N }, (_, i) => i);
  const head = "   " + cols.map(i => " " + (i + 1)).join("");
  return [head, ...cols.map(row => String.fromCharCode(65 + row) + "  " + cols.map(col => marker(m, row * N + col) + m.digits[row * N + col]).join(""))];
}
function hash(m) {
  const words = [...m.marks, m.won ? 1 : 0];
  let h = xs(m.puzzle ^ 6364136223846793005n);
  for (const w of words) h = xs(h ^ BigInt(w));
  return h;
}
const status = m => `Shaded ${shadedCount(m)} · Repeats ${repeats(m)} · Touching ${touching(m)} · White parts ${whiteParts(m)} · Moves ${m.moves}`;
function view(m) {
  const title = `HITORI 7x7  seed=${m.seed}  puzzle ${m.puzzle}  ${m.won ? "solved" : "solving"}`;
  return `${title}\n${gridLines(m).join("\n")}\n${status(m)}\n${m.message}\n${HELP}`;
}
const solveCommands = m => m.shade.map((s, c) => [s, c]).filter(([s]) => s).map(([, c]) => `shade ${cellName(c)}`);
const play = (seed, cmds) => cmds.reduce((m, c) => update(m, c), init(seed));

function rec(m) {
  return {
    app_id: "hitori", seed: Number(m.seed), puzzle: m.puzzle.toString(),
    digits: m.digits.join(""),
    cells: m.marks.map(v => [".", "#", "o"][v]).join(""),
    shaded: shadedCount(m), repeats: repeats(m), touching: touching(m), white_parts: whiteParts(m),
    moves: m.moves, won: m.won, message: m.message, board: gridLines(m).join("\n"), hash: hash(m).toString(), history_length: m.history.length,
  };
}

const shadeText = m => m.shade.map(s => (s ? "#" : ".")).join("");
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
    if (next === ref) assert.equal(app.snapshot(), before, `${label}: rejected ${cmd} changed state`);
    ref = next;
    agree(app, ref, `${label} after ${cmd}`);
  }
  return { app, ref };
}

const click = (x, y) => JSON.stringify({ type: "pointer", event: "release", button: "primary", is_click: true, x, y });
for (const seed of [0, 1, 7, 42, 2026]) {
  // A seeded random session: shading, keep marks, clears, cycles, clicks, undo.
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
    else if (kind === 7) script.push("undo");
    else script.push(click(3 + 2 * (cell % 7) + (kind === 9 ? 1 : 0), 1 + Math.floor(cell / 7)));
  }
  const { app, ref } = await drive(seed, script, `seed ${seed}`);
  const saved = app.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 5n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(), saved, `seed ${seed}: snapshot round trip`);
  assert.equal(resumed.view(), app.view(), `seed ${seed}: restored view`);

  // Shading the hidden cells and clearing every other mark wins, then edits stop.
  const solve = ref.shade.map((s, c) => `${s ? "shade" : "clear"} ${cellName(c).toLowerCase()}`);
  let cont = ref;
  for (const cmd of solve) { app.update(1, cmd); resumed.update(1, cmd); cont = update(cont, cmd); }
  agree(app, cont, `seed ${seed} solved`);
  assert.equal(app.records().won, true, `seed ${seed}: shading the hidden cells should win`);
  assert.equal(resumed.records().hash, app.records().hash, `seed ${seed}: restored game diverged`);
  const before = app.snapshot();
  app.update(1, "keep a1");
  app.update(1, "undo");
  assert.equal(app.snapshot(), before, `seed ${seed}: a solved grid must not change`);
}

// Every one of 60 seeded puzzles solves by its hidden shading.
for (let i = 0; i < 60; i++) { const s = i * 104729 + 5; assert.ok(play(s, solveCommands(init(s))).won, `seed ${s} should solve`); checked++; }

// New puzzles, reset and illegal input.
await drive(3, ["new", "shade a1", "new", "b2", "reset", "keep c3"], "new and reset");
const app = await WebWasmApp.instantiate(bytes, 0n);
for (const bad of ["", "h1", "a8", "shade", "clear a1", "paint a1", "shade a1 b1", "undo", "reset", "fly", click(2, 1), click(40, 1), click(3, 9), click(3, 0)]) {
  const before = app.snapshot();
  app.update(1, bad);
  assert.equal(app.snapshot(), before, `illegal command changed state: ${bad}`);
}
assert.ok(app.view().includes("HITORI 7x7"));
console.log(`Hitori web WASM matched the reference after ${checked} checks across 5 seeds`);
