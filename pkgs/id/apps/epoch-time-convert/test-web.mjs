// Run with Node after web/build.sh. JavaScript's Date is an independent oracle.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
const file = new URL("./web/epoch-time-convert-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
const iso = ms => new Date(ms).toISOString().replace(".000Z", "Z");
const pad = n => String(n).padStart(2, "0");
function local(ms, minutes) {
  const text = new Date(ms + minutes * 60000).toISOString().replace(".000Z", "Z");
  const sign = minutes < 0 ? "-" : "+";
  const zone = sign + pad(Math.floor(Math.abs(minutes) / 60)) + ":" + pad(Math.abs(minutes) % 60);
  return { zone, text: text.slice(0, -1) + zone };
}
app.update(1, "example");
assert.deepEqual(app.records().lines, ["UTC: 1970-01-01T00:00:00Z", "Epoch seconds: 0", "Epoch milliseconds: 0"]);
app.update(1, "duration 90061");
assert.equal(app.records().lines[0], "Duration: 1d 1h 1m 1s");
let tested = 0;
const samples = [0, 1, 999, 1500, 86399999, 951782400000, 1709190000250, 1700000000000, 4107542400000, 253402300799999];
for (let i = 0; i < 400; i++) samples.push(Math.floor(((i * 2654435761) % 1000003) / 1000003 * 253402300799999));
for (const minutes of [0, 330, -300, 840, -840, 45]) {
  app.update(1, "reset");
  if (minutes !== 0) app.update(1, "zone " + local(0, minutes).zone);
  for (const ms of samples) {
    app.update(1, "millis " + ms);
    const lines = app.records().lines;
    assert.equal(lines[0], "UTC: " + iso(ms), ms);
    assert.equal(lines[2], "Epoch milliseconds: " + ms);
    if (minutes !== 0 && ms + minutes * 60000 > 253402300799999) {
      // Past 9999 local years have five digits; Date writes them as +010000.
      assert.ok(lines[3].startsWith("At " + local(0, minutes).zone + ": 10000-01-01T"), ms);
    } else if (minutes !== 0) {
      const at = local(ms, minutes);
      assert.equal(lines[3], "At " + at.zone + ": " + at.text, ms);
      // Reading the local text back lands on the same instant.
      app.update(1, "iso " + at.text);
      assert.equal(app.records().lines[2], "Epoch milliseconds: " + ms, at.text);
    } else {
      assert.equal(lines.length, 3);
      app.update(1, "iso " + iso(ms));
      assert.equal(app.records().lines[2], "Epoch milliseconds: " + ms, iso(ms));
    }
    const snap = app.snapshot();
    app.update(1, "reset");
    app.restore(snap);
    assert.deepEqual(app.records().lines, lines, snap);
    tested++;
  }
}
for (const seconds of [0, 1, 59, 60, 3600, 86399, 86400, 90061, 86399999999]) {
  app.update(1, "duration " + seconds);
  const lines = app.records().lines;
  const parts = [[Math.floor(seconds / 86400), "d"], [Math.floor(seconds % 86400 / 3600), "h"], [Math.floor(seconds % 3600 / 60), "m"], [seconds % 60, "s"]]
    .filter(([n]) => n > 0).map(([n, u]) => n + u);
  assert.equal(lines[0], "Duration: " + (parts.length ? parts.join(" ") : "0s"));
  if (parts.length) {
    app.update(1, "duration " + parts.join(" "));
    assert.equal(app.records().lines[1], "Seconds: " + seconds);
  }
  tested++;
}
console.log("Verified", tested, "conversions and restores");
