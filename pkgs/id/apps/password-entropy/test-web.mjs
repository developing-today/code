// Run with Node after web/build.sh. The reference below is a separate
// JavaScript estimator built on BigInt: it reads the EFF word list from the
// fleet crate's copy and computes its own table of roots, so the Roc fixed-point
// logarithms, durations, refusals, passphrases and snapshots are all checked
// against it on the issue's worked figures and on random sessions.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];
const file = new URL("./web/password-entropy-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
const list = await readFile(new URL("../../../fleet/crates/fleet/src/generate/eff_large_wordlist.txt", import.meta.url), "utf8");
const WORDS = list
  .trim()
  .split("\n")
  .map(line => line.split("\t")[1]);
assert.equal(WORDS.length, 7776);
// 2^(2^-i) for i from 1 to 30, in units of 2^-30.
const TABLE = Array.from({ length: 30 }, (_, i) => BigInt(Math.round(2 ** (2 ** -(i + 1)) * 2 ** 30)));
const M64 = (1n << 64n) - 1n;
const xs = s => { if (s === 0n) s = 88172645463325252n; let a = s ^ ((s << 13n) & M64); let b = a ^ (a >> 7n); return b ^ ((b << 17n) & M64); };
const FRAC = 30n, ONE = 1n << FRAC;
// log2(n) for n >= 1, in units of 2^-30.
function log2Fixed(n) {
  n = BigInt(n);
  let e = 0n; while ((n >> (e + 1n)) > 0n) e++;
  let x = e <= FRAC ? n << (FRAC - e) : n >> (e - FRAC), r = e << FRAC;
  for (let i = 0n; i < FRAC; i++) { x = (x * x) >> FRAC; if (x >= 2n * ONE) { x >>= 1n; r |= 1n << (FRAC - 1n - i); } }
  return r;
}
// floor(2^(f / 2^30) * scale).
function exp2Floor(f, scale) {
  const k = f >> FRAC; let m = ONE;
  for (let i = 0n; i < FRAC; i++) if ((f >> (FRAC - 1n - i)) & 1n) m = (m * TABLE[Number(i)]) >> FRAC;
  const p = m * BigInt(scale);
  return k <= FRAC ? p >> (FRAC - k) : p << (k - FRAC);
}
const tenths = b => (b * 10n + (ONE >> 1n)) >> FRAC;
const bitsText = b => { const t = tenths(b); return `${t / 10n}.${t % 10n}`; };
const L60 = log2Fixed(60), L3600 = log2Fixed(3600), L86400 = log2Fixed(86400), LY = log2Fixed(31557600);
const LKY = LY + log2Fixed(1000), LMY = LY + log2Fixed(1000000), LBY = LY + log2Fixed(1000000000), LTY = LY + log2Fixed(1000000000000);
const unit = (n, w) => `about ${n} ${w}${n === 1n ? "" : "s"}`;
const big = (t, w) => `about ${t / 10n}${t < 100n ? `.${t % 10n}` : ""} ${w} years`;
// How long trying 2^b guesses takes at a rate a second, in words.
function human(b, rate) {
  const lr = log2Fixed(rate);
  if (b < lr) return "less than a second";
  const ls = b - lr;
  if (ls < L60) return unit(exp2Floor(ls, 1), "second");
  if (ls < L3600) return unit(exp2Floor(ls - L60, 1), "minute");
  if (ls < L86400) return unit(exp2Floor(ls - L3600, 1), "hour");
  if (ls < LY) return unit(exp2Floor(ls - L86400, 1), "day");
  if (ls < LKY) return unit(exp2Floor(ls - LY, 1), "year");
  if (ls < LMY) return big(exp2Floor(ls - LKY, 10), "thousand");
  if (ls < LBY) return big(exp2Floor(ls - LMY, 10), "million");
  if (ls < LTY) return big(exp2Floor(ls - LBY, 10), "billion");
  return "more than a trillion years";
}
const grouped = n => n.toString().replace(/\B(?=(\d{3})+(?!\d))/g, ",");
const CLASSES = [["lowercase", 26], ["uppercase", 26], ["digits", 10], ["symbols", 32], ["space", 1]];
const WORD_CLASS = { lower: 1, lowercase: 1, upper: 2, uppercase: 2, digits: 4, digit: 4, symbols: 8, symbol: 8, space: 16, all: 15 };
const CANON = ["lower", "upper", "digits", "symbols", "space"];
const pool = mask => CLASSES.reduce((s, [, n], i) => (mask >> i) & 1 ? s + n : s, 0);
const classNames = mask => CLASSES.filter((_, i) => (mask >> i) & 1).map(([n]) => n);
const HELP = "Try check, then a password, or estimate 12 all. phrase 5 draws a passphrase; dice 16655 looks up a word by dice. stronger levels up the current result. challenge starts a scored round: land inside the bit window (it shifts each attempt) before moves run out.";
const MORE = "Commands: challenge (play), next (continue), hint (clue, costs 15 points), check <password>, estimate <length> <classes>, phrase [3-12] (passphrase), dice <five dice 1-6>, stronger (up), example, seed <n>, rate <guesses a second>, reset (restart), help. Classes: lower, upper, digits, symbols, space, all. Commands are case-insensitive; extra words are refused, not ignored.";
const NOTE = "Entropy assumes every character or word was picked at random; a password a person makes up is usually much weaker.";
const RATES = [1000n, 10000000000n];
const init = seed => ({ seed: BigInt(seed), rng: BigInt(seed), drawn: [], rate: 0n, mode: 0, a: 0, b: 0, words: [], message: HELP, ok: true, score: 0, best: 0, round: 1, moves: 0, phase: 0, target: 50, tries: 0, debt: 0, hinted: 0 });
const refuse = (m, message) => ({ ...m, ok: false, message });
const baseBits = round => 50 + 15 * (round >= 7 ? 6 : round >= 1 ? round - 1 : 0);
const spanBits = round => round <= 2 ? 20 : round <= 4 ? 15 : round <= 6 ? 10 : round <= 8 ? 8 : 5;
const moveBudget = round => round <= 2 ? 6 : round <= 4 ? 5 : round <= 6 ? 4 : 3;
const penaltyFor = round => round >= 7 ? 60 : round >= 1 ? 30 + 5 * (round - 1) : 30;
const applyPenalty = (m, penalty) => {
  const paid = Math.min(m.score, penalty);
  return { score: m.score - paid, debt: m.debt + (penalty - paid) };
};
const foundBits = m => m.mode === 1 ? BigInt(m.a) * log2Fixed(pool(m.b)) : m.mode === 2 ? BigInt(m.words.length) * log2Fixed(7776) : log2Fixed(7776);
function lines(m) {
  if (m.mode === 0) {
    if (m.phase !== 1) return [];
    const owed = m.debt > 0 ? `  Debt: ${m.debt}` : "";
    return [`Round ${m.round}: land ${m.target}-${m.target + spanBits(m.round)} bits`, `Moves left: ${m.moves}  Score: ${m.score}  Best: ${m.best}${owed}`];
  }
  let b, head;
  if (m.mode === 1) {
    const p = pool(m.b);
    b = BigInt(m.a) * log2Fixed(p);
    head = [`${m.a} character${m.a === 1 ? "" : "s"} from ${p} symbol${p === 1 ? "" : "s"}: ${classNames(m.b).join(", ")}`];
  } else if (m.mode === 2) {
    b = BigInt(m.words.length) * log2Fixed(7776);
    head = [`Passphrase: ${m.words.map(i => WORDS[i]).join(" ")}`, `${m.words.length} words from the 7,776-word EFF list`];
  } else {
    b = log2Fixed(7776);
    head = [`Dice ${diceText(m.a)}: ${WORDS[m.a]}`, "One word from the 7,776-word EFF list"];
  }
  if (m.phase === 1) {
    const lo = m.target, hi = lo + spanBits(m.round);
    const band = Number(b >> FRAC) < lo ? "below" : "above";
    const owed = m.debt > 0 ? `  Debt: ${m.debt}` : "";
    return [...head, `Challenge: ${band} the ${lo}-${hi} bit window (exact entropy hidden until the round ends)`, `Moves left: ${m.moves}  Score: ${m.score}  Best: ${m.best}${owed}`];
  }
  const rates = m.rate > 0n ? [...RATES, m.rate] : RATES;
  return [...head, `Entropy: ${bitsText(b)} bits, about 2^${bitsText(b)} guesses`, ...rates.map(r => `At ${grouped(r)} guesses a second, trying every guess takes ${human(b, r)}`)];
}
const diceText = i => { let s = ""; for (let k = 0; k < 5; k++) { s = String(i % 6 + 1) + s; i = Math.floor(i / 6); } return s; };
function draw(m, n) {
  let r = m.rng; const words = [];
  for (let k = 0; k < n; k++) { r = xs(r); words.push(Number(r % 7776n)); }
  return { ...m, rng: r, drawn: [...m.drawn, n], mode: 2, words, ok: true, message: NOTE };
}
function estimate(m, len, mask) { return { ...m, mode: 1, a: len, b: mask, words: [], ok: true, message: NOTE }; }
const num = w => (/^[0-9]{1,16}$/.test(w) ? BigInt(w) : -1n);
function finishMove(before, result) {
  if (before.phase !== 1 || !result.ok) return result;
  const left = Math.max(before.moves - 1, 0);
  const lo = before.target, hi = lo + spanBits(before.round);
  const whole = Number(foundBits(result) >> FRAC);
  if (whole >= lo && whole <= hi) {
    const points = 100 + left * 20 + (hi - whole) * 2;
    const repaid = Math.min(before.debt, points);
    const score = before.score + (points - repaid), debt = before.debt - repaid;
    const owed = debt > 0 ? `, debt ${debt} still to repay` : repaid > 0 ? ` (${repaid} repaid debt)` : "";
    return { ...result, score, debt, best: Math.max(before.best, score), round: before.round + 1, moves: left, phase: 2, hinted: 0, ok: true, message: `WIN! ${whole} bits landed in the ${lo}-${hi} window. +${points} points, score ${score}${owed}. Press next for round ${before.round + 1}.` };
  }
  if (left === 0) {
    const penalty = penaltyFor(before.round);
    const charged = applyPenalty(before, penalty);
    const band = whole < lo ? "below" : "above";
    const owed = charged.debt > 0 ? `, debt ${charged.debt} to repay from future wins` : "";
    return { ...result, score: charged.score, debt: charged.debt, moves: 0, phase: 3, hinted: 0, ok: true, message: `LOSE: out of moves, last result ${band} the ${lo}-${hi} window (-${penalty} points, score ${charged.score}${owed}). Exact entropy is shown again. Press next to retry round ${before.round}.` };
  }
  const band = whole < lo ? "Below" : "Above";
  return { ...result, moves: left, ok: true, message: `${band} the ${lo}-${hi} window. ${left} moves left; exact entropy stays hidden until the round ends.` };
}
function startRound(m) {
  const tries = m.tries + 1;
  const lo = baseBits(m.round) + ((tries * 37 + m.round * 17) % 11);
  const hi = lo + spanBits(m.round), budget = moveBudget(m.round);
  const owed = m.debt > 0 ? `, debt ${m.debt} to repay` : "";
  return { ...m, mode: 0, a: 0, b: 0, words: [], phase: 1, moves: budget, target: lo, tries, hinted: 0, ok: true, message: `Round ${m.round}: land ${lo}-${hi} bits in ${budget} moves. Estimate, check, phrase, dice, example and stronger each spend a move; exact entropy is hidden until the round ends. Score ${m.score}${owed}.` };
}
function resetModel(m) {
  const penalty = m.phase === 1 ? penaltyFor(m.round) : 0;
  const charged = applyPenalty(m, penalty);
  const owed = charged.debt > 0 ? `, debt ${charged.debt} to repay from future wins` : "";
  const message = m.phase === 1
    ? `Round forfeited (-${penalty} points). Seed, rate and generator position kept; score ${charged.score}${owed}, next challenge is round ${m.round}.`
    : "Reset. Seed, rate, generator position and score kept, so the next phrase continues the sequence instead of replaying it.";
  return { ...m, mode: 0, a: 0, b: 0, words: [], phase: 0, moves: 0, hinted: 0, score: charged.score, debt: charged.debt, ok: true, message };
}
const canonical = w => ({ passphrase: "phrase", up: "stronger", level: "stronger", play: "challenge", start: "challenge", continue: "next", clue: "hint", restart: "reset", clear: "reset", est: "estimate" })[w.toLowerCase()] ?? w.toLowerCase();
const ROUND_OVER = "The round is over. Press next to play on, or reset to return to the tool.";
function apply(m, raw, words) {
  const cmd = canonical(words[0] ?? ""), n = words.length;
  const roundOver = m.phase === 2 || m.phase === 3;
  if (n === 0) return refuse(m, "Type a command, such as challenge, phrase, or estimate 12 all. Enter help for the full list.");
  if (cmd === "help" || cmd === "?") return n === 1 ? { ...m, ok: true, message: `${MORE} ${HELP}` } : refuse(m, "Use help on its own; extra words change nothing.");
  if (cmd === "reset") return n === 1 ? resetModel(m) : refuse(m, "Use reset on its own; extra words change nothing and nothing was wiped.");
  if (cmd === "example") {
    if (n !== 1) return refuse(m, "Use example on its own; extra words change nothing.");
    if (roundOver) return refuse(m, ROUND_OVER);
    return finishMove(m, estimate(m, 12, 15));
  }
  if (cmd === "challenge") {
    if (n !== 1) return refuse(m, "Use challenge on its own; extra words change nothing.");
    if (m.phase === 1) return refuse(m, `Round ${m.round} is already live with ${m.moves} moves left. Finish it, or reset to forfeit it.`);
    if (roundOver) return refuse(m, ROUND_OVER);
    return startRound(m);
  }
  if (cmd === "next") {
    if (n !== 1) return refuse(m, "Use next on its own; extra words change nothing.");
    if (roundOver) return startRound(m);
    if (m.phase === 1) return refuse(m, `Round ${m.round} is still live with ${m.moves} moves left; next unlocks when it ends.`);
    return refuse(m, `No round to advance. Press challenge to start round ${m.round}.`);
  }
  if (cmd === "hint") {
    if (n !== 1) return refuse(m, "Use hint on its own; extra words change nothing.");
    if (m.phase !== 1) return refuse(m, "Hints only work in a live round. Press challenge first.");
    if (m.hinted === 1) return refuse(m, "This round's hint is already bought; a second one would say the same and charge again, so it is refused.");
    if (m.score < 15) return refuse(m, `A hint costs 15 points and your score is ${m.score}; hints are never free. Win a round first.`);
    return { ...m, score: m.score - 15, hinted: 1, ok: true, message: `Hint (-15 points, score ${m.score - 15}): one passphrase word is about 12.9 bits, one all-class character about 6.6 bits, one lowercase character about 4.7 bits. Aim just past ${m.target} bits; overshooting wastes a move.` };
  }
  if (cmd === "check") {
    if (roundOver) return refuse(m, ROUND_OVER);
    const at = raw.toLowerCase().indexOf("check");
    const rest = raw.slice(at + 5);
    const pw = rest.slice(1);
    if (rest === "" || pw === "") return refuse(m, "Give a password after check, such as check correct horse.");
    if (!/^[\x20-\x7e]+$/.test(pw)) return refuse(m, "Use printable ASCII letters, digits, symbols and spaces only.");
    if (pw.length > 128) return refuse(m, "Check at most 128 characters.");
    let mask = 0;
    for (const ch of pw) mask |= /[a-z]/.test(ch) ? 1 : /[A-Z]/.test(ch) ? 2 : /[0-9]/.test(ch) ? 4 : ch === " " ? 16 : 8;
    return finishMove(m, estimate(m, pw.length, mask));
  }
  if (cmd === "estimate") {
    if (roundOver) return refuse(m, ROUND_OVER);
    if (n < 3) return refuse(m, "Give estimate <length> <classes>, such as estimate 12 all.");
    const len = num(words[1]);
    if (len < 1n || len > 200n) return refuse(m, "Give a length from 1 to 200 characters.");
    let mask = 0;
    for (const w of words.slice(2)) { const c = WORD_CLASS[w.toLowerCase()]; if (!c) return refuse(m, `Classes are lower, upper, digits, symbols, space or all, not ${w}.`); mask |= c; }
    return finishMove(m, estimate(m, Number(len), mask));
  }
  if (cmd === "phrase") {
    if (roundOver) return refuse(m, ROUND_OVER);
    if (n > 2) return refuse(m, "Use phrase or phrase <3-12> with no extra words.");
    const k = n === 1 ? 5n : num(words[1]);
    if (k < 3n || k > 12n) return refuse(m, "Draw from 3 to 12 words.");
    return finishMove(m, draw(m, Number(k)));
  }
  if (cmd === "dice") {
    if (roundOver) return refuse(m, ROUND_OVER);
    if (n !== 2) return refuse(m, "Give dice <five dice 1-6> with no extra words, such as dice 16655.");
    if (!/^[1-6]{5}$/.test(words[1])) return refuse(m, "Give five dice from 1 to 6, such as dice 16655.");
    const i = [...words[1]].reduce((s, d) => s * 6 + Number(d) - 1, 0);
    return finishMove(m, { ...m, mode: 3, a: i, words: [], ok: true, message: "Roll five dice for each word to pick a passphrase nobody can reproduce." });
  }
  if (cmd === "stronger") {
    if (n !== 1) return refuse(m, "Use stronger on its own; extra words change nothing.");
    if (roundOver) return refuse(m, ROUND_OVER);
    if (m.mode === 1) {
      if (m.a >= 200) return refuse(m, "Already at the 200-character maximum.");
      return finishMove(m, estimate(m, Math.min(m.a + 4, 200), m.b));
    }
    if (m.mode === 2) {
      if (m.words.length >= 12) return refuse(m, "Already at the 12-word maximum.");
      return finishMove(m, draw(m, m.words.length + 1));
    }
    if (m.mode === 3) return finishMove(m, draw(m, 5));
    return finishMove(m, estimate(m, 16, 15));
  }
  if (cmd === "seed") {
    if (n !== 2) return refuse(m, "Give seed <n> with no extra words.");
    if (m.phase !== 0) return refuse(m, "Seed is locked during a round, so a passphrase cannot be rerolled. Reset to return to the tool first.");
    const s = num(words[1]);
    if (s < 0n) return refuse(m, "Give a seed from 0 to 9999999999999999 (up to 16 digits).");
    return { ...m, seed: s, rng: s, drawn: [], mode: m.mode === 2 ? 0 : m.mode, words: [], ok: true, message: `Seeded the passphrase generator with ${s}. Anyone with the seed can draw the same words.` };
  }
  if (cmd === "rate") {
    if (n !== 2) return refuse(m, "Give rate <guesses a second> with no extra words.");
    if (m.phase !== 0) return refuse(m, "Rate is locked during a round, like seed, so setup cannot be changed mid-round for free. Reset to return to the tool first.");
    const r = num(words[1]);
    if (r < 1n || r > 1000000000000000n) return refuse(m, "Give a rate from 1 to 1,000,000,000,000,000 guesses a second.");
    return { ...m, rate: r, ok: true, message: `Added ${grouped(r)} guesses a second.` };
  }
  return refuse(m, `Unknown command '${cmd}'. ${MORE}`);
}
function update(m, raw) {
  if (Buffer.byteLength(raw, "utf8") > 200) return refuse(m, "Use at most 200 UTF-8 bytes. Enter help for an example.");
  const line = raw.endsWith("\r\n") ? raw.slice(0, -2) : raw.endsWith("\n") ? raw.slice(0, -1) : raw;
  if (/[\r\n]/.test(line)) return refuse(m, "Enter one command at a time.");
  const words = line.trim().split(/[ \t]+/).filter(Boolean);
  return apply(m, line, words);
}
function gameCheck(body, m) {
  const text = `${body}|${m.score}|${m.best}|${m.round}|${m.phase}|${m.moves}|${m.target}|${m.tries}|${m.debt}|${m.hinted}`;
  let h = 1469598103934665603n;
  for (const b of Buffer.from(text, "utf8")) {
    const turned = ((h << 7n) & M64) ^ (h >> 57n);
    h = turned ^ BigInt(b + 1);
  }
  return h % 1000000000000n;
}
function snapshot(m) {
  const out = [`seed ${m.seed}`];
  if (m.rate > 0n) out.push(`rate ${m.rate}`);
  for (const k of m.drawn) out.push(`phrase ${k}`);
  if (m.mode === 1) out.push(`estimate ${m.a} ${CANON.filter((_, i) => (m.b >> i) & 1).join(" ")}`);
  else if (m.mode === 3) out.push(`dice ${diceText(m.a)}`);
  else if (m.mode === 0 && m.drawn.length > 0) out.push("clear");
  const body = out.join("\n");
  if (m.phase !== 0 || m.score > 0 || m.best > 0 || m.round > 1 || m.tries > 0 || m.debt > 0) {
    return `${body}\ngame ${m.score} ${m.best} ${m.round} ${m.phase} ${m.moves} ${m.target} ${m.tries} ${m.debt} ${m.hinted} ${gameCheck(body, m)}`;
  }
  return body;
}
// The app keeps its status line after the body, as Panel.with_status writes it.
function restore(text) {
  const [body, status, ...rest] = text.split("\n#status ");
  const m = restoreBody(body);
  if (status === undefined || rest.length > 0) return m;
  if (!/^[01] /.test(status)) return m;
  const message = status
    .slice(2)
    .split("\\\\")
    .map((piece) => piece.split("\\n").join("\n"))
    .join("\\");
  return snapshot(m) === body ? { ...m, message, ok: status[0] === "1" } : m;
}
function restoreGame(m, entry, body) {
  const parts = entry.split(" ");
  if (parts.length !== 11 || !parts.slice(1).every(w => /^[0-9]{1,16}$/.test(w))) return null;
  const [score, best, round, phase, moves, target, tries, debt, hinted] = parts.slice(1, 10).map(Number);
  const candidate = { ...m, score, best, round, phase, moves, target, tries, debt, hinted };
  const winCap = round >= 1 && round <= 10000 ? 240 * (round - 1) : 0;
  const movesOk = phase === 0 || phase === 3 ? moves === 0
    : phase === 1 ? moves >= 1 && moves <= moveBudget(round)
    : phase === 2 ? round >= 2 && moves < moveBudget(round - 1)
    : false;
  const triesOk = tries <= 100000 && (phase === 1 || phase === 3 ? tries >= round : tries + 1 >= round);
  const freshOk = tries > 0 || (phase === 0 && round === 1 && score === 0 && best === 0 && debt === 0 && hinted === 0 && target === 50);
  const valid = round >= 1 && round <= 10000 && phase <= 3 && score <= winCap && best >= score && best <= winCap
    && movesOk && target >= 50 && target <= 150 && triesOk && debt <= 60 * tries && (debt === 0 || score === 0)
    && hinted <= 1 && (hinted === 0 || phase === 1) && (phase < 2 || m.mode !== 0) && freshOk
    && BigInt(parts[10]) === gameCheck(body, candidate);
  if (!valid) return null;
  const owed = debt > 0 ? ` Debt ${debt} to repay.` : "";
  const message = phase === 1 ? `Round ${round} restored with ${moves} moves left. Score ${score}.${owed}`
    : phase === 2 ? `Win restored. Score ${score}.${owed} Press next for round ${round}.`
    : phase === 3 ? `Loss restored. Score ${score}.${owed} Press next to retry round ${round}.`
    : `Score ${score} restored; next challenge is round ${round}.${owed}`;
  return { ...candidate, ok: true, message };
}
function restoreBody(text) {
  const entries = text.split("\n");
  if (entries.length > 8192) return init(0);
  let m = init(0);
  for (const [i, e] of entries.entries()) {
    const word = e.split(" ")[0];
    const allowed = i === 0 ? word === "seed" : ["rate", "phrase", "estimate", "dice", "clear", "game"].includes(word);
    if (!allowed) return init(0);
    if (word === "game") {
      if (i + 1 !== entries.length) return init(0);
      const restored = restoreGame(m, e, entries.slice(0, i).join("\n"));
      return restored ?? init(0);
    }
    const next = update(m, e);
    if (!next.ok) return init(0);
    m = next;
  }
  return m;
}

let checks = 0;
let ref = init(0);
const same = (cmd, where) => {
  const got = app.records();
  assert.equal(got.ok, ref.ok, `${where}: ${JSON.stringify(cmd)} ok`);
  assert.equal(got.message, ref.message, `${where}: ${JSON.stringify(cmd)} message`);
  assert.deepEqual(got.lines, lines(ref), `${where}: ${JSON.stringify(cmd)} lines`);
  checks++;
};
const send = (cmd, where) => {
  app.update(1, cmd);
  ref = update(ref, cmd);
  same(cmd, where);
};
// The figures from the issue: 12 characters from all 94 symbols, then five words.
send("example", "fixture");
assert.equal(app.records().lines[1], "Entropy: 78.7 bits, about 2^78.7 guesses");
send("phrase 5", "fixture");
assert.equal(app.records().lines[0], "Passphrase: pluck banana absentee idealism prognosis");
assert.equal(app.records().lines[2], "Entropy: 64.6 bits, about 2^64.6 guesses");
send("dice 16655", "fixture");
assert.equal(app.records().lines[0], "Dice 16655: contusion");
// A checked password never reaches the snapshot or the records.
send("check Tr0ub4dor&3", "fixture");
assert.equal(snapshotBody(app.snapshot()), "seed 0\nphrase 5\nestimate 11 lower upper digits symbols");
assert.ok(!JSON.stringify(app.records()).includes("Tr0ub4dor"));
// Challenge to a loss (debt at score 0), a repaid retry win, a bought hint
// that cannot be bought twice, locked setup mid-round, and a forfeit.
send("challenge", "game");
send("hint", "game");
send("rate 5", "game");
for (let i = 0; i < 6; i++) send("estimate 1 lower", "game loss");
assert.ok(app.records().message.includes("debt 30 to repay"));
send("next", "game");
send("phrase", "game repaid win");
send("next", "game");
send("hint", "game");
send("hint", "game repeat hint refused");
send("estimate 11 all", "game win");
send("next", "game");
send("reset", "game forfeit");
{
  const saved = app.snapshot();
  assert.equal(snapshotBody(saved), snapshot(ref), "game snapshot");
  app.restore(saved);
  ref = restore(saved);
  same("restore", "game snapshot restore");
}

// Random sessions over every command and refusal.
let seed = 2183;
const rand = n => {
  seed = (seed * 1103515245 + 12345) % 2147483648;
  return Math.floor(seed / 65536) % n;
};
const pick = xs => xs[rand(xs.length)];
const printable = () => {
  const n = pick([1, 3, 8, 11, 16, 24, 40, 128, 129]);
  let s = "";
  for (let i = 0; i < n; i++) s += String.fromCharCode(32 + rand(95));
  return s;
};
const klass = () => pick(["lower", "Upper", "digits", "digit", "symbols", "SYMBOL", "space", "all", "lowercase", "vowels", "emoji"]);
const dice = () => (rand(5) === 0 ? pick(["1234", "123456", "16675", "0aaaa", "66666"]) : Array.from({ length: 5 }, () => 1 + rand(6)).join(""));
for (let round = 0; round < 6; round++) {
  send("reset", `round ${round}`);
  for (let step = 0; step < 200; step++) {
    const r = rand(16);
    const cmd =
      r < 3 ? `check ${printable()}`
      : r < 6 ? `estimate ${pick(["1", "8", "12", "20", "200", "201", "0", "x", "64"])} ${klass()}${rand(2) ? ` ${klass()}` : ""}`
      : r < 9 ? `phrase ${pick(["", "3", "5", "6", "12", "13", "2", "four"])}`.trim()
      : r < 10 ? `dice ${dice()}`
      : r < 11 ? `seed ${pick(["0", "1", "42", "2183", "9999999999999999", "x", "-1"])}`
      : r < 12 ? `rate ${pick(["1", "1000", "123456789", "1000000000000000", "1000000000000001", "0", "x"])}`
      : r < 14 ? pick(["help", "?", "example", "  ESTIMATE 10 all  ", "Check  two  spaces ", "check", "check ", "check café"])
      : pick(["", "bogus", "estimate 12", "dice", "seed", "rate 1 2", "a\nb", "x".repeat(201)]);
    send(cmd, `round ${round} step ${step}`);
    if (step % 20 === 19) {
      const saved = app.snapshot();
      assert.equal(snapshotBody(saved), snapshot(ref), `round ${round} step ${step} snapshot`);
      app.update(1, "reset");
      app.restore(saved);
      ref = restore(saved);
      same("restore", `round ${round} step ${step}`);
    }
  }
}
// Bad snapshots restore the blank estimator.
const forgeBody = "seed 0\nestimate 10 lower upper digits symbols";
const forge = fields => `${forgeBody}\ngame ${fields.score} ${fields.best} ${fields.round} ${fields.phase} ${fields.moves} ${fields.target} ${fields.tries} ${fields.debt} ${fields.hinted} ${gameCheck(forgeBody, fields)}`;
const forgedRich = forge({ score: 999, best: 999, round: 2, phase: 2, moves: 0, target: 74, tries: 1, debt: 0, hinted: 0 });
const forgedFrozen = forge({ score: 0, best: 0, round: 1, phase: 1, moves: 0, target: 60, tries: 1, debt: 0, hinted: 0 });
for (const bad of ["phrase 5", "help", "seed 1\ncheck hunter2", "seed 1\nbogus", "seed x", "", "seed 0\ngame 999 999 9 2 0 74 9 0 0 123", forgedRich, forgedFrozen]) {
  app.restore(bad);
  assert.deepEqual(app.records().lines, [], bad);
  checks++;
}
console.log(`Password entropy web WASM matched the reference after ${checks} checks`);
