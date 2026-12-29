// Test oracle for replay.rs. Usage: node reference.mjs (no arguments).
// Exercises `../roc-web-wasm/ABI.md` (`roc-web-wasm` ABI v1: import-free Wasm32,
// `web_init(0n)`, `web_update`, `web_view`) via `../roc-web-wasm/web/runtime.mjs`
// as the Node reference oracle for `examples/replay.rs`.
// Drives `flock.wasm` import-free via `WebWasmApp` and `web_init(0n)` per
// the 14-export wasm32 `web_*` ABI (`../roc-web-wasm/ABI.md`; distinct
// from the 16-export Plaza `plaza_*` ABI in `../roc-world/ABI.md`).
import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import { WebWasmApp } from "../roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("usage: node reference.mjs");
const bytes = readFileSync("../flock-roc/web/flock.wasm");
const start = performance.now();
const mod = await WebAssembly.compile(bytes);
const cold = performance.now() - start;
assert.deepEqual(WebAssembly.Module.imports(mod), []);

// Mix the six-bird fixture with empty, dispersed and fully clustered inputs.
// Each command observes t-1 and yields the steering row labelled t.
const cases = [
    "0:0:0:0:0:0",
    "6:4:3:3:8:-12",
    "5:5:1:0:-5:4",
    "1000000:1:1000000:499999500000:40000000:-40000000",
];

const fixture = [];
for (let tick = 1; tick <= 1024; ++tick) {
    fixture.push(`observe:${tick - 1}:${cases[(tick - 1) % cases.length]}`);
}
const init = performance.now();
const instance = await WebAssembly.instantiate(mod, {});
const guest = new WebWasmApp(instance.exports, instance.exports.web_init(0n));
const ready = performance.now();
const rows = fixture.map(cmd => {
    guest.update(1, cmd);
    return guest.view();
});
const end = performance.now();
assert.equal(rows.length, 1024);
assert.equal(rows[1].split(" ")[1], "2");
writeFileSync("target/flight/oracle.txt", rows.join("\n") + "\n");
const total = lines => lines.reduce((n, line) => n + Buffer.byteLength(line), 0);
console.log({
    coreBytes: bytes.length, compileMs: cold, instantiateMs: ready - init,
    replayMs: end - ready, ticks: rows.length, commands: fixture.length,
    inputBytes: total(fixture), outputBytes: total(rows), maxRssKiB: process.resourceUsage().maxRSS,
});

// The unchanged browser runtime can still open the raw guest after wrapping.
// Refusal leaves the tick untouched. A later valid command must still advance.
const reopened = await WebWasmApp.instantiate(bytes, 0n);
const initial = reopened.view();
assert.equal(initial, "FLOCK1 0 0 8 16 -8 0");
for (const bad of ["observe:0:6:4:3:3:241:0", "observe:1:0:0:0:0:0:0", "observe:0:6:4:3:0:0:0"]) {
    reopened.update(1, bad);
    assert.equal(reopened.view(), initial);
}
reopened.update(1, fixture[0]);
assert.equal(reopened.view(), rows[0]);
console.log("PASS core ABI reopen and malformed observation refusal");
