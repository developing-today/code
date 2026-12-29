// Run with Node after web/build.sh. Use BigInt for an independent oracle.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];
const file = new URL("./web/frame-mitre-calc-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
const decimal = n => (n / 100n) + "." + String(n % 100n).padStart(2, "0");
const fixed = n => (n / 100n) + "." + String(n % 100n).padStart(2, "0");
let tested = 0;
for (const w of [100n, 3000n, 2050n, 999999n]) {
  for (const h of [100n, 4000n, 1025n]) {
    for (const f of [100n, 300n, 150n]) {
      for (const m of [0n, 500n, 250n]) {
        const command = ["frame", decimal(w), decimal(h), decimal(f), decimal(m)].join(" ");
        app.update(1, command);
        const ow = w + 2n * m + 2n * f;
        const oh = h + 2n * m + 2n * f;
        const expected = [
          "Long rails: 2 x " + fixed(oh) + " cm",
          "Short rails: 2 x " + fixed(ow) + " cm",
          "Mitre angle: 45 degrees",
          "Total stock: " + fixed(2n * (ow + oh)) + " cm",
        ];
        assert.deepEqual(app.records().lines, expected, command);
        // Layout/tier/ease suffix words ride the snapshot when non-default.
        assert.equal(snapshotBody(app.snapshot()).replace(/ (variant[12]|tier[23]|ease1)/g, ""), command);
        app.update(1, "reset");
        app.restore(command);
        assert.deepEqual(app.records().lines, expected, command);
        tested++;
      }
    }
  }
}
console.log("Verified", tested, "frame calculations and restores");
