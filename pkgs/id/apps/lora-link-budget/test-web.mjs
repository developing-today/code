// Run with Node after web/build.sh. Oracle: the free-space path-loss
// formula, ranges and Fresnel radii in floating point, skipping values
// within rounding noise of a displayed half tenth.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const app = await WebWasmApp.instantiate(
  await readFile(new URL("./web/lora-link-budget-web.wasm", import.meta.url)),
);
// Calculator rows only: the idle/finished view also carries GOAL and
// declared Buttons rows, asserted separately below.
const lines = () =>
  app.records().lines.filter(
    (line) => !line.startsWith("GOAL") && !line.startsWith("Buttons:"),
  );

let state = 88172645463325252n;
const rand = (n) => {
  state ^= (state << 13n) & 0xffffffffffffffffn;
  state ^= state >> 7n;
  state ^= (state << 17n) & 0xffffffffffffffffn;
  return Number(state % BigInt(n));
};
const tenth = (v) => {
  const t = Math.round(Math.abs(v) * 10);
  return `${v < 0 && t > 0 ? "-" : ""}${Math.floor(t / 10).toLocaleString("en-US")}.${t % 10}`;
};
const nearHalf = (v) =>
  Math.abs(Math.abs(v) * 10 - Math.floor(Math.abs(v) * 10) - 0.5) < 1e-3;
const fspl = (km, mhz) => 20 * Math.log10(km) + 20 * Math.log10(mhz) + 32.4478;

// The worked example from #26020.
app.update(1, "example");
assert.ok(
  app
    .records()
    .lines.includes("Buttons: [Play] [Example] [Clear] [Help] [Reset]"),
);
assert.deepEqual(lines(), [
  "Link budget: 155.0 dB at 915 MHz",
  "Free-space range: 1,466.2 km",
  "At 10 km: path loss 111.7 dB",
  "Received: -93.7 dBm, 43.3 dB above sensitivity",
  "The link closes with 43.3 dB to spare",
  "Fresnel zone at mid-path: 28.6 m radius, keep 17.2 m (60%) clear",
]);

let checked = 0;
const bands = [433.175, 868.1, 915, 923.2, 2400, 5800];
for (let i = 0; i < 150; i++) {
  const tx = rand(301) / 10 - 10;
  const g1 = rand(121) / 10 - 2;
  const g2 = rand(121) / 10 - 2;
  const sens = -(rand(600) / 10 + 90);
  const mhz = bands[rand(bands.length)];
  const loss = rand(60) / 10;
  const fade = rand(200) / 10;
  const km = (1 + rand(50000)) / 1000;
  app.update(
    1,
    `link ${tx.toFixed(1)} ${g1.toFixed(1)} ${g2.toFixed(1)} ${sens.toFixed(1)} ${mhz}`,
  );
  app.update(1, `loss ${loss.toFixed(1)}`);
  app.update(1, `fade ${fade.toFixed(1)}`);
  app.update(1, `distance ${km}`);
  const out = lines();
  const budget = tx + g1 + g2 - sens;
  assert.equal(
    out[0],
    `Link budget: ${tenth(budget)} dB at ${mhz.toLocaleString("en-US", { maximumFractionDigits: 3 })} MHz`,
  );
  const offset = loss + fade === 0 ? 0 : 1;
  const usable = budget - loss - fade;
  const range = 10 ** ((usable - 20 * Math.log10(mhz) - 32.4478) / 20) * 1000;
  const shown = out[1 + offset].replace("Free-space range: ", "");
  // The app works in ten-thousandths of a dB, so a distance is good to
  // about 12 parts per million (ln 10 / 20 x 1e-4 dB): within the shown
  // tenth for short links, and a tenth or two off at thousands of km.
  if (range >= 1000 && range < 1e8) {
    assert.match(shown, /^\d{1,3}(,\d{3})*\.\d km$/);
    const shownKm = Number(shown.replace(/,/g, "").replace(" km", ""));
    const want = range / 1000;
    assert.ok(
      Math.abs(shownKm - want) <= 0.05 + want * 1.2e-5,
      `range ${shown} vs ${want.toFixed(4)} km`,
    );
  }
  const pl = fspl(km, mhz);
  if (!nearHalf(pl))
    assert.equal(out[2 + offset], `At ${km} km: path loss ${tenth(pl)} dB`);
  const rx = tx + g1 + g2 - loss - pl;
  if (!nearHalf(rx) && !nearHalf(rx - sens)) {
    assert.equal(
      out[3 + offset],
      `Received: ${tenth(rx)} dBm, ${tenth(rx - sens)} dB above sensitivity`,
    );
  }
  const spare = rx - sens - fade;
  if (!nearHalf(spare) && Math.abs(spare) > 0.05) {
    assert.equal(
      out[4 + offset],
      spare >= 0
        ? `The link closes with ${tenth(spare)} dB to spare`
        : `The link falls ${tenth(-spare)} dB short`,
    );
  }
  const radius = 0.5 * Math.sqrt((299792458 / (mhz * 1e6)) * km * 1000);
  if (!nearHalf(radius) && !nearHalf(radius * 0.6)) {
    assert.equal(
      out[5 + offset],
      `Fresnel zone at mid-path: ${tenth(radius)} m radius, keep ${tenth(radius * 0.6)} m (60%) clear`,
    );
  }
  // Every session reads back from its snapshot.
  const saved = app.snapshot();
  app.update(1, "reset");
  app.restore(saved);
  assert.deepEqual(lines(), out);
  checked++;
}

// Rejected input keeps the last result.
const before = lines();
for (const bad of [
  "link 14 2 2 -137",
  "link 41 2 2 -137 915",
  "distance 0",
  "loss 51",
  "fade 1.25",
  "range 10",
]) {
  app.update(1, bad);
  assert.equal(app.records().ok, false, bad);
  assert.deepEqual(lines(), before);
}
console.log(
  `LoRa Link Budget web WASM matched ${checked} random links against the free-space formula`,
);
