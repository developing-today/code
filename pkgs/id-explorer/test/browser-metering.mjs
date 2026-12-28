// Explicit release proof. Use the trusted staged catalog only. Check
// decoder coverage without issuing a grant or instantiating guest code.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { open, readFile } from "node:fs/promises";
import { join } from "node:path";
import { instrument, Refusal } from "../player/isolation/instrument.mjs";

const root = process.env.ID_OWNED_PLAYER;
assert.ok(root && process.argv.length === 2, "Set ID_OWNED_PLAYER to a trusted staged player");
const entries = JSON.parse(await readFile(join(root, "catalog.json"), "utf8"));
const seen = new Set(), failures = new Map();
let total = 0;
for (const entry of entries) {
  const { id, wasmSha256, service } = entry;
  assert.match(id, /^[a-z0-9][a-z0-9_-]{0,127}$/);
  assert.ok(!seen.has(id), "duplicate " + id);
  seen.add(id);
  if (service === true) continue;
  assert.equal(service, false);
  assert.match(wasmSha256, /^[a-f0-9]{64}$/);
  const handle = await open(join(root, "apps", id + "-web.wasm"));
  try {
    const stat = await handle.stat();
    assert.ok(stat.isFile() && stat.size > 0 && stat.size <= 24 << 20, "size " + id);
    const bytes = new Uint8Array(await handle.readFile());
    assert.equal(bytes.byteLength, stat.size);
    assert.equal(createHash("sha256").update(bytes).digest("hex"), wasmSha256, "digest " + id);
    try {
      const rewritten = instrument(bytes, 1024);
      assert.ok(WebAssembly.validate(rewritten), "rewritten module " + id);
      total++;
    } catch (error) {
      if (!(error instanceof Refusal)) throw error;
      if (!failures.has(error.code)) failures.set(error.code, []);
      failures.get(error.code).push(id);
    }
  } finally { await handle.close(); }
}
for (const [code, apps] of failures) console.error("REFUSED", code, apps.length, apps.slice(0, 10));
assert.equal(failures.size, 0);
assert.ok(total > 0);
console.log("PASS static validation and metering instrumentation", total);
