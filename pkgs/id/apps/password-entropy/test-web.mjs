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
const HELP = "Try check, then a password, or estimate 12 all. phrase 5 draws a passphrase; dice 16655 looks up a word by dice.";
const MORE = "Commands: check <password>, estimate <length> <classes>, phrase [3-12], dice <five dice 1-6>, seed <n>, rate <guesses a second>. Classes: lower, upper, digits, symbols, space, all.";
const NOTE = "Entropy assumes every character or word was picked at random; a password a person makes up is usually much weaker.";
const RATES = [1000n, 10000000000n];
const init = seed => ({ seed: BigInt(seed), rng: BigInt(seed), drawn: [], rate: 0n, mode: 0, a: 0, b: 0, words: [], message: HELP, ok: true });
const refuse = (m, message) => ({ ...m, ok: false, message });
function lines(m) {
  let b, head;
  if (m.mode === 1) {
    const p = pool(m.b);
    b = BigInt(m.a) * log2Fixed(p);
    head = [`${m.a} character${m.a === 1 ? "" : "s"} from ${p} symbol${p === 1 ? "" : "s"}: ${classNames(m.b).join(", ")}`];
  } else if (m.mode === 2) {
    b = BigInt(m.words.length) * log2Fixed(7776);
    head = [`Passphrase: ${m.words.map(i => WORDS[i]).join(" ")}`, `${m.words.length} words from the 7,776-word EFF list`];
  } else if (m.mode === 3) {
    b = log2Fixed(7776);
    head = [`Dice ${diceText(m.a)}: ${WORDS[m.a]}`, "One word from the 7,776-word EFF list"];
  } else return [];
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
function apply(m, raw, words) {
  const cmd = (words[0] ?? "").toLowerCase(), n = words.length;
  if (cmd === "check") {
    const at = raw.toLowerCase().indexOf("check");
    const rest = raw.slice(at + 5);
    const pw = rest.slice(1);
    if (rest === "" || pw === "") return refuse(m, "Give a password after check, such as check correct horse.");
    if (!/^[\x20-\x7e]+$/.test(pw)) return refuse(m, "Use printable ASCII letters, digits, symbols and spaces only.");
    if (pw.length > 128) return refuse(m, "Check at most 128 characters.");
    let mask = 0;
    for (const ch of pw) mask |= /[a-z]/.test(ch) ? 1 : /[A-Z]/.test(ch) ? 2 : /[0-9]/.test(ch) ? 4 : ch === " " ? 16 : 8;
    return estimate(m, pw.length, mask);
  }
  if (cmd === "estimate" && n >= 3) {
    const len = num(words[1]);
    if (len < 1n || len > 200n) return refuse(m, "Give a length from 1 to 200 characters.");
    let mask = 0;
    for (const w of words.slice(2)) { const c = WORD_CLASS[w.toLowerCase()]; if (!c) return refuse(m, `Classes are lower, upper, digits, symbols, space or all, not ${w}.`); mask |= c; }
    return estimate(m, Number(len), mask);
  }
  if (cmd === "phrase" && n <= 2) {
    const k = n === 1 ? 5n : num(words[1]);
    if (k < 3n || k > 12n) return refuse(m, "Draw from 3 to 12 words.");
    return draw(m, Number(k));
  }
  if (cmd === "dice" && n === 2) {
    if (!/^[1-6]{5}$/.test(words[1])) return refuse(m, "Give five dice from 1 to 6, such as dice 16655.");
    const i = [...words[1]].reduce((s, d) => s * 6 + Number(d) - 1, 0);
    return { ...m, mode: 3, a: i, words: [], ok: true, message: "Roll five dice for each word to pick a passphrase nobody can reproduce." };
  }
  if (cmd === "seed" && n === 2) {
    const s = num(words[1]);
    if (s < 0n || s > 18446744073709551615n) return refuse(m, "Give a seed from 0 to 18446744073709551615.");
    return { ...m, seed: s, rng: s, drawn: [], mode: m.mode === 2 ? 0 : m.mode, words: m.mode === 2 ? [] : m.words, ok: true, message: `Seeded the passphrase generator with ${s}. Anyone with the seed can draw the same words.` };
  }
  if (cmd === "rate" && n === 2) {
    const r = num(words[1]);
    if (r < 1n || r > 1000000000000000n) return refuse(m, "Give a rate from 1 to 1,000,000,000,000,000 guesses a second.");
    return { ...m, rate: r, ok: true, message: `Added ${grouped(r)} guesses a second.` };
  }
  return refuse(m, MORE);
}
function update(m, raw) {
  if (Buffer.byteLength(raw, "utf8") > 200) return refuse(m, "Use at most 200 UTF-8 bytes. Enter help for an example.");
  const line = raw.endsWith("\r\n") ? raw.slice(0, -2) : raw.endsWith("\n") ? raw.slice(0, -1) : raw;
  if (/[\r\n]/.test(line)) return refuse(m, "Enter one command at a time.");
  const words = line.trim().split(/[ \t]+/).filter(Boolean);
  if (line.trim() === "reset") return init(m.seed);
  if (line.trim() === "example") return example(m);
  if (words.length === 1 && (words[0] === "help" || words[0] === "?")) return { ...m, ok: true, message: `${MORE} ${HELP}` };
  return apply(m, line, words);
}
const example = m => estimate(m, 12, 15);
function snapshot(m) {
  const out = [`seed ${m.seed}`];
  if (m.rate > 0n) out.push(`rate ${m.rate}`);
  for (const k of m.drawn) out.push(`phrase ${k}`);
  if (m.mode === 1) out.push(`estimate ${m.a} ${CANON.filter((_, i) => (m.b >> i) & 1).join(" ")}`);
  if (m.mode === 3) out.push(`dice ${diceText(m.a)}`);
  return out.join("\n");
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
function restoreBody(text) {
  const entries = text.split("\n");
  let m = init(0);
  for (const [i, e] of entries.entries()) {
    const word = e.split(" ")[0];
    const allowed = i === 0 ? word === "seed" : ["rate", "phrase", "estimate", "dice"].includes(word);
    const next = update(m, e);
    if (!allowed || !next.ok) return init(0);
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
for (const bad of ["phrase 5", "help", "seed 1\ncheck hunter2", "seed 1\nbogus", "seed x", ""]) {
  app.restore(bad);
  assert.deepEqual(app.records().lines, [], bad);
  checks++;
}
console.log(`Password entropy web WASM matched the reference after ${checks} checks`);
