// Usage: node pkgs/id/apps/serial-baud-timing/test-web.mjs after building the web target.
// Oracle: the figures below are hand calculations over the UART frame length
// recorded in README.md, not numbers read back from the app. The test drives
// the built WASM through the same commands a shell sends and recomputes
// frame time, throughput, transfer time, divider and baud error independently.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/serial-baud-timing-web.wasm", import.meta.url),
);

const MIB = 1048576;

// Independent reference: ten bits for 8N1, twelve for 8E2, and so on.
function timing(baud, data, parity, stop, clock) {
  const bits = 1 + data + (parity === "n" ? 0 : 1) + stop;
  const micros = (bits * 1e8) / baud;
  const throughput = Math.floor(baud / bits);
  const mibSeconds = (MIB * bits * 100) / baud;
  let divider = 0;
  let error = 0;
  if (clock) {
    const step = baud * 16;
    divider = Math.max(1, Math.floor((clock + step / 2) / step));
    const denom = baud * 16 * divider;
    error = ((clock - denom) * 10000) / denom;
    error = error >= 0 ? Math.floor(error + 0.5) : -Math.floor(-error + 0.5);
  }
  return { bits, micros, throughput, mibSeconds, divider, error };
}

const twoDp = (hundredths) => (Math.floor(hundredths + 0.5) / 100).toFixed(2);
const signed = (n) =>
  (n < 0 ? "-" : "+") + (Math.floor(Math.abs(n) + 0.5) / 100).toFixed(2);

const app = await WebWasmApp.instantiate(bytes);
const update = (line) => {
  app.update(1, line);
  return app.records();
};

assert.deepEqual(app.records().lines, [], "a fresh instance has no results");

// The worked example: 9600 8N1 on a 16 MHz clock.
app.update(1, "example");
const example = app.records();
assert.equal(example.ok, true);
assert.deepEqual(
  example.lines,
  [
    "Frame: 10 bits, none parity",
    "Frame time: 1041.67 us",
    "Throughput: 960 bytes/s",
    "1 MiB: 1092.27 s",
    "Divider: 104",
    "Baud error: +0.16%",
  ],
  "the worked example is the hand calculation, not a reading of the app",
);
assert.equal(Math.round(1e6 * 10 / 9600 * 100) / 100, 1041.67);

const cases = [
  ["uart 115200 8 e 2", 115200, 8, "e", 2, 0],
  ["uart 9600 8 n 1 1536000", 9600, 8, "n", 1, 1536000],
  ["uart 9600 8 n 1 1000000", 9600, 8, "n", 1, 1000000],
  ["uart 1 7 o 1", 1, 7, "o", 1, 0],
  ["uart 300 5 n 2", 300, 5, "n", 2, 0],
];
for (const [line, baud, data, parity, stop, clock] of cases) {
  const truth = timing(baud, data, parity, stop, clock);
  const record = update(line);
  assert.equal(record.ok, true, line);
  assert.equal(record.lines[0], `Frame: ${truth.bits} bits, ${parity === "e" ? "even" : parity === "o" ? "odd" : "none"} parity`, line);
  assert.equal(record.lines[1], `Frame time: ${twoDp(truth.micros)} us`, line);
  assert.equal(record.lines[2], `Throughput: ${truth.throughput} bytes/s`, line);
  assert.equal(record.lines[3], `1 MiB: ${twoDp(truth.mibSeconds)} s`, line);
  if (clock) {
    assert.equal(record.lines[4], `Divider: ${truth.divider}`, line);
    assert.equal(record.lines[5], `Baud error: ${signed(truth.error)}%`, line);
  } else {
    assert.equal(record.lines.length, 4, line);
  }
}

// Refusals leave the last good plan untouched.
update("uart 9600 8 n 1 16000000");
const before = app.snapshot();
const refusals = [
  "uart 0 8 n 1",
  "uart 9600 4 n 1",
  "uart 9600 8 x 1",
  "uart 9600 8 n 0",
  "uart 9600 8 n",
  "uart 9600 8 n 1 1000",
  "uart 9600 8 n 1 16000000 2",
  "paint 9600 8 n 1",
];
for (const line of refusals) {
  const refused = update(line);
  assert.equal(refused.ok, false, line);
  assert.deepEqual(refused.lines, [], line);
  assert.equal(snapshotBody(app.snapshot()), snapshotBody(before), `${line} kept the prior plan`);
}

// A snapshot round-trips the plan byte for byte.
update("uart 9600 8 n 1 16000000");
assert.equal(app.records().ok, true);
const saved = app.snapshot();
assert.equal(snapshotBody(saved), "uart 9600 8 n 1 16000000");
const resumed = await WebWasmApp.instantiate(bytes);
resumed.restore(saved);
assert.equal(snapshotBody(resumed.snapshot()), snapshotBody(saved));
assert.deepEqual(resumed.records(), app.records());
assert.equal(resumed.view(), app.view());

// Reset returns a fresh instance.
app.update(1, "reset");
assert.equal(snapshotBody(app.snapshot()), "");
assert.deepEqual(app.records().lines, []);

console.log(
  `Serial Baud Timing web WASM: worked example plus ${cases.length} independent cases matched; ${refusals.length} refusals kept prior state`,
);
