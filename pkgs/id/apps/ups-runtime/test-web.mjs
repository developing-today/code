// Run with Node after web/build.sh. BigInt arithmetic is an independent oracle.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];
const file = new URL("./web/ups-runtime-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
// Scaled integers back to text, without trailing zeros.
const fixed = (n, places) => {
  const unit = 10n ** places;
  const frac = String(n % unit).padStart(Number(places), "0").replace(/0+$/, "");
  return String(n / unit) + (frac ? "." + frac : "");
};
// Watt-hours times efficiency times depth, over the load, rounded half up.
const runtime = (wh, eff, dod, load, scale) => {
  const num = wh * eff * dod * scale * 1000n;
  const den = 10000000n * load; // load in thousandths of a watt
  return (2n * num + den) / (2n * den);
};
const duration = m => {
  const h = m / 60n, r = m % 60n;
  if (m === 0n) return "under a minute";
  if (h === 0n) return r + " min";
  return r === 0n ? h + " h" : h + " h " + r + " min";
};
app.update(1, "example");
assert.equal(app.records().lines[0], "Runs about 3 h 24 min (3.4 hours)");
let tested = 0;
for (const wh of [1n, 125n, 10000n, 9999999n]) {
  for (const load of [1n, 750n, 20000n, 99999999n]) {
    for (const eff of [1n, 850n, 925n, 1000n]) {
      for (const dod of [5n, 500n, 800n, 1000n]) {
        const command = ["runtime", fixed(wh, 1n), fixed(load, 2n), fixed(eff, 1n), fixed(dod, 1n)].join(" ");
        app.update(1, command);
        const lines = app.records().lines;
        const stored = (wh * eff * dod + 500000n) / 1000000n;
        const rows = [1n, 2n, 3n, 4n, 6n].map(k => {
          const at = load * 5n * k;
          return "At " + fixed(at, 3n) + " W: " + duration(runtime(wh, eff, dod, at, 60n));
        });
        assert.deepEqual(lines, [
          "Runs about " + duration(runtime(wh, eff, dod, load * 10n, 60n)) + " (" + fixed(runtime(wh, eff, dod, load * 10n, 10n), 1n) + " hours)",
          fixed(stored, 1n) + " Wh usable of " + fixed(wh, 1n) + " Wh",
          ...rows,
        ], command);
        assert.equal(snapshotBody(app.snapshot()), command);
        app.update(1, "reset");
        app.restore(command);
        assert.deepEqual(app.records().lines, lines, command);
        tested++;
      }
    }
  }
}
console.log("Verified", tested, "estimates and restores");
