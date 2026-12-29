// Compare actual independently built historical and current guests,
// not a simulated incompatible parser. Only synthetic local task state.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { open } from "../examples/roc-web-wasm/test/continuation-fixtures.mjs";

assert.equal(process.argv.length, 3, "supply the built historical web guest");
const historical = await readFile(process.argv[2]);
const current = await readFile(new URL("../apps/checklist/web/checklist-web.wasm", import.meta.url));
const newer = await open({ web: current }, "web", 1);
const old = await open({ web: historical }, "web", 2);
const sentinel = "Synthetic checklist evidence";
newer.update(1, "add fixture-first " + sentinel);
const small = newer.snapshot();
assert.ok(Buffer.byteLength(small) < 65536);
old.restore(small);
assert.match(old.snapshot(), /Synthetic checklist evidence/);
for (let i = 0; i < 420; i++) {
  newer.update(1, "add fixture-" + i + " " + "x".repeat(160) + i);
}
const large = newer.snapshot();
const bytes = Buffer.byteLength(large);
assert.ok(bytes > 65536 && bytes <= 1048576, "expected a genuine save above the old limit");
const before = JSON.parse(large);
assert.equal(before.v, "CHK1");
assert.ok(before.replicas[0].ops.length > 300);
const hash = s => createHash("sha256").update(s).digest("hex");
const originalHash = hash(large);
old.restore(large);
const historicalReadback = old.snapshot();
assert.doesNotMatch(historicalReadback, /Synthetic checklist evidence/);
assert.notEqual(hash(historicalReadback), originalHash);
assert.equal(hash(newer.snapshot()), originalHash);

const recovered = await open({ web: current }, "web", 3);
recovered.restore(large);
const clean = JSON.parse(recovered.snapshot());
assert.deepEqual(clean.replicas, before.replicas);
assert.match(recovered.snapshot(), /Synthetic checklist evidence/);
recovered.update(1, "add fixture-recovered Synthetic continuation");
assert.match(recovered.snapshot(), /Synthetic continuation/);
assert.equal(JSON.parse(recovered.snapshot()).replicas[0].ops.length, before.replicas[0].ops.length + 1);
assert.equal(hash(large), originalHash);
console.log("CHECKLIST_HISTORICAL_LIMIT_OK", JSON.stringify({ bytes, oldLimit: 65536, operations: before.replicas[0].ops.length }));
