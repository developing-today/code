// Run with Node after web/build.sh. BigInt arithmetic is an independent oracle.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];
const file = new URL("./web/concrete-gravel-calc-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
const round = (num, den) => (2n * num + den) / (2n * den);
const decimal = (n, places) => {
  const unit = 10n ** places;
  const frac = String(n % unit).padStart(Number(places), "0").replace(/0+$/, "");
  return String(n / unit) + (frac ? "." + frac : "");
};
const cubic = mm3 => {
  const litres = round(mm3, 1000000n);
  return `${decimal(litres, 3n)} m³ (${litres} L)`;
};
function concrete(heading, mm3, perBag) {
  let bags = "Add the litres one bag makes, from its label, for a bag count";
  if (perBag > 0n) {
    const size = perBag * 100000n;
    const needed = (mm3 + size - 1n) / size;
    bags = `${needed} ${needed === 1n ? "bag" : "bags"} at ${decimal(perBag, 1n)} L each, rounded up`;
  }
  return [heading, `Concrete ${cubic(mm3)}`, bags];
}
let tested = 0;
function check(command, expected) {
  app.update(1, command);
  const result = app.records();
  assert.equal(result.ok, true, command);
  assert.deepEqual(result.lines, expected, command);
  assert.equal(snapshotBody(app.snapshot()), command);
  app.update(1, "reset");
  app.restore(command);
  assert.deepEqual(app.records().lines, expected, command);
  tested++;
}
// Hand-checked golden fixture from the issue: 4 x 3 x 0.1 = 1.2 cubic metres, 60 bags of 20 L.
check("slab 4 3 100 20", ["Slab 4 m x 3 m x 100 mm", "Concrete 1.2 m³ (1200 L)", "60 bags at 20 L each, rounded up"]);
// Lengths in millimetres, bag yields in tenths of a litre.
const lengths = [1n, 1250n, 4000n, 12345n, 999999n];
const yields = [0n, 1n, 105n, 200n, 10000n];
for (const length of lengths) {
  for (const width of [1n, 3000n, 999999n]) {
    for (const depth of [1n, 75n, 100n, 3000n]) {
      for (const perBag of yields) {
        const tail = perBag > 0n ? " " + decimal(perBag, 1n) : "";
        check(`slab ${decimal(length, 3n)} ${decimal(width, 3n)} ${depth}${tail}`,
          concrete(`Slab ${decimal(length, 3n)} m x ${decimal(width, 3n)} m x ${depth} mm`, length * width * depth, perBag));
      }
    }
  }
  for (const width of [1n, 400n, 3000n]) {
    check(`footing ${decimal(length, 3n)} ${width} 300 20`,
      concrete(`Footing ${decimal(length, 3n)} m long, ${width} mm wide, 300 mm deep`, length * width * 300n, 200n));
  }
}
// Pi to six decimals, as the app documents.
for (const across of [1n, 100n, 300n, 1000n]) {
  for (const depth of [1n, 600n, 3000n]) {
    for (const holes of [1n, 6n, 500n]) {
      const mm3 = round(3141593n * across * across * depth * holes, 4000000n);
      const heading = `${holes} ${holes === 1n ? "post hole" : "post holes"} ${across} mm across, ${depth} mm deep`;
      check(`post ${across} ${depth} ${holes} 10`, concrete(heading, mm3, 100n));
    }
  }
}
// Areas in hundredths of a square metre.
for (const area of [1n, 2000n, 1250n, 10000000n]) {
  for (const depth of [1n, 50n, 75n, 3000n]) {
    for (const density of [500n, 1600n, 1750n, 5000n]) {
      const mm3 = area * 10000n * depth;
      check(`gravel ${decimal(area, 2n)} ${depth} ${density}`, [
        `Gravel over ${decimal(area, 2n)} m² at ${depth} mm deep`,
        `Volume ${cubic(mm3)}`,
        `Weight about ${decimal(round(mm3 * density, 10000000000n), 2n)} t at ${density} kg/m³`,
      ]);
    }
  }
}
for (const bad of ["slab 0 3 100", "slab 4 3 3001", "slab 4 3 100 0", "post 1001 600 6", "post 300 600 501", "gravel 20 75 499", "mix 4 3 100"]) {
  app.update(1, "example");
  app.update(1, bad);
  const result = app.records();
  assert.equal(result.ok, false, bad);
  assert.deepEqual(result.lines, ["Slab 5 m x 2 m x 100 mm", "Concrete 1 m³ (1000 L)", "50 bags at 20 L each, rounded up"], bad);
}
// Campaign: win, bank once into the different harder set, championship
// cannot be farmed with next, junk is an ERROR with zero line change,
// and nine misses lose with grade F.
app.update(1, "reset");
app.update(1, "play");
let lines = app.records().lines;
assert.ok(lines.some(l => l.startsWith("GOAL:")), lines);
assert.ok(lines.includes("SCORE: 0"), lines);
assert.ok(lines.some(l => l.startsWith("GRADE:")), lines);
assert.ok(lines.includes("Buttons: + | - | answer | hint | score | help | quit"), lines);
app.update(1, "answr 60");
assert.equal(app.records().ok, false);
assert.deepEqual(app.records().lines, lines);
for (const answer of ["60", "100", "72", "26", "23", "160", "57", "220"]) app.update(1, answer);
lines = app.records().lines;
assert.ok(lines.some(l => l.includes("YOU WIN")), lines);
assert.ok(lines.includes("SCORE: 1980") && lines.includes("GRADE: S"), lines);
assert.ok(lines.includes("Buttons: next | play | score | help | quit"), lines);
app.update(1, "slab 5 2 100 20");
assert.equal(app.records().ok, false, "calculator locked after a win");
assert.deepEqual(app.records().lines, lines);
app.update(1, "next");
lines = app.records().lines;
assert.ok(lines.some(l => l.includes("Harder set")), lines);
assert.ok(lines.some(l => l.includes("slab 5 x 3 m")), lines);
for (const answer of ["75", "120", "90", "34", "33", "192", "68", "237"]) app.update(1, answer);
lines = app.records().lines;
assert.ok(lines.some(l => l.includes("Champion")), lines);
assert.ok(lines.includes("SCORE: 4120") && lines.includes("GRADE: S"), lines);
assert.ok(lines.includes("Buttons: play | score | help | quit"), lines);
app.update(1, "next");
assert.equal(app.records().ok, false, "next cannot farm the championship");
assert.deepEqual(app.records().lines, lines);
app.update(1, "play");
assert.ok(app.records().lines.some(l => l.includes("slab 4 x 3 m")));
app.update(1, "quit");
assert.deepEqual(app.records().lines, []);
app.update(1, "play");
for (let i = 0; i < 9; i++) app.update(1, "answer 1");
lines = app.records().lines;
assert.ok(lines.some(l => l.includes("GAME OVER")), lines);
assert.ok(lines.includes("GRADE: F"), lines);
app.update(1, "next");
assert.ok(app.records().lines.some(l => l.startsWith("Job 1/8")));
app.update(1, "quit");
assert.deepEqual(app.records().lines, []);
console.log("Verified", tested, "estimates and restores, plus campaign win/bank/champion/lose");
