// Cross-host ABI v1 parity suite comparing the import-free `wasm32` guest
// (`web/main.roc` compiled against `../roc-web-wasm/platform.roc` and driven
// through `WebWasmApp` in `../roc-web-wasm/web/runtime.mjs` per
// `../roc-web-wasm/ABI.md`: `web_abi_version() -> 1`, `web_init`, `web_update`,
// `web_view`, `web_layout`, `web_records`, `web_snapshot`, `web_restore`,
// `web_out_len`, participant-`0` host `resize` events, and non-trapping
// invalid-snapshot recovery) against the native stdio host (`main.roc`
// compiled against `../roc-stdio/platform.roc`; invoked by `verify.sh`).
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
        assert.deepEqual(guest.records(), { tick: 4, mode: "scatter", feedback: 1 });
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

const fixture = "observe:31:6:4:3:3:8:-12";
const adaptive = "FLOCK1 32 8 16 10 -5 5";
const commands = [
    ...Array(31).fill("step"),
    "observe:30:6:4:3:3:8:-12", "observe:32:6:4:3:3:8:-12",
    "observe:31:6:4:3:3:8:-241", "observe:31:6:4:3:3:a:12",
    "observe:31:6:4:3:100:8:12", "observe:31:6:4:3:3:8",
    fixture, fixture, "step", "observe:33:0:0:0:0:0:0",
];
const expected = [
    ...migration.slice(0, 32),
    ...Array(6).fill(migration[31]),
    adaptive, adaptive, migration[33], migration[34],
];
const transcript = execFileSync("./flock-stdio", {
    input: commands.join("\n") + "\n", encoding: "utf8", timeout: 10000,
}).trimEnd().split("\n");
assert.deepEqual(transcript, expected);
guest = await open();
for (const [i, command] of commands.entries()) {
    guest.update(1, command);
    assert.equal(guest.view(), expected[i + 1]);
    if (command === fixture) {
        const checkpoint = guest.snapshot();
        guest = await open();
        guest.restore(checkpoint);
        assert.equal(guest.view(), adaptive);
    }
}
for (const [tick, expectedRow] of [
    [0, "FLOCK1 1 0 8 16 -8 1"],
    [63, "FLOCK1 64 16 8 2 -1 8"],
]) {
    guest.restore("flight1:" + tick + ":migrate");
    guest.update(1, "observe:" + tick + ":2:1:2:1:2:-2");
    assert.equal(guest.view(), expectedRow);
}
guest.restore("flight1:31:migrate");
guest.update(1, "observe:31:1000000:1:1000000:499999500000:40000000:-40000000");
assert.equal(guest.view(), adaptive);
guest.restore("flight2|migrate|observe:31:1000001:1:1000001:500000500000:0:0");
assert.equal(guest.view(), migration[0]);
console.log("PASS: both compiled guests reject stale, future and malformed observations and resume feedback");
