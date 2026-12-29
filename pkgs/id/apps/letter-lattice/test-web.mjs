// Usage: node pkgs/id/apps/letter-lattice/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the dice roll, the board search
// over the bundled word list, scoring, the clock (miss and escalating nudge
// costs, find bonuses, retry debt), levels/goals/grades, the path rules, the
// state-aware Buttons row and the exact view must match the browser WASM
// after every command; typing every board word must find them all; a round
// must be winnable and losable on button tokens alone; and the public
// records must not reveal the board's word list before the round is over.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

const bytes = await readFile(new URL("./web/letter-lattice-web.wasm", import.meta.url));
// The word list is data shared with the Roc module; everything else is ported.
const source = await readFile(new URL("./game/Game.roc", import.meta.url), "utf8");
const WORDS = [...source.slice(source.indexOf("corpus = [")).matchAll(/"([A-Z]+)"/g)].map(m => m[1]);
assert.ok(WORDS.length > 3000, "word list should load from Game.roc");

const N = 4, CELLS = 16;
const xs = s => { if (s === 0n) s = 88172645463325252n; const M = (1n << 64n) - 1n; let a = s ^ ((s << 13n) & M); let b = a ^ (a >> 7n); return b ^ ((b << 17n) & M); };
const BAG = "EEEEEEEEAAAAAAIIIIIOOOOOTTTTTNNNNRRRRSSSSLLLUUDDGGCCMMPPHHBFYWKV";
const adjacent = (a, b) => a !== b && Math.abs((a % N) - (b % N)) <= 1 && Math.abs(Math.floor(a / N) - Math.floor(b / N)) <= 1;
// Can the word be traced through adjacent dice, each used once?
function trace(grid, word) {
  const go = (i, cell, used) => {
    if (grid[cell] !== word[i]) return false;
    if (i === word.length - 1) return true;
    const u = used | (1 << cell);
    for (let n = 0; n < CELLS; n++) if (!(u & (1 << n)) && adjacent(cell, n) && go(i + 1, n, u)) return true;
    return false;
  };
  for (let c = 0; c < CELLS; c++) if (go(0, c, 0)) return true;
  return false;
}
function roll(puzzle) {
  let r = BigInt.asUintN(64, BigInt(puzzle)) ^ 5871781006564002453n;
  const grid = [];
  for (let c = 0; c < CELLS; c++) { r = xs(r); grid.push(BAG[Number(r % 64n)]); }
  return grid.join("");
}
const findable = grid => WORDS.filter(w => trace(grid, w));
// The first board in the chain from this number with at least 15 words,
// trying twenty before settling for the richest board seen.
function deal(puzzle, tries = 0) {
  const p = BigInt.asUintN(64, BigInt(puzzle));
  const grid = roll(p), words = findable(grid);
  if (words.length >= 15 || tries >= 20) return { puzzle: p, grid, words };
  const rest = deal(xs(p), tries + 1);
  return words.length > rest.words.length ? { puzzle: p, grid, words } : rest;
}
const ROUND = 180;
const HELP = "Type a word, or trace one with the dice buttons then [go] (or the last die again). [takeback] undoes a die; [nudge] hints (max 3 a board, cost 5s then 10s, 15s and up, carrying until you win a board); misses cost 3s; found words refund 2s, traced words 3s. [restart] deals a fresh board at this level on a shorter clock; [new] advances after a win, retries the level after a loss, and skips harder mid-round. [?] shows the rules.";
const INTRO = "Find words of three or more letters by chaining touching dice, each die once per word. GOAL: reach the goal score before time runs out, then chase a better grade. DANGER: misses cost 3s and retries shrink the clock, and ending a round reveals its words - the next board is always a fresh one, never a replay.";
const cellName = c => String.fromCharCode(65 + Math.floor(c / N)) + (c % N + 1);
function boardModel(seed, puzzle, message) {
  const d = deal(puzzle);
  return { seed: BigInt(seed), puzzle: d.puzzle, grid: d.grid, words: d.words, found: [], path: [], score: 0, seconds: ROUND, misses: 0, over: false, message, history: [] };
}
const init = seed => boardModel(seed, BigInt(seed), INTRO);
const points = w => (w.length <= 4 ? 1 : w.length === 5 ? 2 : w.length === 6 ? 3 : w.length === 7 ? 5 : 11);
const plural = (n, one) => `${n} ${one}${n === 1 ? "" : "s"}`;
const summary = m => `${plural(m.found.length, "word")} for ${plural(m.score, "point")}`;
const pathWord = m => m.path.map(c => m.grid[c]).join("");
const level = m => 1 + m.history.filter(t => t === "new" || t === "forfeit").length;
const debt = m => m.history.reduce((acc, t) => t === "new" ? 0 : (t === "reset" || t === "onward" || t === "forfeit") ? acc + 1 : acc, 0);
const clockForDebt = d => ROUND - 15 * Math.min(d, 6);
const clockCap = m => clockForDebt(debt(m));
const hintsUsed = m => m.history.reduce((acc, t) => t === "new" ? 0 : t === "nudge" ? acc + 1 : acc, 0);
const hintsOnBoard = m => m.history.reduce((acc, t) => ["new", "onward", "forfeit", "reset"].includes(t) ? 0 : t === "nudge" ? acc + 1 : acc, 0);
const hintCost = m => 5 + 5 * Math.min(hintsUsed(m), 4);
const maxPoints = m => m.words.reduce((acc, w) => acc + points(w), 0);
const goalPct = lvl => lvl >= 6 ? 75 : 15 + 10 * lvl;
const goalFor = (total, lvl) => Math.max(1, Math.floor((total * goalPct(lvl) + 99) / 100));
const goal = m => goalFor(maxPoints(m), level(m));
const won = m => m.over && m.score >= goal(m);
function grade(m) {
  const total = maxPoints(m);
  if (m.over && m.score < goal(m)) return m.score * 2 >= goal(m) ? "D" : "F";
  if (total > 0 && m.score * 100 >= total * 90 && (hintsOnBoard(m) > 0 || debt(m) > 0)) return "A";
  if (total > 0 && m.score * 100 >= total * 90) return "S";
  if (total > 0 && m.score * 100 >= total * 75) return "A";
  if (total > 0 && m.score * 100 >= total * 50) return "B";
  if (m.score >= goal(m)) return "C";
  if (m.score * 2 >= goal(m)) return "D";
  return "F";
}
function dangerNote(m) {
  const g = goal(m);
  if (m.over || m.seconds > 30) return "";
  if (m.score >= g) return ` DANGER: ${m.seconds}s left (goal already reached, grade ${grade(m)} at stake).`;
  return ` DANGER: ${m.seconds}s left, need ${g - m.score} more points.`;
}
function verdict(m, prefix) {
  const g = goal(m);
  if (m.score >= g) return `${prefix} You win (grade ${grade({ ...m, over: true })}): ${summary(m)} (goal ${g}). Press [new] for level ${level(m) + 1} on a full ${ROUND}s clock.`;
  return `${prefix} You lose (grade ${grade({ ...m, over: true })}): ${summary(m)} (goal ${g}, short by ${g - m.score}). Press [new] for a fresh board at level ${level(m)} on a ${clockForDebt(debt(m) + 1)}s clock.`;
}
const overNote = m => won(m)
  ? `Round is over (won, grade ${grade(m)}): press [new] for level ${level(m) + 1} on a full ${ROUND}s clock.`
  : `Round is over (lost, grade ${grade(m)}): press [new] for a fresh board at level ${level(m)} on a ${clockForDebt(debt(m) + 1)}s clock.`;
function buttonsLine(m) {
  if (m.over) return "Buttons: [new] [?]";
  const last = m.path[m.path.length - 1];
  const legal = [...Array(CELLS).keys()].filter(d => m.path.length === 0 || (!m.path.includes(d) && adjacent(last, d)));
  const actions = [
    ...(m.path.length >= 3 ? ["[go]"] : []),
    ...(m.path.length > 0 ? ["[takeback]", "[clear]"] : []),
    ...(hintAvailable(m) ? ["[nudge]"] : []),
    "[end]", "[new]", "[restart]", "[?]",
  ];
  return `Buttons: ${[...legal.map(d => `[${cellName(d).toLowerCase()}]`), ...actions].join(" ")}`;
}
function parseCell(w) { if (w.length !== 2) return -1; const r = w.charCodeAt(0) - 97, c = w.charCodeAt(1) - 49; return r >= 0 && r < N && c >= 0 && c < N ? r * N + c : -1; }
function parse(raw) {
  const trimmed = raw.trim();
  if (Buffer.byteLength(raw) > 200) return trimmed.startsWith("{") ? { k: "ignored" } : { k: "invalid" };
  if (trimmed.startsWith("{")) return event(raw);
  let text = trimmed.replace(/[A-Z]/g, ch => ch.toLowerCase());
  if (text.length >= 3 && text.startsWith("[") && text.endsWith("]")) text = text.slice(1, -1);
  if (["reset", "restart", "retry", "replay"].includes(text)) return { k: "reset" };
  if (text === "?" || text === "rules") return { k: "help" };
  if (text === "!") return { k: "invalid" };
  if (["new", "onward", "forfeit"].includes(text)) return { k: "newboard" };
  if (text === "tick") return { k: "tick" };
  if (text === "end") return { k: "end" };
  if (text === "enter" || text === "go") return { k: "enter" };
  if (text === "clear") return { k: "clear" };
  if (text === "back" || text === "takeback") return { k: "back" };
  if (text === "nudge" || text === "nudge?") return { k: "hint" };
  if (parseCell(text) >= 0) return { k: "cell", cell: parseCell(text) };
  if (/^[a-z]{3,16}$/.test(text)) return { k: "guess", word: text.toUpperCase() };
  return { k: "invalid" };
}
function event(raw) {
  let d; try { d = JSON.parse(raw); } catch { return { k: "ignored" }; }
  if (!d || typeof d !== "object") return { k: "ignored" };
  const num = v => typeof v === "number" && Number.isInteger(v) && v >= 0;
  if (!(d.type === "pointer" && d.event === "release" && d.button === "primary" && d.is_click === true && num(d.x) && num(d.y))) return { k: "ignored" };
  const { x, y } = d;
  if (x >= 2 && y >= 2 && Math.floor((x - 2) / 4) < N && y - 2 < N) return { k: "cell", cell: (y - 2) * N + Math.floor((x - 2) / 4) };
  return { k: "ignored" };
}
function guess(m, w, traced) {
  const base = { ...m, path: [] };
  if (m.found.includes(w)) return { ...base, message: `${w} is already found.` };
  if (m.words.includes(w)) {
    const p = points(w);
    const seconds = Math.min(clockCap(m), m.seconds + (traced ? 3 : 2));
    const gained = seconds - m.seconds;
    const bonusNote = gained > 0 ? ` +${gained}s clock bonus.` : "";
    const scored = { ...base, found: [...m.found, w], score: m.score + p, seconds };
    const g = goal(m);
    if (scored.found.length === m.words.length)
      return { ...scored, over: true, message: `Perfect, every word found! You win (grade ${grade(scored)}): ${summary(scored)} (goal ${g}). Press [new] for level ${level(m) + 1} on a full ${ROUND}s clock.` };
    if (m.score < g && scored.score >= g)
      return { ...scored, message: `${w} scores ${plural(p, "point")}.${bonusNote} Goal reached (grade ${grade(scored)}), keep going for a better grade!${dangerNote(scored)}` };
    return { ...scored, message: `${w} scores ${plural(p, "point")}.${bonusNote}${dangerNote(scored)}` };
  }
  const why = WORDS.includes(w) ? `${w} is not on the board.` : `${w} is not in the word list.`;
  const missedModel = { ...base, misses: m.misses + 1 };
  if (m.seconds <= 3) return { ...missedModel, seconds: 0, over: true, message: `${why} -3s. ${verdict(missedModel, "Time is up -")}` };
  const spent = { ...missedModel, seconds: m.seconds - 3 };
  return { ...spent, message: `${why} -3s.${dangerNote(spent)}` };
}
const hintAvailable = m => !m.over && m.words.some(w => !m.found.includes(w)) && hintsOnBoard(m) < 3 && m.seconds > hintCost(m);
function hint(m) {
  const unfound = m.words.filter(w => !m.found.includes(w));
  const best = unfound.reduce((acc, w) => w.length > acc.length ? w : acc, "");
  const cost = hintCost(m);
  if (best === "") return { ...m, message: "No unfound words left to nudge toward." };
  if (hintsOnBoard(m) >= 3) return { ...m, message: "No nudges left on this board (max 3); the cost only resets when you win a board." };
  if (m.seconds <= cost) return { ...m, message: `Not enough time for a nudge (${cost}s).` };
  let start = 99;
  for (let d = 0; d < CELLS; d++) if (traceFrom(m.grid, best, 0, d, 0)) { start = d; break; }
  const spent = { ...m, seconds: m.seconds - cost };
  return { ...spent, message: `Nudge #${hintsUsed(m) + 1} (-${cost}s): a ${best.length}-letter word starting with ${best[0]} at ${cellName(start)} scores ${plural(points(best), "point")}.${dangerNote(spent)}` };
}
function traceFrom(grid, word, i, cell, used) {
  if (grid[cell] !== word[i]) return false;
  if (i === word.length - 1) return true;
  const u = used | (1 << cell);
  for (let n = 0; n < CELLS; n++) if (!(u & (1 << n)) && adjacent(cell, n) && traceFrom(grid, word, i + 1, n, u)) return true;
  return false;
}
const showPath = m => (m.path.length ? `Path: ${pathWord(m)}.` : "Cleared the path.");
const shortPath = m => ({ ...m, message: m.path.length === 0 ? "Trace at least 3 dice, or type a word." : `Path needs at least 3 dice (now ${m.path.length}).` });
function applyCmd(m, cmd) {
  switch (cmd.k) {
    case "reset": {
      const dealt = boardModel(m.seed, xs(m.puzzle), "");
      const secs = clockForDebt(debt(m) + 1);
      return { ...dealt, seconds: secs, message: `Restarted level ${level(m)} on a fresh board: reach ${goalFor(maxPoints(dealt), level(m))} points in ${secs}s (retrying shrinks the clock until you win a board).` };
    }
    case "newboard": {
      const dealt = boardModel(m.seed, xs(m.puzzle), "");
      if (m.over && won(m)) {
        const lvl = level(m) + 1;
        return { ...dealt, message: `New board, level ${lvl}: reach ${goalFor(maxPoints(dealt), lvl)} points in ${ROUND}s.` };
      }
      const secs = clockForDebt(debt(m) + 1);
      if (m.over)
        return { ...dealt, seconds: secs, message: `New board, level ${level(m)} again after the loss: reach ${goalFor(maxPoints(dealt), level(m))} points in ${secs}s.` };
      const lvl = level(m) + 1;
      return { ...dealt, seconds: secs, message: `Board abandoned. New board, level ${lvl}: reach ${goalFor(maxPoints(dealt), lvl)} points in ${secs}s (skipping shrinks the clock until you win a board).` };
    }
    case "help": return { ...m, message: m.over ? `${INTRO} ${overNote(m)}` : `${INTRO} ${HELP}` };
    case "invalid": return { ...m, message: m.over ? `Not understood. ${overNote(m)}` : "Not understood. Type one word (3+ letters), one die name, or one button from the Buttons row; extra words change nothing. [?] shows the rules." };
    case "ignored": return m;
  }
  if (m.over) return cmd.k === "tick" ? m : { ...m, message: overNote(m) };
  switch (cmd.k) {
    case "tick": {
      if (m.seconds <= 1) return { ...m, seconds: 0, over: true, path: [], message: verdict(m, "Time is up -") };
      if ([31, 11, 6].includes(m.seconds)) {
        const left = m.seconds - 1;
        return { ...m, seconds: left, message: `Warning: ${left} seconds left, score ${m.score}/${goal(m)} goal.` };
      }
      return { ...m, seconds: m.seconds - 1 };
    }
    case "end": return { ...m, over: true, path: [], message: verdict(m, "Round over -") };
    case "clear": return m.path.length ? { ...m, path: [], message: "Cleared the path." } : { ...m, message: "Path is already empty." };
    case "back": {
      if (!m.path.length) return { ...m, message: "Nothing to take back." };
      const n = { ...m, path: m.path.slice(0, -1) };
      return { ...n, message: showPath(n) };
    }
    case "hint": return hint(m);
    case "enter": return m.path.length >= 3 ? guess(m, pathWord(m), true) : shortPath(m);
    case "cell": {
      const last = m.path[m.path.length - 1];
      if (m.path.length && cmd.cell === last) return m.path.length >= 3 ? guess(m, pathWord(m), true) : shortPath(m);
      if (m.path.includes(cmd.cell)) return { ...m, message: "That die is already in the path." };
      if (m.path.length && !adjacent(last, cmd.cell)) return { ...m, message: "Dice must touch the last die in the path." };
      const n = { ...m, path: [...m.path, cmd.cell] };
      return { ...n, message: showPath(n) };
    }
    case "guess": return guess(m, cmd.word, false);
  }
}
function canonical(m, cmd) {
  switch (cmd.k) {
    case "reset": return "reset";
    case "newboard": return m.over && won(m) ? "new" : m.over ? "onward" : "forfeit";
    case "tick": return "tick";
    case "end": return "end";
    case "enter": return "enter";
    case "clear": return "clear";
    case "back": return "back";
    case "hint": return hintAvailable(m) ? "nudge" : "nudge?";
    case "cell": return cellName(cmd.cell);
    case "guess": return cmd.word;
    case "help": return "?";
    case "invalid": return "!";
    default: return "";
  }
}
const same = (a, b) => JSON.stringify(a, (k, v) => (typeof v === "bigint" ? v.toString() : v)) === JSON.stringify(b, (k, v) => (typeof v === "bigint" ? v.toString() : v));
function apply(m, raw) {
  const cmd = parse(raw);
  const next = applyCmd(m, cmd);
  if (same(next, m)) return null;
  return { ...next, history: [...m.history, canonical(m, cmd)] };
}
function gridLines(m) {
  const last = m.path[m.path.length - 1];
  const die = c => (m.path.length && c === last ? `[${m.grid[c]}] ` : m.path.includes(c) ? `(${m.grid[c]}) ` : ` ${m.grid[c]}  `);
  const lines = ["  " + [0, 1, 2, 3].map(c => ` ${c + 1}  `).join("")];
  for (let r = 0; r < N; r++) lines.push(String.fromCharCode(65 + r) + " " + [0, 1, 2, 3].map(c => die(r * N + c)).join(""));
  return lines;
}
const missed = m => (m.over ? m.words.filter(w => !m.found.includes(w)) : []);
const listOr = (xs, none) => (xs.length ? xs.join(", ") : none);
function view(m) {
  const st = won(m) ? "won" : m.over ? "lost" : "playing";
  const danger = !m.over && m.seconds <= 30 ? " · DANGER" : "";
  const lines = [`LETTER LATTICE 4x4  seed=${m.seed}  board ${m.puzzle}  ${st}`, ...gridLines(m),
    `Level ${level(m)} · Time ${m.seconds}s · Score ${m.score}/${goal(m)} goal · Words ${m.found.length}/${m.words.length} · Misses ${m.misses} · Nudges ${hintsOnBoard(m)}/3${danger}`,
    `Path: ${m.path.length ? pathWord(m) : "none"}`, `Found: ${listOr(m.found, "none")}`];
  if (m.over) lines.push(`Missed: ${listOr(missed(m), "none")}`);
  return [...lines, m.message, HELP, buttonsLine(m)].join("\n");
}
function hash(m) {
  const words = [...[...m.grid].map(ch => ch.charCodeAt(0)), ...m.found.flatMap(w => [...[...w].map(ch => ch.charCodeAt(0)), 0]), 999, ...m.path, m.score, m.seconds, m.misses, m.over ? 1 : 0];
  return words.reduce((h, w) => xs(h ^ BigInt(w)), xs(m.puzzle ^ 6364136223846793005n));
}
function rec(m) {
  return {
    app_id: "letter-lattice", seed: Number(m.seed), board: m.puzzle.toString(),
    grid: [0, 1, 2, 3].map(r => m.grid.slice(r * 4, r * 4 + 4)), path: pathWord(m), path_cells: m.path.map(cellName),
    found: m.found, score: m.score, seconds_left: m.seconds, misses: m.misses, over: m.over, words_total: m.words.length,
    level: level(m), goal: goal(m), max_score: maxPoints(m), goal_reached: m.score >= goal(m), won: won(m),
    grade: grade(m), hints_used: hintsUsed(m), hints_on_board: hintsOnBoard(m),
    hint_cost: hintsOnBoard(m) >= 3 ? 0 : hintCost(m), debt: debt(m), clock_cap: clockCap(m), buttons: buttonsLine(m),
    missed_words: missed(m), message: m.message, view_grid: gridLines(m).join("\n"), hash: hash(m).toString(), history_length: m.history.length,
  };
}

let checked = 0;
function agree(app, ref, label) {
  const got = app.records(), want = rec(ref);
  for (const key of Object.keys(want)) assert.deepEqual(got[key], want[key], `${label}: ${key}`);
  assert.equal(got.app_result.outcome, ref.over ? "finished" : "in_progress", `${label}: outcome`);
  assert.equal(app.view(), view(ref), `${label}: view`);
  // The board's word list stays hidden until the round is over.
  if (!ref.over) {
    assert.deepEqual(got.missed_words, [], `${label}: missed words shown early`);
    assert.ok(!JSON.stringify(got).includes(ref.words.join("\",\"")), `${label}: word list leaked`);
  }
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
    else assert.equal(app.snapshot(), before, `${label}: no-change ${cmd} changed state`);
    agree(app, ref, `${label} after ${cmd}`);
  }
  return { app, ref };
}

const click = (x, y) => JSON.stringify({ type: "pointer", event: "release", button: "primary", is_click: true, x, y });
for (const seed of [0, 1, 7, 42, 2026]) {
  // A seeded random session: typed words, traced paths, clicks, nudges,
  // junk with extra arguments, deals and the clock.
  const board = init(seed);
  let r = BigInt(seed) + 99n;
  const script = [];
  for (let k = 0; k < 80; k++) {
    r = xs(r);
    const pick = Number((r >> 8n) % 1000n), kind = Number((r >> 20n) % 14n), die = Number(r % 16n);
    if (kind < 3) script.push(board.words[pick % board.words.length].toLowerCase());
    else if (kind === 3) script.push(WORDS[pick % WORDS.length].toLowerCase());
    else if (kind < 7) script.push(cellName(die).toLowerCase());
    else if (kind === 7) script.push(click(3 + 4 * (die % 4), 2 + Math.floor(die / 4)));
    else if (kind === 8) script.push(["enter", "back", "clear", "go", "takeback"][pick % 5]);
    else if (kind === 9) script.push("tick", "tick");
    else if (kind === 10) script.push(["qzx", "ab", "e5", "a1 b1", "hop extra", "new please", "[[go]]"][pick % 7]);
    else if (kind === 11) script.push(cellName(die).toLowerCase(), cellName(die).toLowerCase());
    else if (kind === 12) script.push(["nudge", "?"][pick % 2]);
    else script.push(["restart", "new", "end"][pick % 3]);
  }
  const { app, ref } = await drive(seed, script, `seed ${seed}`);
  const saved = app.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 5n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(), saved, `seed ${seed}: snapshot round trip`);
  assert.equal(resumed.view(), app.view(), `seed ${seed}: restored view`);

  // Typing every board word on a fresh board finds them all as a perfect
  // win, and the reveal shows nothing missed.
  const fresh = await WebWasmApp.instantiate(bytes, BigInt(seed));
  let cont = init(seed);
  for (const cmd of cont.words.map(w => w.toLowerCase())) { fresh.update(1, cmd); cont = apply(cont, cmd) ?? cont; }
  agree(fresh, cont, `seed ${seed} all words`);
  assert.equal(fresh.records().found.length, cont.words.length, `seed ${seed}: every word found`);
  assert.equal(fresh.records().won, true, `seed ${seed}: perfect win`);
  assert.equal(fresh.records().grade, "S", `seed ${seed}: unaided perfect grades S`);
  assert.deepEqual(fresh.records().missed_words, [], `seed ${seed}: nothing missed`);
  const beforeTick = fresh.snapshot();
  fresh.update(1, "tick");
  assert.equal(fresh.snapshot(), beforeTick, `seed ${seed}: tick after the round stays silent`);
  fresh.update(1, cont.words[0].toLowerCase());
  assert.equal(fresh.records().score, cont.score, `seed ${seed}: a finished round cannot score`);
  assert.equal(fresh.records().found.length, cont.words.length, `seed ${seed}: a finished round cannot find`);
}

// Button tokens alone win and lose seed 0, and every token in the opening
// row is an exact accepted command.
{
  const win = ["[c2]", "[d3]", "[d2]", "[go]", "[b3]", "[b4]", "[c4]", "[go]", "[b4]", "[c4]", "[c3]", "[go]",
    "[c2]", "[d3]", "[d4]", "[go]", "[c4]", "[d3]", "[d4]", "[go]", "[c3]", "[b3]", "[b4]", "[go]", "[end]"];
  const { app } = await drive(0, win, "button-only win");
  assert.equal(app.records().won, true, "button-only win");
  assert.equal(app.records().grade, "C", "button-only win grade");
  const lose = await drive(0, ["[end]"], "button-only lose");
  assert.equal(lose.app.records().over, true, "button-only lose ends");
  assert.equal(lose.app.records().won, false, "button-only lose");
  const opening = buttonsLine(init(0)).replace("Buttons: ", "").split(" ");
  for (const token of opening) {
    const one = await WebWasmApp.instantiate(bytes, 0n);
    one.update(1, token);
    assert.equal(one.records().history_length, 1, `button ${token} is accepted`);
    assert.ok(!one.records().message.startsWith("Not understood"), `button ${token} is understood`);
  }
}

// The clock runs out, a loss deal, a skip, a restart and illegal input.
await drive(4, ["a1", ...Array(181).fill("tick"), "new", "b2", "new", "reset", "c3"], "clock, new and reset");
// Nudge farming: cap, escalating cost across a restart.
await drive(0, ["nudge", "nudge", "nudge", "nudge", "restart", "nudge"], "nudge farm");
// Reveal then restart deals a fresh board, never the revealed one.
await drive(0, ["end", "restart", "end", "new", "end", "new"], "reveal and retry");
const app = await WebWasmApp.instantiate(bytes, 9n);
for (const bad of ["", "e1", "a5", "ab", "a1 b2", "x7y", "fly!", "abcdefghijklmnopq", "hop extra", "new please", "[[go]]"]) {
  const before = app.records();
  app.update(1, bad);
  const after = app.records();
  for (const key of ["board", "found", "path", "score", "seconds_left", "misses", "over"])
    assert.deepEqual(after[key], before[key], `junk changed ${key}: ${bad}`);
  assert.ok(after.message.startsWith("Not understood."), `junk explains itself: ${bad}`);
}
for (const silent of [click(1, 3), click(60, 3), click(5, 1),
  JSON.stringify({ type: "pointer", event: "release", button: "primary", is_click: true, x: 3, y: 3, pad: "x".repeat(200) })]) {
  const before = app.snapshot();
  app.update(1, silent);
  assert.equal(app.snapshot(), before, "non-die or oversized pointer event changed state");
}
assert.ok(app.view().includes("LETTER LATTICE 4x4"));
console.log(`Letter Lattice web WASM matched the reference after ${checked} checks across 5 seeds`);
