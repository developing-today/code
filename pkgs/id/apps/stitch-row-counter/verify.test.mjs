// Usage: node verify.test.mjs program.wasm web.html stdio
// Compare the same gauge and counter events through the world, browser and line hosts.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { pathToFileURL } from "node:url";

const paths = process.argv.slice(2);
if (paths.length !== 3 || paths.some(path => !path || path.startsWith("-"))) {
  console.error("Usage: node verify.test.mjs program.wasm web.html stdio");
  process.exit(2);
}
const [programPath, webPath, stdioPath] = paths;
const here = new URL(".", import.meta.url);
const { WebWasmApp } = await import(new URL("../../examples/roc-web-wasm/web/runtime.mjs", here));

const programBytes = readFileSync(programPath);
const { instance } = await WebAssembly.instantiate(programBytes, {});
const world = instance.exports;
const required = ["memory", "plaza_init", "plaza_update", "plaza_view", "plaza_records", "plaza_snapshot", "plaza_restore", "plaza_alloc", "plaza_free", "plaza_out_len"];
for (const name of required) assert.ok(world[name], `program adapter exports ${name}`);

const html = readFileSync(webPath, "utf8");
const embedded = html.match(/atob\("([A-Za-z0-9+/=]+)"\)/);
assert.ok(embedded, "web adapter HTML embeds its offline Wasm module");
const browser = await WebWasmApp.instantiate(Buffer.from(embedded[1], "base64"));
let model = world.plaza_init(0n);
const decoder = new TextDecoder();
const read = pointer => decoder.decode(new Uint8Array(world.memory.buffer, pointer, world.plaza_out_len()));

function updateProgram(text, transition) {
  const bytes = new TextEncoder().encode(text);
  const size = Math.max(bytes.length, 1);
  const pointer = world.plaza_alloc(size);
  try {
    new Uint8Array(world.memory.buffer, pointer, bytes.length).set(bytes);
    model = transition(pointer, bytes.length);
  } finally {
    world.plaza_free(pointer, size);
  }
}

function assertParity(label) {
  const programRecords = JSON.parse(read(world.plaza_records(model)));
  const programView = JSON.parse(read(world.plaza_view(model)));
  const programSnapshot = read(world.plaza_snapshot(model));
  assert.deepEqual(programRecords, browser.records(), `${label}: records`);
  assert.deepEqual(programView, JSON.parse(browser.view()), `${label}: visible panel`);
  assert.equal(programSnapshot, browser.snapshot(), `${label}: saved session`);
}

function send(text) {
  browser.update(1, text);
  updateProgram(text, (pointer, size) => world.plaza_update(model, 1, pointer, size));
  assertParity(text);
}

assert.equal(browser.abiVersion(), 1);
send("gauge 20 10 100 500 500");
send("counter 8");
for (let row = 0; row < 24; row++) send("row");
send("stitch");
const fixture = browser.records();
assert.ok(fixture.lines.includes("Panel target: 500 by 500 mm needs 100 stitches across and 50 rows high."));
assert.ok(fixture.lines.some(line => line.includes("Repeat 3 complete at row 24")));
assert.equal(fixture.lines.find(line => line.startsWith("Saved counter:")), "Saved counter: row 24, stitches 1.");

const saved = browser.snapshot();
browser.restore(saved);
updateProgram(saved, world.plaza_restore);
assertParity("restore fixture");

const terminal = spawnSync(stdioPath, [], {
  input: ["gauge 20 10 100 500 500", "counter 8", ...Array(24).fill("row"), "stitch", "gauge invalid", ""].join("\n"),
  encoding: "utf8",
  timeout: 20000,
});
assert.equal(terminal.status, 0, `stdio adapter exits cleanly: ${terminal.stderr}`);
assert.ok(!terminal.stdout.includes("\u001b"), "stdio output is plain text");
assert.ok(terminal.stdout.includes("Panel target: 500 by 500 mm needs 100 stitches across and 50 rows high."));
assert.ok(terminal.stdout.includes("Repeat 3 complete at row 24"));
assert.ok(terminal.stdout.includes("Saved counter: row 24, stitches 1."));
assert.ok(terminal.stdout.includes("Previous result"), "rejected input retains the last saved panel");

console.log("Program, web and stdio adapters agree on gauge, 24 row taps, stitch count, repeat reminders, save/restore and rejection.");
