// Run with Node after web/build.sh. Use BigInt for an independent oracle.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];
const file = new URL("./web/sale-price-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
const decimal = n => (n / 100n) + "." + String(n % 100n).padStart(2, "0");
const nearest = (n, d) => n / d + (2n * (n % d) >= d ? 1n : 0n);
let tested = 0;
for (const cents of [0n, 1n, 3n, 999n, 52981n, 99999999n]) {
  for (const pct of [0n, 1n, 1249n, 5000n, 9999n, 10000n]) {
    for (const tax of [0n, 1n, 555n, 5000n, 10000n]) {
      const command = ["sale", decimal(cents), decimal(pct), decimal(tax)].join(" ");
      app.update(1, command);
      const saved = nearest(cents * pct, 10000n);
      const subtotal = cents - saved;
      const fee = nearest(subtotal * tax, 10000n);
      const expected = [
        "Total: $" + decimal(subtotal + fee),
        "You save $" + decimal(saved),
        "Sale price: $" + decimal(subtotal),
        "Sales tax: $" + decimal(fee),
      ];
      assert.deepEqual(app.records().lines, expected, command);
      assert.equal(snapshotBody(app.snapshot()), command);
      app.update(1, "reset");
      app.restore(command);
      assert.deepEqual(app.records().lines, expected, command);
      tested++;
    }
  }
}
console.log("Verified", tested, "receipts and restores");
