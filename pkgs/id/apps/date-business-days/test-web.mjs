// Run with Node after web/build.sh. JavaScript's Date is an independent oracle.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
const file = new URL("./web/date-business-days-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
// The button row the app adds (Buttons: [example] [challenge] ...) is not part of a result.
const resultLines = () =>
  app.records().lines.filter((line) => !/^Buttons: (\[[^\]]+\] ?)+$/.test(line));
const DAY = 86400000;
const names = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const text = ms => new Date(ms).toISOString().slice(0, 10);
const dated = ms => text(ms) + " " + names[new Date(ms).getUTCDay()];
const weekday = ms => { const w = new Date(ms).getUTCDay(); return w !== 0 && w !== 6; };
function business(lo, hi, holidays) {
  let n = 0;
  for (let t = lo; t < hi; t += DAY) if (weekday(t) && !holidays.has(t)) n++;
  return n;
}
function step(start, n, back, holidays) {
  let t = start;
  while (n > 0) { t += back ? -DAY : DAY; if (weekday(t) && !holidays.has(t)) n--; }
  return t;
}
app.update(1, "example");
assert.deepEqual(resultLines(), ["From: 2026-12-01 Tue", "To: 2026-12-15 Tue", "Days: 14", "Business days: 10"]);
app.update(1, "add 2026-12-11 5 business");
assert.equal(resultLines()[2], "Result: 2026-12-18 Fri");
const base = Date.UTC(2020, 0, 1);
const pick = i => base + ((i * 2654435761) % 10957) * DAY;
let tested = 0;
for (const holidayCount of [0, 3, 12]) {
  app.update(1, "reset");
  const holidays = new Set();
  for (let h = 0; h < holidayCount; h++) {
    const t = pick(h * 7919 + 13);
    if (holidays.has(t)) continue;
    holidays.add(t);
    app.update(1, "holiday " + text(t));
  }
  for (let i = 0; i < 300; i++) {
    const a = pick(i), b = pick(i * 31 + 7);
    app.update(1, `between ${text(a)} ${text(b)}`);
    let lines = resultLines();
    const [lo, hi] = a <= b ? [a, b] : [b, a];
    const sign = a > b ? "-" : "";
    assert.equal(lines[0], "From: " + dated(a));
    assert.equal(lines[2], "Days: " + (hi === lo ? "0" : sign + (hi - lo) / DAY), `${text(a)} ${text(b)}`);
    const count = business(lo, hi, holidays);
    assert.equal(lines[3], "Business days: " + (count === 0 ? "0" : sign + count), `${text(a)} ${text(b)}`);
    const n = i % 40, back = i % 2 === 1;
    app.update(1, `${back ? "subtract" : "add"} ${text(a)} ${n} business`);
    lines = resultLines();
    assert.equal(lines[2], "Result: " + dated(step(a, n, back, holidays)), `${text(a)} ${n} ${back}`);
    const snap = app.snapshot();
    app.update(1, "reset");
    app.restore(snap);
    assert.deepEqual(resultLines(), lines, snap);
    tested++;
  }
}
console.log("Verified", tested, "spans, moves and restores");
