// Run with Node after web/build.sh. Oracle: Math.log2 entropy, an
// independently built word list and average guess times in floating point.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const app = await WebWasmApp.instantiate(await readFile(new URL("./web/password-entropy-web.wasm", import.meta.url)));
const lines = () => app.records().lines;

const consonants = "bdfgklmnprst".split("");
const first = consonants.flatMap(c => ["a", "i", "o"].map(v => c + v));
const second = consonants.flatMap(c => ["e", "u", "a"].map(v => c + v));
const words = new Set();
for (const a of first) for (const b of second) for (const e of "nrstlk") words.add(a + b + e);
assert.equal(words.size, 7776);

// Entropy to the tenth, skipping values within rounding noise of a half.
let checked = 0;
for (const pool of [2, 10, 26, 36, 52, 62, 94, 1000, 7776]) {
  for (const length of [1, 4, 8, 12, 16, 20, 64]) {
    const bits = length * Math.log2(pool);
    const t = bits * 10;
    if (Math.abs(t - Math.floor(t) - 0.5) < 1e-6) continue;
    app.update(1, `random ${pool} ${length}`);
    const tenths = Math.round(t);
    assert.ok(lines()[0].startsWith(`${Math.floor(tenths / 10)}.${tenths % 10} bits of entropy`), `random ${pool} ${length}: ${lines()[0]}`);
    // Average guess time in years at 10^9 guesses a second.
    const years = 2 ** (bits - 1) / 1e9 / 31557600;
    const offline = lines()[3];
    if (years >= 1000) {
      const exponent = Math.floor(Math.log10(years));
      const mantissa = years / 10 ** exponent;
      if (Math.abs(mantissa * 10 - Math.floor(mantissa * 10) - 0.5) > 1e-6 && mantissa < 9.95) {
        assert.ok(offline.endsWith(`about ${mantissa.toFixed(1)} x 10^${exponent} years`), offline);
      }
    }
    checked++;
  }
}

// Worked examples from the issue.
app.update(1, "random 94 12");
assert.equal(lines()[0], "78.7 bits of entropy (strong)");
app.update(1, "phrase 5 42");
assert.equal(lines()[1], "64.6 bits of entropy (strong)");
const phrase = lines()[0].replace("Passphrase: ", "").split(" ");
assert.equal(phrase.length, 5);
for (const w of phrase) assert.ok(words.has(w), w);
const saved = app.snapshot();
assert.equal(saved, "phrase 5 42");
app.update(1, "reset");
app.restore(saved);
assert.equal(lines()[0], "Passphrase: " + phrase.join(" "));

// A checked password is kept only as its shape.
app.update(1, "check Tr0ub4dor&3");
assert.equal(lines()[1], "11 characters from a pool of 94 (lowercase, uppercase, digits, symbols)");
assert.ok(!JSON.stringify(app.records()).includes("Tr0ub"));
assert.equal(app.snapshot(), "shape 11 luds");
const before = app.records();
app.update(1, "random 1 1");
assert.equal(app.records().ok, false);
assert.deepEqual(app.records().lines, before.lines);

// Dice words follow the list order.
app.update(1, "word 11111");
assert.equal(lines()[0], "Dice 11111: baben");
console.log("Verified", checked, "entropy estimates, the word list and the worked examples");
