// Run with Node after web/build.sh. Exact BigInt arithmetic written here,
// independently of the Roc state module, is the oracle.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

const file = new URL("./web/metronome-tap-tempo-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));

// Hundredths with the fraction's trailing zeros dropped.
function hundredths(v) {
  const whole = v / 100n;
  const cents = v % 100n;
  if (cents === 0n) return String(whole);
  if (cents % 10n === 0n) return `${whole}.${cents / 10n}`;
  return `${whole}.${String(cents).padStart(2, "0")}`;
}
// Beat k starts at k * 60000 / bpm ms, rounded half up to 0.01 ms.
const start = (bpm, k) => (2n * k * 600000000n + bpm) / (2n * bpm);
const tapBpm = (run) => {
  const n = BigInt(run.length - 1);
  const span = BigInt(run[run.length - 1] - run[0]);
  return (6000000n * n + span / 2n) / span;
};

app.update(1, "example");
assert.deepEqual(app.records().lines, [
  "Tempo: 120 BPM",
  "Time signature: 4/4",
  "Beat: 500 ms, bar: 2000 ms",
  "Accents: > . . .",
  "Taps: 4, average interval 500 ms",
  "GOAL: type challenge at 40 to 240 BPM, tap on the beat to clear rounds, and next raises the tempo and difficulty; clearing 240 BPM wins",
  "DANGER: a judged miss or forfeiting a bad run costs a life and zero lives is game over; a hint is a 15-point debt that survives quit, reset and loss until a round banks",
  "SCORE: points 0, lives 3, level 1, grade pending",
  "Bar 1 beat 1 at 0 ms (accent)",
  "Bar 1 beat 2 at 500 ms",
  "Bar 1 beat 3 at 1000 ms",
  "Bar 1 beat 4 at 1500 ms",
  "Buttons: [challenge] [help]",
]);

// Challenge: perfect taps grade S and unlock next; next raises the target.
app.update(1, "reset");
app.update(1, "challenge 120");
app.update(1, "taps 0 500 1000 1500 2000");
assert.ok(
  app.records().lines.includes(
    "SCORE: accuracy 100%, streak 4, grade S, next unlocked, points 120, lives 3, level 1",
  ),
);
app.update(1, "next");
assert.equal(app.records().lines[0], "Tempo: 132 BPM");
assert.ok(
  app.records().lines.some(
    (line) => line.startsWith("GOAL:") && line.includes("clear 132 BPM"),
  ),
);
assert.ok(
  app.records().lines.some((line) => line.startsWith("DANGER:")),
);
assert.ok(app.records().lines.includes("Buttons: [hint] [help]"));

let checked = 0;
let seed = 12345;
const rand = (n) => {
  seed = (seed * 1103515245 + 12345) % 2147483648;
  return seed % n;
};

// Tap runs: the panel's tempo and average must match the oracle, and a
// refused tap must leave the run as it was.
for (let round = 0; round < 200; round++) {
  app.update(1, "reset");
  app.update(1, "bpm 120");
  let run = [];
  let bpm = 12000n;
  let t = rand(5000);
  for (let i = 0; i < 14; i++) {
    const gap = 150 + rand(3200);
    t += gap;
    app.update(1, `tap ${t}`);
    if (run.length > 0 && gap < 200) {
      assert.equal(
        app.records().message,
        "ERROR: Taps closer than 200 ms are faster than 300 BPM.",
      );
      t -= gap;
      continue;
    }
    if (run.length === 0 || gap > 3000) run = [t];
    else run = [...run, t].slice(-9);
    if (run.length >= 2) bpm = tapBpm(run);
    const lines = app.records().lines;
    assert.equal(
      lines[0],
      `Tempo: ${hundredths(bpm)} BPM`,
      JSON.stringify(run),
    );
    if (run.length >= 2) {
      const gaps = BigInt(run.length - 1);
      const avg =
        (BigInt(run[run.length - 1] - run[0]) * 100n + gaps / 2n) / gaps;
      assert.equal(
        lines[4],
        `Taps: ${run.length}, average interval ${hundredths(avg)} ms`,
      );
    }
    checked++;
  }
}

// Beat lists for every signature and a sweep of tempi.
for (const sig of ["4/4", "3/4", "6/8", "5/4", "7/8", "2/2", "12/16"]) {
  const beats = BigInt(sig.split("/")[0]);
  for (let i = 0; i < 30; i++) {
    const bpm = BigInt(2000 + rand(28001));
    app.update(1, "reset");
    app.update(1, `sig ${sig}`);
    app.update(1, `bpm ${hundredths(bpm)}`);
    app.update(1, "accent 1 2");
    app.update(1, "beats 20");
    const lines = app.records().lines;
    assert.equal(
      lines[2],
      `Beat: ${hundredths(start(bpm, 1n))} ms, bar: ${hundredths(start(bpm, beats))} ms`,
    );
    for (let k = 0n; k < 20n; k++) {
      const n = (k % beats) + 1n;
      const mark = n <= 2n ? " (accent)" : "";
      assert.equal(
        lines[7 + Number(k)],
        `Bar ${k / beats + 1n} beat ${n} at ${hundredths(start(bpm, k))} ms${mark}`,
      );
    }
    const snap = app.snapshot();
    app.update(1, "reset");
    app.restore(snap);
    assert.deepEqual(app.records().lines, lines, snap);
    checked++;
  }
}

// Typed errors keep the previous result. Reset keeps the chosen setup,
// so the signature goes back to 4/4 first and "accent 9" is out of range.
app.update(1, "reset");
app.update(1, "sig 4/4");
app.update(1, "bpm 90");
const before = app.records().lines;
for (const bad of [
  "bpm 0",
  "bpm 301",
  "sig 4/3",
  "accent 9",
  "beats 99",
  "tap x",
  "frobnicate",
]) {
  app.update(1, bad);
  assert.equal(app.records().ok, false, bad);
  app.update(1, "bpm 90");
  assert.deepEqual(app.records().lines, before, bad);
}
// Hint outside a challenge is refused; reset keeps the chosen setup.
app.update(1, "reset");
app.update(1, "sig 3/4");
app.update(1, "bpm 90");
app.update(1, "reset");
assert.equal(app.records().lines[0], "Tempo: 90 BPM");
assert.equal(app.records().lines[1], "Time signature: 3/4");
app.update(1, "hint");
assert.equal(app.records().ok, false);
assert.ok(app.records().message.includes("only for a challenge"));
console.log("Verified", checked, "tap and beat panels");
