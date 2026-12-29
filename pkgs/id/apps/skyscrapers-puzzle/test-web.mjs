// Usage: node pkgs/id/apps/skyscrapers-puzzle/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the seeded latin square, the edge
// clues, the answer-counting solver that adds givens, and the campaign rules
// (move/hint budgets by level, score, grade, forfeit/retry/reset, loud
// refusals) must match the browser WASM clues, givens, grid, messages, view
// and hash after every command; entering the hidden solution must win;
// button-only play must win, lose and retry to completion; and the public
// records must never reveal the solution, the seed or the puzzle number.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

// The snapshot keeps the message line so a restored world publishes the same
// records (#32066); a refused command may change only that line.
const withoutStatus = (text) => {
  const doc = JSON.parse(text);
  delete doc.message;
  return JSON.stringify(doc);
};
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
const HELP = "b3 5 places a height, b3 0 or clear b3 empties a cell, note b3 125 toggles pencil marks, select b3 then 5, hint (-150, limited), undo, next (after solving, level up), retry (after losing, level down), new (forfeit while playing), reset (restart this puzzle, hints stay spent)";
const cellName = c => `${String.fromCharCode(65 + Math.floor(c / N))}${(c % N) + 1}`;
const maskDigits = m => { const d = [1, 2, 3, 4, 5].filter(k => m & (1 << k)); return d.length ? d.join("") : "none"; };
function puzzleModel(seed, puzzle) {
  const g = generate(puzzle);
  return { seed, puzzle, g, values: g.sol.map((d, c) => (g.givens[c] ? d : 0)), notes: Array(CELLS).fill(0), selected: CELLS, undo: [], moves: 0, hints: 0, won: false, lost: false, level: 1, streak: 0, wins: 0, losses: 0, total: 0, credited: false, message: INTRO, history: [] };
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
const movesAllowed = level => level >= 7 ? 30 : 65 - 5 * level;
const hintsAllowed = level => level >= 8 ? 3 : 11 - level;
const winBonus = level => 500 + (level - 1) * 100;
const movesLeft = m => Math.max(0, movesAllowed(m.level) - m.moves);
const hintsLeft = m => Math.max(0, hintsAllowed(m.level) - m.hints);
const ease = level => level > 1 ? level - 1 : 1;
const grade = hints => hints === 0 ? "S" : hints <= 2 ? "A" : hints <= 5 ? "B" : "C";
const outcomeGrade = m => m.lost ? "F" : grade(m.hints);
function score(m) {
  const openFilled = m.values.filter((v, c) => !m.g.givens[c] && v !== 0).length;
  return openFilled * 25 - conflicts(m.values) * 50 - cluesOff(m) * 25 - m.hints * 150 + (m.won ? winBonus(m.level) : 0);
}
const pristine = m => m.moves === 0 && m.hints === 0 && !m.won && !m.lost && m.selected === CELLS && m.notes.every(n => n === 0);
function freshFrom(m, puzzle, level) {
  return { ...puzzleModel(m.seed, puzzle), level, streak: m.streak, wins: m.wins, losses: m.losses, total: m.total, history: m.history };
}
function restart(m, level, message) {
  return { ...m, values: m.g.sol.map((d, c) => (m.g.givens[c] ? d : 0)), notes: Array(CELLS).fill(0), selected: CELLS, undo: [], moves: 0, won: false, lost: false, level, credited: m.lost ? false : m.credited, message };
}
const accept = model => ({ model, ok: true });
const refuse = (m, message) => ({ model: { ...m, message }, ok: false });
function place(m, cell, d) {
  const old = m.values[cell];
  if (m.won) return refuse(m, "NOTICE: already solved; type next to level up, new for the same level, or reset to replay.");
  if (m.lost) return refuse(m, "NOTICE: puzzle lost; type retry to ease a level, reset to retry at level " + m.level + ", or new.");
  if (m.g.givens[cell]) return refuse(m, `NOTICE: ${cellName(cell)} is a given and cannot change.`);
  if (old === d && d === 0) return refuse(m, `NOTICE: ${cellName(cell)} is already empty.`);
  if (old === d) return refuse(m, `NOTICE: ${cellName(cell)} already holds ${d}.`);
  const values = [...m.values]; values[cell] = d;
  const p = { ...m, values, undo: [...m.undo, { cell, value: old, notes: m.notes[cell] }], moves: m.moves + 1 };
  if (solved(p)) {
    const won = { ...p, won: true };
    const settled = m.credited ? won : { ...won, credited: true, wins: m.wins + 1, streak: m.streak + 1, total: m.total + score(won) };
    return accept({ ...settled, message: `Solved in ${p.moves} moves. Grade ${grade(p.hints)} · Score ${score(won)} · Total ${settled.total}. Type next to level up.` });
  }
  if (p.moves >= movesAllowed(m.level)) {
    const lost = { ...p, lost: true };
    const settled = m.credited ? lost : { ...lost, credited: true, losses: m.losses + 1, streak: 0, total: m.total - 200 };
    return accept({ ...settled, message: `Out of moves (${movesAllowed(m.level)}) — puzzle lost. Grade F · Score ${score(lost)} · Total ${settled.total}. Type retry to ease a level, reset to retry at level ${m.level}, or new.` });
  }
  const warn = movesLeft(p) <= 5 ? ` Only ${movesLeft(p)} moves left!` : "";
  if (d === 0) return accept({ ...p, message: `Cleared ${cellName(cell)}.${warn}` });
  if (clashes(values, cell)) return accept({ ...p, message: `${cellName(cell)} is ${d}, which repeats in its row or column.${warn}` });
  return accept({ ...p, message: `${cellName(cell)} is ${d}.${warn}` });
}
function hint(m) {
  if (m.won || m.lost) return refuse(m, "NOTICE: this puzzle is over; hints cannot reopen it. Use the Buttons row.");
  if (m.hints >= hintsAllowed(m.level)) return refuse(m, `NOTICE: no hints left at level ${m.level} (${hintsAllowed(m.level)} used); solve it, reset (hints stay spent) or new to forfeit.`);
  const cell = m.values.findIndex((v, c) => !m.g.givens[c] && v !== m.g.sol[c]);
  if (cell === -1) return refuse(m, "NOTICE: every open cell already holds its height; check the conflicts and clues off.");
  const placed = place({ ...m, hints: m.hints + 1 }, cell, m.g.sol[cell]);
  if (placed.model.won || placed.model.lost) return placed;
  return accept({ ...placed.model, message: `Hint: ${cellName(cell)} is ${m.g.sol[cell]} (-150, ${hintsLeft(placed.model)} hints left).` });
}
const parseCell = w => /^[a-e][1-5]$/.test(w) ? (w.charCodeAt(0) - 97) * N + (w.charCodeAt(1) - 49) : CELLS;
const parseDigit = w => /^[0-5]$/.test(w) ? Number(w) : 6;
const parseMask = w => /^[1-5]{1,5}$/.test(w) ? [...w].reduce((m, ch) => m | (1 << Number(ch)), 0) : 0;
// Returns {model, ok}: a refusal changes only the message and joins no history.
function apply(m, raw) {
  if (Buffer.byteLength(raw, "utf8") > 200) return refuse(m, "ERROR: unknown command. Try b3 5, note b3 125, select b3, hint, undo, new, reset, or help.");
  const t0 = raw.trim();
  if (t0.startsWith("{")) {
    let d; try { d = JSON.parse(raw); } catch { return refuse(m, "ERROR: unknown command. Try b3 5, note b3 125, select b3, hint, undo, new, reset, or help."); }
    const click = d && d.type === "pointer" && d.event === "release" && d.button === "primary" && d.is_click === true && Number.isInteger(d.x) && Number.isInteger(d.y);
    if (!click) return { model: m, ok: false };
    if (d.x < 6 || d.x > 20 || d.y < 4 || d.y > 8) return refuse(m, "NOTICE: that tap is outside the board; tap a cell or type select b3.");
    return withHistory(m, select(m, (d.y - 4) * N + Math.floor((d.x - 6) / 3)), c => `select ${cellName(c)}`, (d.y - 4) * N + Math.floor((d.x - 6) / 3));
  }
  const t = t0.toLowerCase(), a = t.split(" ").filter(Boolean);
  let res = null, entry = null;
  if (t === "reset") {
    res = pristine(m) ? refuse(m, "NOTICE: already at the start of this puzzle; nothing to reset.")
      : accept(restart(m, m.level, `Restarted this puzzle at level ${m.level}; ${m.hints} hints spent stay spent.`));
    entry = "reset";
  } else if (t === "new") {
    if (m.won) res = accept({ ...freshFrom(m, xs(m.puzzle), m.level), message: `New puzzle at level ${m.level} (next would have levelled up).` });
    else if (m.lost) res = accept({ ...freshFrom(m, xs(m.puzzle), ease(m.level)), message: `New puzzle at level ${ease(m.level)} (eased after the loss).` });
    else res = accept({ ...freshFrom(m, xs(m.puzzle), ease(m.level)), losses: m.losses + 1, streak: 0, total: m.total - 100, message: `Forfeited (-100, streak lost). New puzzle at level ${ease(m.level)}.` });
    entry = "new";
  } else if (t === "undo") {
    if (m.won || m.lost) res = refuse(m, "NOTICE: this puzzle is over; undo cannot reopen it. Use the Buttons row.");
    else if (!m.undo.length) res = refuse(m, "NOTICE: nothing to undo.");
    else {
      const e = m.undo[m.undo.length - 1], values = [...m.values], notes = [...m.notes];
      values[e.cell] = e.value; notes[e.cell] = e.notes;
      res = accept({ ...m, values, notes, undo: m.undo.slice(0, -1), message: `Undid the last change to ${cellName(e.cell)} (moves and hints are not refunded).` });
    }
    entry = "undo";
  } else if (t === "hint") { res = hint(m); entry = "hint"; }
  else if (t === "next") {
    if (m.won) { const level = m.level + 1; res = accept({ ...freshFrom(m, xs(m.puzzle), level), message: `Next puzzle at level ${level}: ${movesAllowed(level)} moves, ${hintsAllowed(level)} hints, win bonus ${winBonus(level)}.` }); }
    else if (m.lost) res = refuse(m, `NOTICE: next is for wins; retry eases a level, reset keeps level ${m.level}, new deals a fresh puzzle.`);
    else res = refuse(m, "NOTICE: solve this puzzle first to level up, or new to forfeit it (-100).");
    entry = "next";
  } else if (t === "retry") {
    res = m.lost ? accept(restart(m, ease(m.level), `Retry at level ${ease(m.level)}: same puzzle, ${movesAllowed(ease(m.level))} moves, ${m.hints} hints spent stay spent.`))
      : refuse(m, `NOTICE: retry is only for a lost puzzle; reset restarts this one at level ${m.level}.`);
    entry = "retry";
  } else if (t === "help") return refuse(m, `NOTICE: ${HELP}`);
  else if (a.length === 1 && parseDigit(a[0]) <= N) {
    if (m.selected === CELLS) return refuse(m, "NOTICE: no cell selected; select one first, e.g. select a1, then type the height.");
    res = place(m, m.selected, parseDigit(a[0])); entry = `${cellName(m.selected)} ${parseDigit(a[0])}`;
  } else if (a.length === 2 && parseCell(a[0]) < CELLS && parseDigit(a[1]) <= N) {
    res = place(m, parseCell(a[0]), parseDigit(a[1])); entry = `${cellName(parseCell(a[0]))} ${parseDigit(a[1])}`;
  } else if (a.length === 2 && a[0] === "clear" && parseCell(a[1]) < CELLS) {
    res = place(m, parseCell(a[1]), 0); entry = `${cellName(parseCell(a[1]))} 0`;
  } else if (a.length === 2 && a[0] === "select" && parseCell(a[1]) < CELLS) {
    res = select(m, parseCell(a[1])); entry = `select ${cellName(parseCell(a[1]))}`;
  } else if (a.length === 3 && a[0] === "note" && parseCell(a[1]) < CELLS && parseMask(a[2])) {
    const c = parseCell(a[1]), mask = parseMask(a[2]);
    if (m.won || m.lost) res = refuse(m, "NOTICE: this puzzle is over; use the Buttons row (next, retry, reset or new).");
    else if (m.g.givens[c]) res = refuse(m, `NOTICE: ${cellName(c)} is a given and cannot take pencil marks.`);
    else if (m.values[c] !== 0) res = refuse(m, `NOTICE: ${cellName(c)} already holds a height; clear it before pencilling.`);
    else {
      const notes = [...m.notes]; notes[c] = m.notes[c] ^ mask;
      res = accept({ ...m, notes, undo: [...m.undo, { cell: c, value: 0, notes: m.notes[c] }], message: `Pencil marks in ${cellName(c)}: ${maskDigits(notes[c])}.` });
    }
    entry = `note ${cellName(c)} ${maskDigits(mask)}`;
  } else return refuse(m, "ERROR: unknown command. Try b3 5, note b3 125, select b3, hint, undo, new, reset, or help.");
  if (!res.ok) return res;
  return accept({ ...res.model, history: [...m.history, entry] });
}
function withHistory(m, res, entryOf, arg) {
  if (!res.ok) return res;
  return accept({ ...res.model, history: [...m.history, entryOf(arg)] });
}
function select(m, c) {
  if (m.won || m.lost) return refuse(m, "NOTICE: this puzzle is over; use the Buttons row (next, retry, reset or new).");
  if (c === m.selected) return refuse(m, `NOTICE: ${cellName(c)} is already selected; type a height 0-5.`);
  return accept({ ...m, selected: c, message: `Selected ${cellName(c)}.` });
}
function hash(m) {
  let h = xs(m.puzzle ^ 7046029254386353131n);
  for (const w of [...m.values, ...m.notes, m.selected, m.won ? 1 : 0]) h = xs(h ^ BigInt(w));
  for (const w of [m.hints, m.moves, m.level, m.streak, m.wins, m.losses, m.lost ? 1 : 0, m.credited ? 1 : 0]) h = xs(h ^ BigInt(w));
  for (const b of Buffer.from(String(m.total), "utf8")) h = xs(h ^ BigInt(b));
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
function targetCell(m) {
  const empty = m.values.findIndex((v, c) => c !== m.selected && v === 0);
  if (empty !== -1) return empty;
  const clashing = m.values.findIndex((_v, c) => c !== m.selected && clashes(m.values, c));
  if (clashing !== -1) return clashing;
  return m.values.findIndex((_v, c) => c !== m.selected && !m.g.givens[c]);
}
function buttons(m) {
  if (m.won) return ["next", "new", "reset"];
  if (m.lost) return ["retry", "reset", "new"];
  const out = [];
  if (m.selected !== CELLS && !m.g.givens[m.selected]) out.push(...[1, 2, 3, 4, 5, 0].filter(d => d !== m.values[m.selected]).map(String));
  const target = targetCell(m);
  if (target !== -1) out.push(`select ${cellName(target).toLowerCase()}`);
  if (m.hints < hintsAllowed(m.level)) out.push("hint");
  if (m.undo.length) out.push("undo");
  out.push("new");
  if (!pristine(m)) out.push("reset");
  return out;
}
function goalLine(m) {
  if (m.won) return `GOAL: solved at level ${m.level}. Type next to level up (fewer moves and hints, bigger bonus), new for the same level, reset to replay.`;
  if (m.lost) return `GOAL: puzzle lost at level ${m.level}. Type retry to ease to level ${ease(m.level)}, reset to retry at level ${m.level}, or new for a fresh puzzle.`;
  return `GOAL: fill every row and column with 1-5 once and match all 20 edge clues within ${movesAllowed(m.level)} moves (level ${m.level}) — grade S with no hints, A with 1-2, B with 3-5, C with 6+.`;
}
function dangerLine(m) {
  if (m.won) return "DANGER: none — the grid is locked; moves, notes, hints and undo are refused.";
  if (m.lost) return `DANGER: out of moves — the grid is locked at grade F and the -200 loss is settled; retry eases a level, reset keeps level ${m.level}.`;
  return `DANGER: ${movesLeft(m)} moves left and ${hintsLeft(m)} hints left; running out of moves loses (grade F, -200). Conflicts ${conflicts(m.values)} · Clues off ${cluesOff(m)}.`;
}
const statusLine = m => `Score ${score(m)} · Total ${m.total} · Grade ${outcomeGrade(m)} · Filled ${filled(m.values)}/25 · Moves ${m.moves}/${movesAllowed(m.level)} · Hints ${m.hints}/${hintsAllowed(m.level)} · Streak ${m.streak} · Wins ${m.wins} · Losses ${m.losses}`;
function view(m) {
  const state = m.won ? "solved" : m.lost ? "lost" : "playing";
  return [`SKYSCRAPERS 5x5 · level ${m.level} · ${state}`, ...grid(m), goalLine(m), dangerLine(m), statusLine(m), m.message, `Buttons: ${buttons(m).join(" | ")}`, HELP].join("\n");
}
function rec(m) {
  const cl = m.g.clues;
  return { level: m.level, total: m.total, streak: m.streak, wins: m.wins, losses: m.losses,
    top: cl.top.join(""), bottom: cl.bottom.join(""), left: cl.left.join(""), right: cl.right.join(""),
    givens: m.g.givens.map((g, c) => (g ? cellName(c) : null)).filter(Boolean), values: m.values.join(""),
    notes: m.notes.map(x => (x ? maskDigits(x) : "")), selected: m.selected === CELLS ? null : cellName(m.selected), filled: filled(m.values),
    conflicts: conflicts(m.values), clues_off: cluesOff(m), moves: m.moves, moves_left: movesLeft(m), score: score(m),
    hints: m.hints, hints_left: hintsLeft(m), grade: m.won || m.lost ? outcomeGrade(m) : null, projected_grade: grade(m.hints),
    won: m.won, lost: m.lost, message: m.message, board: grid(m).join("\n"), hash: hash(m), history_length: m.history.length };
}

let checked = 0;
function agree(app, ref, label) {
  const got = app.records(), want = rec(ref);
  for (const key of Object.keys(want)) assert.deepEqual(got[key], want[key], `${label}: ${key}`);
  assert.equal(got.app_result.outcome, ref.won ? "won" : ref.lost ? "lost" : "in_progress", `${label}: outcome`);
  assert.ok(!("seed" in got) && !("puzzle" in got), `${label}: seed/puzzle leaked into records`);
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
    const res = apply(ref, cmd);
    if (!res.ok) assert.equal(withoutStatus(app.snapshot()), withoutStatus(before), `${label}: refused ${cmd} changed the snapshot`);
    ref = res.model;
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
  // Restart the same puzzle (hints stay spent), then entering the hidden
  // solution wins within the move budget, and then edits stop loudly.
  let cont = ref;
  for (const cmd of ["reset", ...ref.g.sol.map((d, c) => `${cellName(c).toLowerCase()} ${d}`)]) {
    app.update(1, cmd);
    resumed.update(1, cmd);
    cont = apply(cont, cmd).model;
  }
  agree(app, cont, `seed ${seed} solved`);
  assert.equal(app.records().won, true, `seed ${seed}: solution should win`);
  assert.equal(resumed.records().hash, app.records().hash, `seed ${seed}: restored game diverged`);
  const before = app.snapshot();
  app.update(1, "a1 1");
  assert.match(app.records().message, /^NOTICE:/, `seed ${seed}: solved grid refusal is loud`);
  app.update(1, "undo");
  assert.equal(withoutStatus(app.snapshot()), withoutStatus(before), `seed ${seed}: a solved grid must not change`);
}
// Several new puzzles (forfeits while playing), reset and illegal input.
await drive(3, ["new", "a1 2", "new", "b2 3", "new", "new", "reset", "c3 4"], "new and reset");
await drive(0, ["hint", "hint", "undo", "reset", "hint", "next", "retry", "help", "fly"], "hints and refusals");
const app = await WebWasmApp.instantiate(bytes, 9n);
for (const bad of ["", "f1 2", "a6 2", "a1 6", "a1 0", "5", "clear a1", "note a1 6", "note a1", "select z9", "undo", "reset", "next", "retry", "fly", click(5, 4), click(21, 4), click(7, 3), click(7, 9)]) {
  const before = app.snapshot();
  app.update(1, bad);
  assert.equal(withoutStatus(app.snapshot()), withoutStatus(before), `illegal command changed state: ${bad}`);
  assert.match(app.records().message, /^(ERROR|NOTICE):/, `illegal command not loud: ${bad}`);
}
assert.ok(app.view().includes("SKYSCRAPERS 5x5"));
assert.ok(app.view().includes("GOAL:") && app.view().includes("DANGER:") && app.view().includes("Buttons: "));
// Button-only play to completion: win, next escalates, toggling one cell
// loses at grade F, retry eases and wins again — every command pressed is
// read verbatim from the view's Buttons row.
{
  const game = await WebWasmApp.instantiate(bytes, 0n);
  const row = () => game.view().split("\n").find(l => l.startsWith("Buttons: ")).slice("Buttons: ".length).split(" | ");
  const press = cmd => { assert.ok(row().includes(cmd), `not a button: ${cmd} (row: ${row().join(" | ")})`); game.update(1, cmd); };
  const selectedCell = () => { const s = game.records().selected; return s === null ? -1 : (s.charCodeAt(0) - 65) * N + (s.charCodeAt(1) - 49); };
  const buttonWin = sol => {
    for (let steps = 0; steps < 100 && !game.records().won; steps++) {
      const values = game.records().values, sel = selectedCell();
      if (sel === -1 || values[sel] !== "0") press(`select ${cellName(values.indexOf("0")).toLowerCase()}`);
      else press(String(sol[sel]));
    }
    assert.equal(game.records().won, true, "button-only win");
  };
  buttonWin(generate(0).sol);
  assert.equal(game.records().grade, "S");
  assert.equal(game.records().total, 1125);
  press("next");
  assert.equal(game.records().level, 2);
  const open = generate(xs(0n)).givens.findIndex(g => !g);
  for (let steps = 0; steps < 200 && !game.records().lost; steps++) {
    if (selectedCell() !== open) press(`select ${cellName(open).toLowerCase()}`);
    else press(game.records().values[open] === "1" ? "2" : "1");
  }
  assert.equal(game.records().lost, true, "button-only loss");
  assert.equal(game.records().grade, "F");
  assert.equal(game.records().moves, 55);
  assert.equal(game.records().total, 925);
  press("retry");
  assert.equal(game.records().level, 1);
  assert.equal(game.records().lost, false);
  buttonWin(generate(xs(0n)).sol);
  assert.equal(game.records().total, 2050);
  assert.equal(game.records().wins, 2);
  assert.equal(game.records().losses, 1);
}
// Every deal the reference makes has one answer under its clues and givens.
for (let s = 0; s < 200; s++) {
  const g = generate(s * 7919);
  const found = solve(g.clues, g.sol.map((d, c) => (g.givens[c] ? d : 0)));
  assert.deepEqual(found, [g.sol], `deal ${s * 7919} is not unique`);
}
console.log(`Skyscrapers web WASM matched the reference after ${checked} checks across 6 seeds`);
