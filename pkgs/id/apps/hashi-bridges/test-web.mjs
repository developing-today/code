// Usage: node pkgs/id/apps/hashi-bridges/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the seeded island network, the
// bridge rules and the selection must match the browser WASM numbers, bridges,
// counters, messages and hash after every command; setting the hidden bridges
// must win; and the public records must never reveal the hidden network.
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
const HELP = "A1 then A5 (or a click on each) cycles a bridge, bridge A1 A5 2, clear A1 A5, select A1, deselect, undo, new, reset";
const INTRO = "Join the islands with bridges in rows and columns, at most two between a pair and never crossing, so each island has its number of bridges and every island links up.";
function puzzleModel(seed, puzzle) {
  const g = generate(puzzle);
  return { seed: BigInt(seed), puzzle: BigInt.asUintN(64, BigInt(puzzle)), numbers: g.numbers, answerRight: g.right, answerDown: g.down, right: Array(CELLS).fill(0), down: Array(CELLS).fill(0), selected: NONE, undo: [], moves: 0, won: false, message: INTRO, history: [] };
}
const init = seed => puzzleModel(seed, seed);
const isl = m => m.numbers.map(v => v > 0);
const degreesOf = m => degrees(isl(m), m.right, m.down);
const islandCount = m => m.numbers.filter(v => v > 0).length;
const doneCount = m => { const d = degreesOf(m); return m.numbers.filter((v, c) => v > 0 && d[c] === v).length; };
const bridgeCount = m => m.right.reduce((a, b) => a + b, 0) + m.down.reduce((a, b) => a + b, 0);
const piecesOf = m => pieces(isl(m), m.right, m.down);
const solved = m => doneCount(m) === islandCount(m) && piecesOf(m) === 1;
// The bridge slot joining a and b as { from, dir }, or null when they are not neighbouring islands.
function slot(m, a, b) {
  const lo = Math.min(a, b), hi = Math.max(a, b), s = isl(m);
  if (lo === hi || !s[lo] || !s[hi]) return null;
  if (next(s, lo, 0) === hi && Math.floor(lo / N) === Math.floor(hi / N)) return { from: lo, dir: 0, to: hi };
  if (next(s, lo, 1) === hi) return { from: lo, dir: 1, to: hi };
  return null;
}
const bridgeAt = (m, sl) => (sl.dir === 0 ? m.right : m.down)[sl.from];
function setBridge(m, sl, n) {
  const old = bridgeAt(m, sl);
  if (m.won || n > 2 || n === old) return null;
  if (n > 0) { const occ = occupied(isl(m), m.right, m.down); if (between(sl.from, sl.to, sl.dir).some(k => occ[k] > 0 && occ[k] !== sl.dir + 1)) return null; }
  const right = m.right.slice(), down = m.down.slice();
  (sl.dir === 0 ? right : down)[sl.from] = n;
  const p = { ...m, right, down, selected: NONE, undo: [...m.undo, { from: sl.from, dir: sl.dir, n: old }], moves: m.moves + 1 };
  if (solved(p)) return { ...p, won: true, message: `Solved in ${p.moves} moves.` };
  const word = n === 0 ? "no bridge" : n === 1 ? "1 bridge" : "2 bridges";
  return { ...p, message: `${cellName(sl.from)} to ${cellName(sl.to)} now has ${word}.` };
}
function parseCell(w) { if (w.length !== 2) return -1; const r = w.charCodeAt(0) - 97, c = w.charCodeAt(1) - 49; return r >= 0 && r < N && c >= 0 && c < N ? r * N + c : -1; }
function parse(raw) {
  if (Buffer.byteLength(raw) > 200) return null;
  const text = raw.trim().replace(/[A-Z]/g, ch => ch.toLowerCase());
  const args = text.split(" ").filter(a => a !== "");
  if (text.startsWith("{")) return event(raw);
  if (text === "reset") return { k: "reset" };
  if (text === "new") return { k: "new" };
  if (text === "undo") return { k: "undo" };
  if (text === "deselect") return { k: "deselect" };
  const cell = i => parseCell(args[i] ?? "");
  if (args.length === 1 && cell(0) >= 0) return { k: "pick", cell: cell(0) };
  if (args.length === 2 && args[0] === "select" && cell(1) >= 0) return { k: "select", cell: cell(1) };
  if (args.length === 2 && cell(0) >= 0 && cell(1) >= 0) return { k: "cycle", a: cell(0), b: cell(1) };
  if (args.length === 3 && args[0] === "clear" && cell(1) >= 0 && cell(2) >= 0) return { k: "set", a: cell(1), b: cell(2), n: 0 };
  if (args.length === 4 && args[0] === "bridge" && cell(1) >= 0 && cell(2) >= 0 && /^[0-2]$/.test(args[3])) return { k: "set", a: cell(1), b: cell(2), n: Number(args[3]) };
  return null;
}
function event(raw) {
  let d; try { d = JSON.parse(raw); } catch { return null; }
  if (!d || typeof d !== "object") return null;
  const num = v => typeof v === "number" && Number.isInteger(v) && v >= 0;
  if (!(d.type === "pointer" && d.event === "release" && d.button === "primary" && d.is_click === true && num(d.x) && num(d.y))) return null;
  const { x, y } = d;
  if (x >= 3 && y >= 1 && Math.floor((x - 3) / 3) < N && y - 1 < N) return { k: "pick", cell: (y - 1) * N + Math.floor((x - 3) / 3) };
  return null;
}
function select(m, c) {
  if (m.won || m.numbers[c] === 0 || m.selected === c) return null;
  return { ...m, selected: c, message: `${cellName(c)} selected.` };
}
const deselect = m => (m.selected === NONE ? null : { ...m, selected: NONE, message: "Selection cleared." });
function pick(m, c) {
  if (m.won) return null;
  if (m.selected === NONE) return select(m, c);
  if (m.selected === c || m.numbers[c] === 0) return deselect(m);
  const sl = slot(m, m.selected, c);
  if (sl) { const done = setBridge(m, sl, (bridgeAt(m, sl) + 1) % 3); if (done) return done; }
  return select(m, c);
}
function applyCmd(m, cmd) {
  switch (cmd.k) {
    case "reset": return init(m.seed);
    case "new": return { ...puzzleModel(m.seed, xs(m.puzzle)), message: "New puzzle." };
    case "select": return select(m, cmd.cell);
    case "deselect": return m.won ? null : deselect(m);
    case "pick": return pick(m, cmd.cell);
    case "cycle": { const sl = slot(m, cmd.a, cmd.b); return sl ? setBridge(m, sl, (bridgeAt(m, sl) + 1) % 3) : null; }
    case "set": { const sl = slot(m, cmd.a, cmd.b); return sl ? setBridge(m, sl, cmd.n) : null; }
    case "undo": {
      if (m.won || !m.undo.length) return null;
      const e = m.undo[m.undo.length - 1];
      const right = m.right.slice(), down = m.down.slice();
      (e.dir === 0 ? right : down)[e.from] = e.n;
      const to = next(isl(m), e.from, e.dir);
      return { ...m, right, down, selected: NONE, undo: m.undo.slice(0, -1), message: `Undid the change to ${cellName(e.from)} to ${cellName(to)}.` };
    }
  }
}
// What a command did, in a form that replays the same way from any selection.
function canonical(m, cmd, next) {
  if (cmd.k === "new" || cmd.k === "undo") return cmd.k;
  if (next.selected !== NONE && next.selected !== m.selected) return `select ${cellName(next.selected)}`;
  if (next.moves === m.moves) return "deselect";
  const e = next.undo[next.undo.length - 1];
  const to = nextIsland(next, e);
  return `bridge ${cellName(e.from)} ${cellName(to)} ${(e.dir === 0 ? next.right : next.down)[e.from]}`;
}
const nextIsland = (m, e) => next(isl(m), e.from, e.dir);
const same = (a, b) => JSON.stringify(a, (k, v) => (typeof v === "bigint" ? v.toString() : v)) === JSON.stringify(b, (k, v) => (typeof v === "bigint" ? v.toString() : v));
function update(m, raw) {
  const cmd = parse(raw); if (!cmd) return m;
  const nx = applyCmd(m, cmd); if (!nx || same(nx, m)) return m;
  if (cmd.k === "reset") return nx;
  return { ...nx, history: [...m.history, canonical(m, cmd, nx)] };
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
const status = m => `Islands done ${doneCount(m)}/${islandCount(m)} · Bridges ${bridgeCount(m)} · Pieces ${piecesOf(m)} · Moves ${m.moves}`;
function view(m) {
  const title = `HASHI BRIDGES 7x7  seed=${m.seed}  puzzle ${m.puzzle}  ${m.won ? "solved" : "solving"}`;
  return `${title}\n${gridLines(m).join("\n")}\n${status(m)}\n${m.message}\n${HELP}`;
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
    moves: m.moves, won: m.won, message: m.message, board: gridLines(m).join("\n"), hash: hash(m).toString(), history_length: m.history.length,
  };
}

let checked = 0;
function agree(app, ref, label) {
  const got = app.records(), want = rec(ref);
  for (const key of Object.keys(want)) assert.deepEqual(got[key], want[key], `${label}: ${key}`);
  assert.equal(got.app_result.outcome, ref.won ? "won" : "in_progress", `${label}: outcome`);
  assert.equal(app.view(), view(ref), `${label}: view`);
  // The hidden network never appears in the public records unless the player's own bridges match it.
  if (want.bridges !== answerText(ref)) assert.ok(!JSON.stringify(got).includes(answerText(ref)), `${label}: network leaked`);
  checked++;
}
async function drive(seed, commands, label) {
  const app = await WebWasmApp.instantiate(bytes, BigInt(seed));
  let ref = init(seed);
  agree(app, ref, `${label} start`);
  for (const cmd of commands) {
    const before = app.snapshot();
    app.update(1, cmd);
    const nx = update(ref, cmd);
    if (nx === ref) assert.equal(app.snapshot(), before, `${label}: rejected ${cmd} changed state`);
    ref = nx;
    agree(app, ref, `${label} after ${cmd}`);
  }
  return { app, ref };
}

const click = (x, y) => JSON.stringify({ type: "pointer", event: "release", button: "primary", is_click: true, x, y });
for (const seed of [0, 1, 7, 42, 2026]) {
  // A seeded random session: picks, clicks, cycles, set counts, clears, selection and undo.
  const start = init(seed);
  const islands = start.numbers.map((v, c) => (v > 0 ? c : -1)).filter(c => c >= 0);
  let r = BigInt(seed) + 99n;
  const script = [];
  for (let k = 0; k < 80; k++) {
    r = xs(r);
    const kind = Number(r % 10n), a = islands[Number((r >> 8n) % BigInt(islands.length))], b = islands[Number((r >> 20n) % BigInt(islands.length))];
    const cell = Number((r >> 32n) % 49n);
    const na = cellName(a).toLowerCase(), nb = cellName(b).toLowerCase();
    if (kind < 2) script.push(na);
    else if (kind === 2) script.push(`${na} ${nb}`);
    else if (kind === 3) script.push(`bridge ${na} ${nb} ${Number((r >> 40n) % 3n)}`);
    else if (kind === 4) script.push(`clear ${na} ${nb}`);
    else if (kind === 5) script.push(`select ${na}`);
    else if (kind === 6) script.push(k % 2 ? "deselect" : "undo");
    else if (kind === 7) script.push(cellName(cell).toLowerCase());
    else script.push(click(3 + 3 * ((kind === 8 ? a : cell) % 7) + Number((r >> 48n) % 3n), 1 + Math.floor((kind === 8 ? a : cell) / 7)));
  }
  const { app, ref } = await drive(seed, script, `seed ${seed}`);
  const saved = app.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 5n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(), saved, `seed ${seed}: snapshot round trip`);
  assert.equal(resumed.view(), app.view(), `seed ${seed}: restored view`);

  // Clearing every bridge and then setting the hidden ones wins, then edits stop.
  const s = ref.numbers.map(v => v > 0);
  const clears = [];
  for (let c = 0; c < CELLS; c++) for (const dir of [0, 1]) if ((dir === 0 ? ref.right : ref.down)[c] > 0) clears.push(`clear ${cellName(c)} ${cellName(next(s, c, dir))}`);
  let cont = ref;
  for (const cmd of [...clears, ...solveCommands(ref)]) { app.update(1, cmd); resumed.update(1, cmd); cont = update(cont, cmd); }
  agree(app, cont, `seed ${seed} solved`);
  assert.equal(app.records().won, true, `seed ${seed}: the hidden network should win`);
  assert.equal(resumed.records().hash, app.records().hash, `seed ${seed}: restored game diverged`);
  const before = app.snapshot();
  for (const cmd of ["undo", "a1", "deselect", islands.length > 1 ? `${cellName(islands[0])} ${cellName(islands[1])}` : "undo"]) app.update(1, cmd);
  assert.equal(app.snapshot(), before, `seed ${seed}: a solved grid must not change`);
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

// New puzzles, reset and illegal input.
await drive(3, ["new", "a1", "new", "b2", "reset", "select c3"], "new and reset");
const app = await WebWasmApp.instantiate(bytes, 0n);
for (const bad of ["", "h1", "a8", "bridge", "bridge a1 a5 3", "bridge a1 a5", "clear a1 a5", "a1 a2", "a1 d3", "undo", "reset", "fly", "deselect", "select a2", "a2", click(2, 1), click(40, 1), click(3, 9), click(3, 0)]) {
  const before = app.snapshot();
  app.update(1, bad);
  assert.equal(app.snapshot(), before, `illegal command changed state: ${bad}`);
}
assert.ok(app.view().includes("HASHI BRIDGES 7x7"));
console.log(`Hashi Bridges web WASM matched the reference after ${checked} checks across 5 seeds`);
