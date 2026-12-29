// Run with Node after web/build.sh. BigInt arithmetic is an independent
// oracle: periods, pulse widths, timer fits and errors are recomputed here
// from the inputs, not read back from the app.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const file = new URL("./web/pwm-frequency-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));

const round = (a, b) => (a + b / 2n) / b;
// Thousandths to text, trailing zeros dropped.
const milli = (n) => {
  const frac = String(n % 1000n).padStart(3, "0").replace(/0+$/, "");
  return String(n / 1000n) + (frac ? "." + frac : "");
};
// A base-unit value in the largest unit it reaches, to three decimals.
const shown = (value, units) => {
  const reached = units.filter(([, scale]) => value >= scale);
  const [name, scale] = reached.length ? reached[reached.length - 1] : units[units.length - 1];
  const count = scale >= 1000n ? round(value, scale / 1000n) : (value * 1000n) / scale;
  return milli(count) + " " + name;
};
const freq = (mhz) => shown(mhz, [["mHz", 1n], ["Hz", 1000n], ["kHz", 1000000n], ["MHz", 1000000000n]]);
const time = (ps) => shown(ps, [["ps", 1n], ["ns", 1000n], ["us", 1000000n], ["ms", 1000000000n], ["s", 1000000000000n]]);
const duty = (bp) => milli(bp * 10n) + "%";
const volt = (mv) => milli(mv) + " V";

app.update(1, "example");
assert.deepEqual(app.records().lines, ["Period 500 us at 2 kHz", "High 125 us, low 375 us (25% duty)", "Average 1 V from 4 V", "Buttons: [play] [example] [help] [reset]"]);

let tested = 0;
// pwm: frequency in hertz, duty in hundredths of a percent, supply in mV.
for (const hz of [1n, 50n, 440n, 1000n, 20000n, 16000000n]) {
  for (const bp of [1n, 750n, 2500n, 3333n, 10000n]) {
    for (const mv of [0n, 3300n, 5000n]) {
      const f = hz * 1000n;
      const words = ["pwm", String(hz), milli(bp * 10n)];
      if (mv) words.push(milli(mv));
      const command = words.join(" ");
      app.update(1, command);
      const period = round(10n ** 15n, f);
      const high = round(period * bp, 10000n);
      const want = [
        "Period " + time(period) + " at " + freq(f),
        "High " + time(high) + ", low " + time(period - high) + " (" + duty(bp) + " duty)",
      ];
      if (mv) want.push("Average " + volt(round(mv * bp, 10000n)) + " from " + volt(mv));
      want.push("Buttons: [play] [example] [help] [reset]");
      assert.deepEqual(app.records().lines, want, command);
      const saved = app.snapshot();
      app.update(1, "reset");
      app.restore(saved);
      assert.deepEqual(app.records().lines, want, command + " restored");
      tested++;
    }
  }
}

// timer: try every prescaler and keep the closest, the smaller on a tie.
for (const clock of [1000000n, 8000000n, 16000000n]) {
  for (const target of [50n, 490n, 1000n, 3000n, 25000n]) {
    for (const bits of [8n, 10n, 16n]) {
      const c = clock * 1000n, t = target * 1000n;
      let best = null;
      for (const p of [1n, 8n, 64n, 256n, 1024n]) {
        const counts = round(c, p * t);
        if (counts < 2n || counts > 2n ** bits) continue;
        const actual = round(c, p * counts);
        const diff = actual > t ? actual - t : t - actual;
        const ppm = round(diff * 1000000n, t);
        if (!best || ppm < best.ppm) best = { p, counts, actual, ppm };
      }
      const command = `timer ${clock} ${target} ${bits}`;
      app.update(1, "reset");
      app.update(1, command);
      if (!best) {
        assert.deepEqual(app.records().lines, ["Buttons: [play] [example] [help] [reset]"], command);
        continue;
      }
      const compare = round(best.counts * 5000n, 10000n);
      const got = round(compare * 10000n, best.counts);
      const error = best.ppm === 0n ? "exactly the target" : "off by " + milli(round(best.ppm, 10n)) + "% (" + best.ppm + " ppm)";
      assert.deepEqual(app.records().lines, [
        `Prescaler ${best.p}, TOP ${best.counts - 1n} (${best.counts} counts per period)`,
        "Actual " + freq(best.actual) + ", " + error,
        `Compare ${compare} gives ${duty(got)} duty` + (got === 5000n ? "" : " (asked 50%)"),
        `Duty resolution: ${best.counts} steps`,
        "Buttons: [play] [example] [help] [reset]",
      ], command);
      tested++;
    }
  }
}
console.log("Verified", tested, "calculations and restores");
