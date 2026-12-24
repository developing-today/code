// Run with Node after web/build.sh. Exact BigInt arithmetic written here,
// independently of the Roc state module, is the oracle.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

const file = new URL("./web/btu-sizing-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));

function hundredths(v) {
  const whole = v / 100n;
  const cents = v % 100n;
  if (cents === 0n) return String(whole);
  if (cents % 10n === 0n) return `${whole}.${cents / 10n}`;
  return `${whole}.${String(cents).padStart(2, "0")}`;
}
const rates = { good: 80n, standard: 100n, poor: 130n };
const sizes = [
  5000n,
  6000n,
  8000n,
  10000n,
  12000n,
  14000n,
  18000n,
  24000n,
  30000n,
  36000n,
];

app.update(1, "example");
assert.deepEqual(app.records().lines, [
  "Room: 5 x 4 x 2.6 m, 52 m3",
  "Insulation: standard (100 BTU/h per m3 at 20 C)",
  "Design difference: 20 C",
  "Windows: 0 m2, adds 0 BTU/h",
  "Heating load: 5200 BTU/h (1524 W)",
  "Equipment size: 6000 BTU/h",
]);

let seed = 4242;
const rand = (n) => {
  seed = (seed * 1103515245 + 12345) % 2147483648;
  return seed % n;
};

let checked = 0;
for (let round = 0; round < 300; round++) {
  const l = BigInt(50 + rand(4951));
  const w = BigInt(50 + rand(4951));
  const h = BigInt(150 + rand(851));
  const level = ["good", "standard", "poor"][rand(3)];
  const delta = BigInt(1 + rand(60));
  const win = BigInt(rand(10001));
  app.update(1, "reset");
  for (const line of [
    `room ${hundredths(l)} ${hundredths(w)} ${hundredths(h)}`,
    `insulation ${level}`,
    `delta ${delta}`,
    `windows ${hundredths(win)}`,
  ]) {
    app.update(1, line);
    assert.equal(app.records().ok, true, line);
  }
  const room = (l * w * h * rates[level] * delta + 10000000n) / 20000000n;
  const windowPart = (win * 120n * delta + 1000n) / 2000n;
  const total = room + windowPart;
  const size = sizes.find((s) => s >= total);
  const lines = app.records().lines;
  assert.equal(
    lines[0],
    `Room: ${hundredths(l)} x ${hundredths(w)} x ${hundredths(h)} m, ${hundredths((l * w * h + 5000n) / 10000n)} m3`,
  );
  assert.equal(
    lines[3],
    `Windows: ${hundredths(win)} m2, adds ${windowPart} BTU/h`,
  );
  assert.equal(
    lines[4],
    `Heating load: ${total} BTU/h (${(total * 29307107n + 50000000n) / 100000000n} W)`,
  );
  assert.equal(
    lines[5],
    size === undefined
      ? "Equipment size: over 36000 BTU/h, so split the load across units"
      : `Equipment size: ${size} BTU/h`,
  );
  // A refused command leaves every line as it was.
  app.update(1, "delta 61");
  assert.equal(app.records().ok, false);
  assert.deepEqual(app.records().lines, lines);
  // The snapshot restores the same panel.
  const saved = app.snapshot();
  app.update(1, "reset");
  app.restore(saved);
  assert.deepEqual(app.records().lines, lines);
  checked++;
}
console.log(`btu-sizing web: ${checked} random rooms match the BigInt oracle`);
