// Run with Node after web/build.sh. Exact BigInt fractions are an independent oracle.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

// Game-mode guidance (GOAL, Challenge and button lines) sits beside the
// tool's own answer lines; these checks are about the answer.
const isAnswer = (line) => !/^(GOAL|Challenge|Buttons):/.test(line) && !/^(\[[^\]]+\]\s*)+$/.test(line);
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];
const file = new URL("./web/mortgage-refinance-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
// The level payment in cents, rounded half up from the exact fraction
// P r A^n / (A^n - B^n), with the rate in thousandths of a percent.
function payment(cents, rate, months) {
  if (rate === 0n) return (2n * cents + months) / (2n * months);
  const a = (1200000n + rate) ** months, b = 1200000n ** months;
  const num = cents * rate * a, den = 1200000n * (a - b);
  return (2n * num + den) / (2n * den);
}
const grouped = n => String(n).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
const dollars = c => "$" + grouped(c / 100n) + "." + String(c % 100n).padStart(2, "0");
const percent = r => String(r / 1000n) + (r % 1000n ? "." + String(r % 1000n).padStart(3, "0").replace(/0+$/, "") : "") + "%";
const years = m => (m === 12n ? "1 year" : `${m / 12n} years`);
function compare(balance, oldRate, newRate, costs, oldMonths, newMonths) {
  const oldPay = payment(balance, oldRate, oldMonths), newPay = payment(balance, newRate, newMonths);
  const change = newPay < oldPay ? `Saves ${dollars(oldPay - newPay)} a month`
    : newPay > oldPay ? `Costs ${dollars(newPay - oldPay)} more a month` : "The monthly payment stays the same";
  let even;
  if (costs === 0n) even = "With no closing costs there is nothing to win back";
  else if (newPay >= oldPay) even = `The monthly payment never wins back the ${dollars(costs)} of costs`;
  else {
    const month = (costs + (oldPay - newPay) - 1n) / (oldPay - newPay);
    even = month > newMonths
      ? `The savings would need ${month} months to cover the ${dollars(costs)} of costs, longer than the new loan`
      : `Breaks even in month ${month}, when the savings first cover the ${dollars(costs)} of costs`;
  }
  return [
    `Now: ${dollars(oldPay)} a month at ${percent(oldRate)} for ${years(oldMonths)}`,
    `After: ${dollars(newPay)} a month at ${percent(newRate)} over ${years(newMonths)}`,
    change,
    even,
    `All payments: ${dollars(oldPay * oldMonths)} now, ${dollars(newPay * newMonths + costs)} after, costs included`,
  ];
}
const plain = (n, places) => {
  const unit = 10n ** places;
  const frac = String(n % unit).padStart(Number(places), "0").replace(/0+$/, "");
  return String(n / unit) + (frac ? "." + frac : "");
};
let tested = 0;
function check(command, expected) {
  app.update(1, command);
  const result = app.records();
  assert.equal(result.ok, true, command);
  assert.deepEqual(result.lines.filter(isAnswer), expected, command);
  // The snapshot is a v2 tape of commands; the latest one is this check's.
  assert.ok(snapshotBody(app.snapshot()).endsWith(command), `${command}: ${app.snapshot()}`);
  app.update(1, "reset");
  app.restore(command);
  assert.deepEqual(app.records().lines.filter(isAnswer), expected, command);
  tested++;
}
// Hand-checked golden fixture from the issue.
check("refi 300000 7 6 6000", [
  "Now: $1,995.91 a month at 7% for 30 years",
  "After: $1,798.65 a month at 6% over 30 years",
  "Saves $197.26 a month",
  "Breaks even in month 31, when the savings first cover the $6,000.00 of costs",
  "All payments: $718,527.60 now, $653,514.00 after, costs included",
]);
const balances = [100n, 12345678n, 30000000n, 45000000n, 1000000000n];
const rates = [0n, 1n, 2500n, 5990n, 6000n, 6875n, 7000n, 25000n];
for (const balance of balances) {
  for (const oldRate of rates) {
    for (const newRate of [0n, 6000n, 6125n, 25000n]) {
      for (const [left, term] of [[1n, 1n], [25n, 30n], [30n, 30n], [50n, 15n]]) {
        const costs = 600000n;
        const command = `refi ${plain(balance, 2n)} ${plain(oldRate, 3n)} ${plain(newRate, 3n)} ${plain(costs, 2n)} ${left} ${term}`;
        check(command, compare(balance, oldRate, newRate, costs, left * 12n, term * 12n));
      }
    }
  }
}
for (const bad of ["refi 0.99 7 6 6000", "refi 300000 25.001 6 6000", "refi 300000 7 6 6000 51", "refi 300000 7 6", "loan 300000 7"]) {
  app.update(1, "example");
  app.update(1, bad);
  const result = app.records();
  assert.equal(result.ok, false, bad);
  assert.equal(result.lines.filter(isAnswer)[2], "Saves $197.26 a month", bad);
}
// Challenge mode: state-aware verbatim buttons, button-only win/lose,
// invalid input consumes nothing, hint cap, calculator oracle paused.
function play(command) { app.update(1, command); return app.records(); }
app.restore("");
let r = play("challenge");
assert.equal(r.ok, true);
assert.ok(r.lines.some(l => l.startsWith("GOAL: save at least")), r.lines.join("\n"));
assert.ok(r.lines.includes("Buttons: [pick 1] [pick 2] [pick 3] [keep] [hint] [reset] [challenge] [quit] [help]"), r.lines.join("\n"));
r = play("bogus");
assert.equal(r.ok, false);
assert.ok(r.message.includes("Not applied - no move, points, hint or undo used"), r.message);
assert.ok(r.lines.some(l => l.includes("Score 100")), r.lines.join("\n"));
r = play("example");
assert.equal(r.ok, false, "calculator oracle paused mid-level");
r = play("hint");
assert.equal(r.ok, true);
assert.ok(!r.lines.some(l => l.includes("[hint]")), "hint button withdrawn at cap");
r = play("hint");
assert.equal(r.ok, false);
assert.ok(r.message.includes("Hint cap reached"), r.message);
r = play("[PICK 1]");
assert.equal(r.ok, true);
assert.ok(r.lines.some(l => l.includes("WINNER! Level 1 cleared.")), r.lines.join("\n"));
assert.ok(r.lines.includes("Buttons: [next] [challenge] [undo] [reset] [example] [quit] [help]"), r.lines.join("\n"));
assert.equal(snapshotBody(app.snapshot()), "v2;challenge;hint;pick 1");
r = play("next");
assert.ok(r.lines.some(l => l.includes("Level 2/10")), r.lines.join("\n"));
// Button-only loss on a fresh run, then legacy + forged snapshots.
app.restore("");
play("challenge"); play("pick 2"); play("pick 3");
r = play("keep");
assert.ok(r.lines.some(l => l.includes("GAME OVER on level 1.")), r.lines.join("\n"));
assert.ok(r.lines.some(l => l.includes("Grade F")), r.lines.join("\n"));
assert.ok(r.lines.includes("Buttons: [next] [challenge] [undo] [reset] [quit] [help]"), r.lines.join("\n"));
r = play("example");
assert.equal(r.ok, false, "calculator oracle paused after a loss");
// Info debt survives quit/challenge: abandoning level 1 costs 15.
app.restore("");
play("challenge"); play("quit");
r = play("challenge");
assert.ok(r.lines.some(l => l.includes("Score 85")), r.lines.join("\n"));
assert.ok(r.lines.some(l => l.includes("Info debt 15")), r.lines.join("\n"));
app.restore("refi 300000 7 6 6000");
assert.equal(app.records().lines[2], "Saves $197.26 a month");
app.restore("v2;CHALLENGE;PICK 1");
assert.equal(app.records().ok, false, "forged non-canonical snapshot rejected");
console.log("Verified", tested, "comparisons and restores, plus challenge mode");
