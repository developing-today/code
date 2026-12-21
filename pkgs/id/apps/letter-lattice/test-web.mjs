// Usage: node pkgs/id/apps/letter-lattice/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the dice roll, the board search
// over the bundled word list, scoring, the clock and the path rules must match
// the browser WASM board, words, messages and hash after every command; typing
// every board word must find them all; and the public records must not reveal
// the board's word list before the round is over.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

const bytes = await readFile(new URL("./web/letter-lattice-web.wasm", import.meta.url));
// The word list is data shared with the Roc module; everything else is ported.
const source = await readFile(new URL("./game/Game.roc", import.meta.url), "utf8");
const WORDS = [...source.slice(source.indexOf("corpus = [")).matchAll(/"([A-Z]+)"/g)].map(m => m[1]);
assert.ok(WORDS.length > 3000, "word list should load from Game.roc");

const N = 4, CELLS = 16;
const xs = s => { if (s === 0n) s = 88172645463325252n; const M=(1n<<64n)-1n; let a = s ^ ((s << 13n) & M); let b = a ^ (a >> 7n); return b ^ ((b << 17n) & M); };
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
// The first board in the chain from this number with at least 15 words.
function deal(puzzle) {
  let p = BigInt.asUintN(64, BigInt(puzzle));
  for (let k = 0; k < 20; k++) {
    const grid = roll(p), words = findable(grid);
    if (words.length >= 15) return { puzzle: p, grid, words };
    p = xs(p);
  }
  const grid = roll(p);
  return { puzzle: p, grid, words: findable(grid) };
}
const ROUND = 180;
const HELP = "Type a word, or trace one: A1 B2 C3 then enter (or the last die again), back, clear, tick, end, new, reset";
const INTRO = "Find words of three or more letters by chaining touching dice, each die once per word.";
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
const COMMANDS = ["reset", "new", "tick", "end", "enter", "clear", "back"];
function parseCell(w) { if (w.length !== 2) return -1; const r = w.charCodeAt(0) - 97, c = w.charCodeAt(1) - 49; return r >= 0 && r < N && c >= 0 && c < N ? r * N + c : -1; }
function parse(raw) {
  if (Buffer.byteLength(raw) > 200) return null;
  const text = raw.trim().replace(/[A-Z]/g, ch => ch.toLowerCase());
  if (text.startsWith("{")) return event(raw);
  if (COMMANDS.includes(text)) return { k: text };
  if (parseCell(text) >= 0) return { k: "cell", cell: parseCell(text) };
  if (/^[a-z]{3,16}$/.test(text)) return { k: "guess", word: text.toUpperCase() };
  return null;
}
function event(raw) {
  let d; try { d = JSON.parse(raw); } catch { return null; }
  if (!d || typeof d !== "object") return null;
  const num = v => typeof v === "number" && Number.isInteger(v) && v >= 0;
  if (!(d.type === "pointer" && d.event === "release" && d.button === "primary" && d.is_click === true && num(d.x) && num(d.y))) return null;
  const { x, y } = d;
  if (x >= 2 && y >= 2 && Math.floor((x - 2) / 4) < N && y - 2 < N) return { k: "cell", cell: (y - 2) * N + Math.floor((x - 2) / 4) };
  return null;
}
function guess(m, w) {
  const base = { ...m, path: [] };
  if (m.found.includes(w)) return { ...base, message: `${w} is already found.` };
  if (m.words.includes(w)) {
    const p = points(w);
    return { ...base, found: [...m.found, w], score: m.score + p, message: `${w} scores ${plural(p, "point")}.` };
  }
  if (WORDS.includes(w)) return { ...base, misses: m.misses + 1, message: `${w} is not on the board.` };
  return { ...base, misses: m.misses + 1, message: `${w} is not in the word list.` };
}
const showPath = m => (m.path.length ? `Path: ${pathWord(m)}.` : "Cleared the path.");
function applyCmd(m, cmd) {
  if (cmd.k === "reset") return init(m.seed);
  if (cmd.k === "new") return boardModel(m.seed, xs(m.puzzle), "New board.");
  if (m.over) return null;
  switch (cmd.k) {
    case "tick": {
      const s = m.seconds - 1;
      return s === 0 ? { ...m, seconds: 0, over: true, path: [], message: `Time is up: ${summary(m)}.` } : { ...m, seconds: s };
    }
    case "end": return { ...m, over: true, path: [], message: `Round over: ${summary(m)}.` };
    case "clear": return m.path.length ? { ...m, path: [], message: "Cleared the path." } : null;
    case "back": { if (!m.path.length) return null; const n = { ...m, path: m.path.slice(0, -1) }; return { ...n, message: showPath(n) }; }
    case "enter": return m.path.length >= 3 ? guess(m, pathWord(m)) : null;
    case "cell": {
      const last = m.path[m.path.length - 1];
      if (m.path.length && cmd.cell === last) return m.path.length >= 3 ? guess(m, pathWord(m)) : null;
      if (m.path.includes(cmd.cell) || (m.path.length && !adjacent(last, cmd.cell))) return null;
      const n = { ...m, path: [...m.path, cmd.cell] };
      return { ...n, message: showPath(n) };
    }
    case "guess": return guess(m, cmd.word);
  }
}
function canonical(m, cmd) {
  if (cmd.k === "cell") return cellName(cmd.cell);
  if (cmd.k === "guess") return cmd.word;
  return cmd.k;
}
const same = (a, b) => JSON.stringify(a, (k, v) => (typeof v === "bigint" ? v.toString() : v)) === JSON.stringify(b, (k, v) => (typeof v === "bigint" ? v.toString() : v));
function apply(m, raw) {
  const cmd = parse(raw); if (!cmd) return null;
  const next = applyCmd(m, cmd); if (!next || same(next, m)) return null;
  if (cmd.k === "reset") return next;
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
  const st = m.over ? "over" : "playing";
  const lines = [`LETTER LATTICE 4x4  seed=${m.seed}  board ${m.puzzle}  ${st}`, ...gridLines(m),
    `Time ${m.seconds}s · Score ${m.score} · Words ${m.found.length}/${m.words.length} · Misses ${m.misses}`,
    `Path: ${m.path.length ? pathWord(m) : "none"}`, `Found: ${listOr(m.found, "none")}`];
  if (m.over) lines.push(`Missed: ${listOr(missed(m), "none")}`);
  return [...lines, m.message, HELP].join("\n");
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
    missed_words: missed(m), message: m.message, view_grid: gridLines(m).join("\n"), hash: hash(m).toString(), history_length: m.history.length,
  };
}

let checked = 0;
function agree(app, ref, label) {
  const got = app.records(), want = rec(ref);
  for (const key of Object.keys(want)) assert.deepEqual(got[key], want[key], `${label}: ${key}`);
  assert.equal(got.app_result.outcome, ref.over ? "finished" : "in_progress", `${label}: outcome`);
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
    else assert.equal(app.snapshot(), before, `${label}: rejected ${cmd} changed state`);
    agree(app, ref, `${label} after ${cmd}`);
  }
  return { app, ref };
}

const click = (x, y) => JSON.stringify({ type: "pointer", event: "release", button: "primary", is_click: true, x, y });
for (const seed of [0, 1, 7, 42, 2026]) {
  // A seeded random session: typed words, traced paths, clicks, the clock.
  const board = init(seed);
  let r = BigInt(seed) + 99n;
  const script = [];
  for (let k = 0; k < 80; k++) {
    r = xs(r);
    const pick = Number((r >> 8n) % 1000n), kind = Number((r >> 20n) % 12n), die = Number(r % 16n);
    if (kind < 3) script.push(board.words[pick % board.words.length].toLowerCase());
    else if (kind === 3) script.push(WORDS[pick % WORDS.length].toLowerCase());
    else if (kind < 7) script.push(cellName(die).toLowerCase());
    else if (kind === 7) script.push(click(3 + 4 * (die % 4), 2 + Math.floor(die / 4)));
    else if (kind === 8) script.push(["enter", "back", "clear"][pick % 3]);
    else if (kind === 9) script.push("tick", "tick");
    else if (kind === 10) script.push(["qzx", "ab", "e5", "a1 b1"][pick % 4]);
    else script.push(cellName(die).toLowerCase(), cellName(die).toLowerCase());
  }
  const { app, ref } = await drive(seed, script, `seed ${seed}`);
  const saved = app.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 5n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(), saved, `seed ${seed}: snapshot round trip`);
  assert.equal(resumed.view(), app.view(), `seed ${seed}: restored view`);

  // Typing every board word finds them all, and the end reveals nothing missed.
  let cont = ref;
  for (const cmd of [...ref.words.map(w => w.toLowerCase()), "end"]) { app.update(1, cmd); resumed.update(1, cmd); cont = apply(cont, cmd) ?? cont; }
  agree(app, cont, `seed ${seed} all words`);
  assert.equal(app.records().found.length, ref.words.length, `seed ${seed}: every word found`);
  assert.deepEqual(app.records().missed_words, [], `seed ${seed}: nothing missed`);
  assert.equal(resumed.records().hash, app.records().hash, `seed ${seed}: restored game diverged`);
  const before = app.snapshot();
  app.update(1, "tick");
  app.update(1, ref.words[0].toLowerCase());
  assert.equal(app.snapshot(), before, `seed ${seed}: a finished round must not change`);
}

// The clock runs out, a new board, reset and illegal input.
await drive(4, ["a1", ...Array(181).fill("tick"), "new", "b2", "new", "reset", "c3"], "clock, new and reset");
const app = await WebWasmApp.instantiate(bytes, 9n);
for (const bad of ["", "e1", "a5", "ab", "a1 b2", "x7y", "enter", "back", "clear", "reset", "fly!", "abcdefghijklmnopq", click(1, 3), click(60, 3), click(5, 1)]) {
  const before = app.snapshot();
  app.update(1, bad);
  assert.equal(app.snapshot(), before, `illegal command changed state: ${bad}`);
}
assert.ok(app.view().includes("LETTER LATTICE 4x4"));
console.log(`Letter Lattice web WASM matched the reference after ${checked} checks across 5 seeds`);
