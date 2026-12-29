// Run with Node after web/build.sh. Floating-point WCAG formulas are an
// independent oracle for the app's table-based integer arithmetic.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];
const file = new URL("./web/color-contrast-palette-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
const linear = v => { const c = v / 255; return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4; };
const lum = ([r, g, b]) => 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
const hex = c => "#" + c.map(v => v.toString(16).toUpperCase().padStart(2, "0")).join("");
app.update(1, "example");
assert.equal(app.records().lines[0], "#777777 on #FFFFFF: 4.48:1 (AA large only)");
const steps = [0, 17, 51, 85, 118, 119, 128, 170, 204, 238, 255];
let tested = 0;
for (const a of steps) for (const b of [0, 119, 255]) for (const c of [0, 200]) {
  const fg = [a, b, c];
  for (const bg of [[255, 255, 255], [0, 0, 0], [119, 119, 119], [51, 102, 153]]) {
    const command = "contrast " + hex(fg) + " " + hex(bg);
    app.update(1, command);
    const [hi, lo] = [lum(fg), lum(bg)].sort((x, y) => y - x);
    const exact = (hi + 0.05) / (lo + 0.05);
    const first = app.records().lines[0];
    const shown = Number(first.split(": ")[1].split(":1")[0]);
    assert.ok(Math.abs(shown - exact) <= 0.0051, command + " " + first + " vs " + exact);
    const margin = t => Math.abs(exact - t) > 1e-6;
    if (margin(7) && margin(4.5) && margin(3)) {
      const rating = exact >= 7 ? "AAA" : exact >= 4.5 ? "AA" : exact >= 3 ? "AA large only" : "fails AA";
      assert.ok(first.endsWith("(" + rating + ")"), command + " " + first);
    }
    assert.equal(snapshotBody(app.snapshot()), command);
    app.update(1, "reset");
    app.restore(command);
    assert.equal(app.records().lines[0], first, command);
    tested++;
  }
}
app.update(1, "convert hsl(210,50%,40%)");
assert.equal(app.records().lines[0], "Hex: #336699");
console.log("Verified", tested, "contrast pairs and restores");
