// Run with Node after web/build.sh. BigInt fractions are an independent oracle.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];
const file = new URL("./web/gear-pulley-ratio-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
// The challenge HUD and button rows the app adds are not part of a result.
const resultLines = () =>
  app.records().lines.filter((line) => !/^(Challenge Score:|GOAL:|Buttons:)/.test(line));
const scaled = (n, places) => {
  const unit = 10n ** places;
  const frac = String(n % unit).padStart(Number(places), "0").replace(/0+$/, "");
  return String(n / unit) + (frac ? "." + frac : "");
};
const two = n => String(n / 100n) + "." + String(n % 100n).padStart(2, "0");
const round = (num, den) => (2n * num + den) / (2n * den);
// Pi to ten digits, as the app documents.
const PI = 3141592654n, PI_DEN = 1000000000n;
function drive(a, b, rpm) {
  const ratio = b > a ? "Ratio " + two(round(b * 100n, a)) + ":1 reduction"
    : b < a ? "Ratio 1:" + two(round(a * 100n, b)) + " overdrive" : "Ratio 1.00:1, direct drive";
  return [ratio, "Output " + scaled(round(rpm * a, b), 2n) + " RPM from " + scaled(rpm, 2n) + " RPM",
    "Torque about " + two(round(b * 100n, a)) + " times the input, before losses"];
}
// 2C + pi (D1 + D2) / 2 + (D2 - D1)^2 / 4C over one common denominator.
function belt(d1, d2, c) {
  const den = 2n * PI_DEN * 4n * c;
  const num = 2n * c * den + PI * (d1 + d2) * 4n * c + (d2 - d1) ** 2n * 2n * PI_DEN;
  return round(num, den);
}
let tested = 0;
function check(command, expected) {
  app.update(1, command);
  const lines = resultLines();
  assert.deepEqual(lines, expected, command);
  assert.equal(snapshotBody(app.snapshot()), command);
  app.update(1, "reset");
  app.restore(command);
  assert.deepEqual(resultLines(), lines, command);
  tested++;
}
check("gear 12 36 900", ["Ratio 3.00:1 reduction", "Output 300 RPM from 900 RPM", "Torque about 3.00 times the input, before losses"]);
check("pulley 100 300 1500 500", [...drive(1000n, 3000n, 150000n), "Belt length about 1648.3 mm"]);
for (const a of [1n, 7n, 12n, 36n, 10000n]) {
  for (const b of [1n, 12n, 22n, 36n, 10000n]) {
    for (const rpm of [1n, 90000n, 175050n, 99999999n]) {
      check(["gear", a, b, scaled(rpm, 2n)].join(" "), drive(a, b, rpm));
    }
  }
}
// Diameters and centres in tenths of a millimetre.
for (const d1 of [1n, 635n, 1000n, 99999n]) {
  for (const d2 of [1n, 1000n, 3000n, 99999n]) {
    for (const c of [1n, 2001n, 5000n, 99999n]) {
      const cmd = ["pulley", scaled(d1, 1n), scaled(d2, 1n), "1450", scaled(c, 1n)].join(" ");
      if (2n * c <= d1 + d2) {
        app.update(1, cmd);
        assert.equal(app.records().ok, false, cmd);
        continue;
      }
      check(cmd, [...drive(d1, d2, 145000n), "Belt length about " + scaled(belt(d1, d2, c), 1n) + " mm"]);
    }
  }
}
console.log("Verified", tested, "drives and restores");
