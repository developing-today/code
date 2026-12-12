// Drive two compiled hosts with the same controls, including a mid-flight resume.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { WebWasmApp } from "../roc-web-wasm/web/runtime.mjs";

const bytes = readFileSync("web/flock.wasm");
const open = () => WebWasmApp.instantiate(bytes, 0n);
const migration = readFileSync("migration.flock", "utf8").trimEnd().split("\n");
let guest = await open();
for (const [tick, expected] of migration.entries()) {
    if (tick) guest.update(1, "step");
    assert.equal(guest.view(), expected);
    assert.equal(guest.layout(40, 8), expected);
    assert.equal(guest.records().tick, tick);
}

const controls = ["regroup", "glide", "step", "scatter", "step", "migrate", "step"];
const native = execFileSync("./flock-stdio", {
    input: controls.join("\n") + "\n", encoding: "utf8", timeout: 10000,
}).trimEnd().split("\n");
guest = await open();
const wasm = [guest.view()];
guest.sendHostEvent({ kind: "resize", width: 80, height: 20 });
assert.equal(guest.records().tick, 0);
for (const command of controls) {
    guest.update(1, command);
    if (command === "scatter") {
        const checkpoint = guest.snapshot();
        guest = await open();
        guest.restore(checkpoint);
        assert.deepEqual(guest.records(), { tick: 4, mode: "scatter" });
    }
    wasm.push(guest.view());
}
assert.deepEqual(wasm, native);
for (const invalid of ["", "flight1:2:unknown", "flight1:2:scatter:extra", "flight1:18446744073709551615:glide"]) {
    guest.update(1, "regroup");
    guest.restore(invalid);
    assert.equal(guest.view(), migration[0]);
}
console.log("PASS: WebAssembly and native flight plans agree, including override, resize and checkpoint recovery");
