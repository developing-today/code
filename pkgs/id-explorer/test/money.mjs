// Run after staging the optimized Everyday modules.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
async function open(id) {
  const path = new URL("../built/try/" + id + ".wasm", import.meta.url);
  const guest = await WebWasmApp.instantiate(await readFile(path));
  assert.equal(guest.records().app_id, id);
  return guest;
}

// Oracles: exact rational comparisons using BigInt and conservation of
// deposited cents across all weeks, independent of the guest's formatting.
const price = await open("unit-price");
for (const [a, b] of [[0, 0], [1, 2], [123, 10000], [99999999, 99999998], [0, 1]]) {
  for (const x of [1, 1000, 999999999]) {
    for (const y of [1, 2000, 999999999]) {
      price.update(1, ["compare", (a/100).toFixed(2), (x/1000).toFixed(3), (b/100).toFixed(2), (y/1000).toFixed(3)].join(" "));
      const diff = BigInt(a)*BigInt(y)-BigInt(b)*BigInt(x);
      assert.equal(price.records().lines[0], diff < 0n ? "A costs less per unit" : diff === 0n ? "Same price per unit" : "B costs less per unit");
      const saved = price.snapshot();
      price.restore(saved);
      assert.equal(price.snapshot(), saved);
    }
  }
}

const goal = await open("savings-goal");
for (const cents of [1, 2, 99, 111, 9901, 99999999]) {
  for (const weeks of [1, 2, 8, 11, 100, 5200]) {
    goal.update(1, ["plan", (cents/100).toFixed(2), 0, weeks].join(" "));
    const deposits = goal.records().lines.slice(1).map(line => {
      const [, dollars, coins, count] = /\$(\d+)\.(\d{2}) a week for (\d+) weeks?$/.exec(line);
      return { amount: 100 * Number(dollars) + Number(coins), count: Number(count) };
    });
    assert.equal(deposits.reduce((sum,d) => sum + d.count, 0), weeks);
    assert.equal(deposits.reduce((sum,d) => sum + d.amount*d.count, 0), cents);
  }
}
console.log("Verified Unit Price and Savings Goal in WebAssembly");
