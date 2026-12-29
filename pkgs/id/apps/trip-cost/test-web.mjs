// Run with Node after web/build.sh. Use BigInt for an independent oracle.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];
const file = new URL("./web/trip-cost-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
const decimal = n => (n / 100n) + "." + String(n % 100n).padStart(2, "0");
const nearest = (n, d) => n / d + (2n * (n % d) >= d ? 1n : 0n);
let tested = 0;
const mills = n => (n / 1000n) + "." + String(n % 1000n).padStart(3, "0");
for (const distance of [1n, 100n, 33233n, 9999999n]) {
  for (const mpg of [1n, 300n, 2719n, 999999n]) {
    for (const price of [0n, 1n, 3015n, 999999n]) {
      for (const people of [1n, 2n, 3n, 100n]) {
        const command = ["trip", decimal(distance), decimal(mpg), mills(price), people].join(" ");
        app.update(1, command);
        const total = nearest(distance * price, mpg * 10n);
        const gallons = nearest(distance * 1000n, mpg);
        const [cost, fuel, ...shares] = app.records().lines;
        assert.equal(cost, "Fuel cost: $" + decimal(total), command);
        const amount = gallons === 0n ? "under 0.001" : mills(gallons);
        assert.equal(fuel, "Fuel needed: " + amount + (gallons === 1000n ? " gallon" : " gallons"), command);
        let sum = 0n, count = 0n;
        for (const line of shares) {
          const [, number, dollars, cents] = /^(\d+) (?:person pays|people pay) \$(\d+)\.(\d\d)$/.exec(line);
          const part = BigInt(dollars + cents);
          assert.ok(part === total / people || part === total / people + 1n, command);
          sum += BigInt(number) * part;
          count += BigInt(number);
        }
        assert.equal(sum, total, command);
        assert.equal(count, people, command);
        assert.equal(snapshotBody(app.snapshot()), command);
        const before = app.records();
        app.update(1, "reset");
        app.restore(command);
        assert.deepEqual(app.records(), before, command);
        tested++;
      }
    }
  }
}
console.log("Verified", tested, "fuel estimates, shares and restores");
