// Run with Node after web/build.sh. BigInt fractions are an independent oracle.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];
const file = new URL("./web/compound-growth-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
const money = c => "$" + (c / 100n).toLocaleString("en-US") + "." + String(c % 100n).padStart(2, "0");
const text = n => (n / 100n) + "." + String(n % 100n).padStart(2, "0");
// Balance after y years is N / 10000^y; round half up to the cent.
function balances(principal, rate, years, yearly) {
  const out = [];
  let n = principal;
  for (let y = 1n; y <= years; y++) {
    n = n * (10000n + rate) + yearly * 10000n ** y;
    const tenths = (n * 10n) / 10000n ** y;
    out.push((tenths + 5n) / 10n);
  }
  return out;
}
app.update(1, "example");
assert.equal(app.records().lines[0], "$19,671.51 after 10 years");
let tested = 0;
for (const principal of [0n, 1n, 100000n, 1000000n, 99999999n]) {
  for (const rate of [0n, 1n, 450n, 700n, 10000n]) {
    for (const years of [1n, 10n, 30n]) {
      for (const yearly of [0n, 5000n]) {
        if (principal === 0n && yearly === 0n) continue;
        const command = ["grow", text(principal), text(rate), String(years), text(yearly)].join(" ");
        app.update(1, command);
        const got = balances(principal, rate, years, yearly);
        const final = got[got.length - 1];
        if (final >= 10n ** 15n) {
          assert.equal(app.records().ok, false, command);
          continue;
        }
        const lines = app.records().lines;
        assert.equal(lines[0], money(final) + " after " + years + (years === 1n ? " year" : " years"), command);
        assert.deepEqual(lines.slice(3), got.map((c, i) => "Year " + (i + 1) + ": " + money(c)), command);
        assert.equal(snapshotBody(app.snapshot()), command);
        app.update(1, "reset");
        app.restore(command);
        assert.deepEqual(app.records().lines, lines, command);
        tested++;
      }
    }
  }
}
console.log("Verified", tested, "projections and restores");
