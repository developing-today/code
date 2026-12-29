// Exact old guest and candidate guest; no persisted user data or live writes.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { stageCopy, stageSubnetActivity } from "../player/saves.mjs";

const [before, after] = await Promise.all(process.argv.slice(2).map(path => readFile(path)));
const old = await WebWasmApp.instantiate(before, 0n);
const instantiate = () => WebWasmApp.instantiate(after, 0n);
old.update(1, "192.0.2.129/26");
const snapshot = old.snapshot();
assert.equal(JSON.parse(snapshot).app_id, "subnet-cidr");
assert.match(old.view(), /192\.0\.2\.128/);
await assert.rejects(stageCopy(snapshot, instantiate), /exact copy/);
const { candidate, legacyCommand } = await stageSubnetActivity(snapshot, instantiate);
assert.equal(JSON.parse(snapshot).command, "192.0.2.129/26");
assert.equal(legacyCommand, "cidr 192.0.2.129/26");
assert.match(candidate.view(), /192\.0\.2\.128/);
assert.match(candidate.view(), /192\.0\.2\.191/);
assert.ok(candidate.snapshot().startsWith(snapshot + "\n#status "));
assert.equal((await stageSubnetActivity(candidate.snapshot(), instantiate)).legacyCommand, "");
const bad = JSON.parse(snapshot);
for (const replacement of [
  { ...bad, app_id: "resistor-code" },
  { ...bad, command: "not a real subnet command" },
  { ...bad, unknown: 123 },
]) await assert.rejects(stageSubnetActivity(JSON.stringify(replacement), instantiate), /exact copy/);
candidate.update(1, "198.51.100.129/26");
const fresh = await stageCopy(candidate.snapshot(), instantiate);
assert.match(fresh.view(), /198\.51\.100\.128/);
console.log("SUBNET_LEGACY_GUEST_OK");
