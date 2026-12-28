// Run with Node after web/build.sh. The reference below is a separate
// JavaScript estimator, so the Roc rounding, rates, refusals and snapshots are
// all checked against it on the worked example and on random sessions.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];
const file = new URL("./web/paycheck-estimator-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
const HELP = "Try salary 80000 biweekly, then withhold 22. Rates are yours to enter; this is an estimate, not tax advice. Or play the arcade challenge: challenge starts a seeded 9-round quiz (goal 600, 3 lives; winning then typing next raises the goal, losing naturally eases it, quitting does not), answer <dollars> (or guess) answers, hint adds escalating debt (cap 3 a game, carried through quit and reset until a game finishes naturally), next forfeits the round and a life, quit forfeits the game, restart retries the seed with fresh questions after the end. The estimator is locked while a challenge runs so it cannot leak the answer.";
const MORE =
  "Commands: salary <yearly> [period], wage <per cheque> [period], hourly <rate> <hours a week> [period], paid <period>, withhold [name] <percent>, drop <name>, clear, challenge [seed], answer <dollars>, hint, next, quit, restart, example, reset, reset all, help. Periods: weekly, biweekly, semimonthly, monthly, quarterly, annually.";
const ESTIMATE = "An estimate from the rates you entered, not tax advice.";
const RESET = "Reset: challenge cleared, your pay setup is kept. Type reset all to clear the pay setup too, or challenge to play.";
const RESET_ALL = "Reset all: pay setup and challenge cleared; challenge lineage (tier, attempt, hint debt) is kept. Type challenge to play.";
// Idle challenge lines (tier 0, no debt, attempt 0) under the estimate.
const GAME_LINES = [
  "GOAL: reach 600 in 9 rounds (tier 0). DANGER: a wrong answer or next costs 1 of 3 lives; hints cap at 3 a game and add debt that carries through quit and reset until a game finishes naturally.",
  "SCORE: 0 / GOAL: 600  Lives: 3  Hint debt: 0  Attempt: 0",
  "Buttons: [challenge] [example] [reset] [help]",
];
const LIMIT = 9999999999;
const PERIODS = [
  ["weekly", 52, "weekly"],
  ["biweekly", 26, "every two weeks"],
  ["semimonthly", 24, "twice a month"],
  ["monthly", 12, "monthly"],
  ["quarterly", 4, "quarterly"],
  ["annually", 1, "once a year"],
];
const ALIAS = { fortnightly: "biweekly", "twice-monthly": "semimonthly", yearly: "annually", annual: "annually" };
const init = () => ({ basis: 0, amount: 0, hours: 0, period: 1, rates: [], message: HELP, ok: true });
const lower = w => w.replace(/[A-Z]/g, c => c.toLowerCase());
const divRound = (n, d) => Math.floor((n * 2 + d) / (d * 2));
const amount = w => (/^[0-9]{1,6}(\.[0-9]{1,2})?$/.test(w) ? Math.round(Number(w) * 100) : -1);
const percent = w => amount(w.endsWith("%") ? w.slice(0, -1) : w);
const money = c => `$${Math.floor(c / 100).toLocaleString("en-US")}.${String(c % 100).padStart(2, "0")}`;
const hundredths = n => {
  const p = n % 100;
  return `${Math.floor(n / 100)}${p === 0 ? "" : p % 10 === 0 ? `.${p / 10}` : `.${String(p).padStart(2, "0")}`}`;
};
const fixed = n => `${Math.floor(n / 100)}.${String(n % 100).padStart(2, "0")}`;
const plural = (n, w) => `${n} ${w}${n === 1 ? "" : "s"}`;
const periodIndex = w => {
  const k = ALIAS[lower(w)] ?? lower(w);
  const i = PERIODS.findIndex(p => p[0] === k);
  return i < 0 ? PERIODS.length : i;
};
const yearly = m => (m.basis === 1 ? m.amount : m.basis === 2 ? m.amount * PERIODS[m.period][1] : m.basis === 3 ? divRound(m.amount * m.hours * 52, 100) : 0);
const cheque = m => (m.basis === 2 ? m.amount : divRound(yearly(m), PERIODS[m.period][1]));
const total = rates => rates.reduce((s, r) => s + r.pct, 0);
function lines(m) {
  if (m.basis === 0) return [...GAME_LINES];
  const [, n, adverb] = PERIODS[m.period];
  const year = yearly(m), each = cheque(m);
  const hc = m.rates.map(r => divRound(each * r.pct, 10000)), hy = m.rates.map(r => divRound(year * r.pct, 10000));
  const both = (a, b) => `${money(a)} a cheque, ${money(b)} a year`;
  const out = [];
  if (m.basis === 3) out.push(`At ${money(m.amount)} an hour for ${hundredths(m.hours)} hours a week, 52 weeks a year`);
  out.push(`Paid ${adverb}: ${plural(n, "cheque")} a year`, `Gross: ${both(each, year)}`);
  m.rates.forEach((r, i) => out.push(`${r.name} ${hundredths(r.pct)}%: ${both(hc[i], hy[i])}`));
  out.push(`Net: ${both(Math.max(0, each - hc.reduce((a, b) => a + b, 0)), Math.max(0, year - hy.reduce((a, b) => a + b, 0)))}`);
  out.push(m.rates.length ? `Withheld: ${hundredths(total(m.rates))}% of gross` : "No withholding entered, so net pay equals gross pay.");
  if (each * n !== year) out.push(`Cheques round to the cent, so ${plural(n, "cheque")} pay ${money(each * n)} gross.`);
  return [...out, ...GAME_LINES];
}
const refuse = (m, message) => ({ ...m, ok: false, message: `ERROR: ${message}` });
const refusePlain = (m, message) => ({ ...m, ok: false, message });
function setPay(m, basis, amt, hours, word) {
  const period = word === "" ? m.period : periodIndex(word);
  if (period >= PERIODS.length) return refuse(m, "Choose a pay period: weekly, biweekly, semimonthly, monthly, quarterly or annually.");
  const next = { ...m, basis, amount: amt, hours, period, ok: true, message: ESTIMATE };
  if (yearly(next) === 0) return refuse(m, "Enter pay above $0.");
  if (yearly(next) > LIMIT) return refuse(m, "Keep yearly pay at or below $99,999,999.99.");
  return next;
}
function withhold(m, name, word) {
  const pct = percent(word);
  const replaced = m.rates.some(r => r.name === name);
  const rates = replaced ? m.rates.map(r => (r.name === name ? { name, pct } : r)) : [...m.rates, { name, pct }];
  if (m.basis === 0) return refuse(m, "Enter pay first, such as salary 80000.");
  if (!/^[a-z][a-z0-9-]{0,15}$/.test(name)) return refuse(m, "Name a rate with 1 to 16 letters, digits or dashes, starting with a letter, such as federal or state.");
  if (pct < 0 || pct > 10000) return refuse(m, "Give a rate from 0 to 100 percent, with at most two decimals.");
  if (!replaced && m.rates.length >= 8) return refuse(m, "Up to 8 rates fit. Drop one first, or combine them.");
  if (total(rates) > 10000) return refuse(m, "The rates would add up to more than 100 percent.");
  return { ...m, rates, ok: true, message: ESTIMATE };
}
function apply(m, words) {
  const cmd = lower(words[0] ?? ""), n = words.length, arg = i => words[i] ?? "";
  const amt = amount(arg(1));
  if ((cmd === "salary" || cmd === "wage") && (n === 2 || n === 3)) {
    if (amt < 0) return refuse(m, "Use an amount from 0 to 999999.99, without currency signs or commas.");
    return setPay(m, cmd === "salary" ? 1 : 2, amt, 0, arg(2));
  }
  if (cmd === "hourly" && (n === 3 || n === 4)) {
    const hours = amount(arg(2));
    if (amt < 0) return refuse(m, "Use an hourly rate from 0 to 999999.99, without currency signs or commas.");
    if (hours < 0 || hours > 16800) return refuse(m, "Give hours a week from 0 to 168, with at most two decimals.");
    return setPay(m, 3, amt, hours, arg(3));
  }
  if (cmd === "paid" && n === 2) return m.basis === 0 ? refuse(m, "Enter pay first, such as salary 80000.") : setPay(m, m.basis, m.amount, m.hours, arg(1));
  if (cmd === "withhold" && n === 2) return withhold(m, "combined", arg(1));
  if (cmd === "withhold" && n === 3) return withhold(m, lower(arg(1)), arg(2));
  if (cmd === "drop" && n === 2) {
    const name = lower(arg(1));
    const kept = m.rates.filter(r => r.name !== name);
    return kept.length === m.rates.length ? refuse(m, `No rate is named ${name}.`) : { ...m, rates: kept, ok: true, message: ESTIMATE };
  }
  if (cmd === "clear" && n === 1) return m.rates.length === 0 ? refuse(m, "No rates to clear.") : { ...m, rates: [], ok: true, message: ESTIMATE };
  return refuse(m, MORE);
}
const example = () => apply(apply(init(), ["salary", "80000", "biweekly"]), ["withhold", "22"]);
function update(m, raw) {
  if (Buffer.byteLength(raw, "utf8") > 200) return refusePlain(m, "Use at most 200 UTF-8 bytes. Enter help for an example.");
  const line = raw.endsWith("\r\n") ? raw.slice(0, -2) : raw.endsWith("\n") ? raw.slice(0, -1) : raw;
  if (/[\r\n]/.test(line)) return refusePlain(m, "Enter one command at a time.");
  const words = line.trim().split(/[ \t]+/).filter(Boolean);
  if (lower(line.trim()) === "reset") return { ...m, ok: true, message: RESET };
  if (lower(line.trim()) === "reset all") return { ...init(), message: RESET_ALL };
  if (lower(line.trim()) === "example") return example();
  if (words.length === 1 && (lower(words[0]) === "help" || words[0] === "?")) return { ...m, ok: true, message: `${MORE} ${HELP}` };
  return apply(m, words);
}
function snapshot(m) {
  const p = PERIODS[m.period][0];
  const pay = m.basis === 1 ? [`salary ${fixed(m.amount)} ${p}`] : m.basis === 2 ? [`wage ${fixed(m.amount)} ${p}`] : m.basis === 3 ? [`hourly ${fixed(m.amount)} ${fixed(m.hours)} ${p}`] : [];
  return [...pay, ...m.rates.map(r => `withhold ${r.name} ${fixed(r.pct)}`)].join("\n");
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
  const entries = text === "" ? [] : text.split("\n");
  let m = init();
  for (const [i, e] of entries.entries()) {
    const allowed = i === 0 ? /^(salary|wage|hourly) /.test(e) : e.startsWith("withhold ");
    const next = update(m, e);
    if (!allowed || !next.ok) return init();
    m = next;
  }
  return entries.length ? m : init();
}
let checks = 0;
let ref = init();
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
// The worked example from the issue.
send("example", "fixture");
assert.deepEqual(app.records().lines.slice(1, 4), [
  "Gross: $3,076.92 a cheque, $80,000.00 a year",
  "combined 22%: $676.92 a cheque, $17,600.00 a year",
  "Net: $2,400.00 a cheque, $62,400.00 a year",
]);
assert.equal(snapshotBody(app.snapshot()), "salary 80000.00 biweekly\nwithhold combined 22.00");
// Random sessions over every command, alias and refusal.
let seed = 2104;
const rand = n => {
  seed = (seed * 1103515245 + 12345) % 2147483648;
  return Math.floor(seed / 65536) % n;
};
const pick = xs => xs[rand(xs.length)];
const money_ = () => pick(["80000", "52000.5", "0", "0.01", "999999.99", "1,000", "$5", "12.345", "1234567", "45000", "3076.92", "1"]);
const period = () => pick(["weekly", "biweekly", "Fortnightly", "semimonthly", "twice-monthly", "monthly", "quarterly", "annually", "yearly", "annual", "daily", ""]);
const pct = () => pick(["22", "7.65%", "0", "100", "4.5", "12.5%", "100.01", "33.33", "1", "x", "50%"]);
const name = () => pick(["federal", "State", "fica", "401k", "a", "medicare-tax", "1fed", "this-name-is-too-long", "combined", "b"]);
for (let round = 0; round < 6; round++) {
  send("reset", `round ${round}`);
  for (let step = 0; step < 200; step++) {
    const r = rand(16);
    const cmd =
      r < 2 ? `salary ${money_()} ${period()}`.trim()
      : r < 3 ? `wage ${money_()} ${period()}`.trim()
      : r < 4 ? `hourly ${pick(["25", "31.5", "0", "999999", "18.75"])} ${pick(["40", "37.5", "168", "168.01", "0", "20.25"])} ${period()}`.trim()
      : r < 5 ? `paid ${period() || "weekly"}`
      : r < 9 ? `withhold ${pct()}`
      : r < 12 ? `withhold ${name()} ${pct()}`
      : r < 13 ? `drop ${name()}`
      : r < 14 ? pick(["clear", "help", "?", "example", "  SALARY 60000 monthly  "])
      : pick(["", "bogus", "salary", "salary 1 2 3", "withhold", "a\nb", "x".repeat(201), "paid"]);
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
for (const bad of ["withhold 22", "help", "salary 1\nsalary 2", "salary 1\nbogus", "salary x"]) {
  app.restore(bad);
  assert.deepEqual(app.records().lines, GAME_LINES, bad);
  checks++;
}
console.log(`Paycheck web WASM matched the reference after ${checks} checks`);
