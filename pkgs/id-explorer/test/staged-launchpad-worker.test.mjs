import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import test from "node:test";

test("oracle: staged workerd requires all release Wasm imports and unambiguous catalog pins", async () => {
  const { declaredReleaseInputs, verifyReleaseInputs, verifyReleaseInventory } = await import("./staged-launchpad-worker.mjs");
  const code = readFileSync(new URL("../src/realms-release.ts", import.meta.url), "utf8");
  const paths = await declaredReleaseInputs(code);
  const apps = paths.filter(name => name.startsWith("built/try/player/apps/"))
    .map(name => ({ id: name.split("/").pop().replace("-web.wasm", ""), wasmSha256: "ab".repeat(32) }));
  const inventory = verifyReleaseInputs(paths, apps);
  const active = "platforms/fixtures/zzt/core/zzt_core.wasm";
  const archive = "src/historical/zzt-5452a1a5.wasm";
  const historical = "5452a1a55271eaf77f33011dd1f78d984d73c15fb59a5a240aaa9e3c88f7120b";
  const upgraded = inventory.get(active) !== historical;
  assert.equal(inventory.size, upgraded ? 31 : 30);
  assert.equal(inventory.has(archive), upgraded);
  for (const name of upgraded ? [active, archive] : [active]) {
    const bytes = readFileSync(new URL("../" + name, import.meta.url));
    assert.equal(createHash("sha256").update(bytes).digest("hex"), inventory.get(name), name);
  }

  // Exercise both inventory transitions independently of the candidate.
  const current = new Map(inventory);
  current.delete(archive);
  current.set(active, historical);
  const initial = [...current.keys()];
  const next = [...initial, archive];
  assert.deepEqual(verifyReleaseInventory(initial, current), current);
  assert.throws(() => verifyReleaseInventory(next, current), /inventory/);
  current.set(active, "cd".repeat(32));
  assert.throws(() => verifyReleaseInventory(initial, current), /inventory/);
  assert.throws(() => verifyReleaseInventory([...initial, active], current), /inventory/);
  assert.throws(() => verifyReleaseInventory([...next, archive], current), /inventory/);
  const updated = verifyReleaseInventory(next, current);
  assert.equal(updated.get(active), "cd".repeat(32));
  assert.equal(updated.get(archive), historical);
  const duplicate = await declaredReleaseInputs(code + '\nimport extra from "../built/try/live/driftline.wasm";');
  assert.equal(duplicate.length, paths.length + 1);
  assert.throws(() => verifyReleaseInputs(duplicate, apps), /inventory/);
  assert.throws(() => verifyReleaseInputs(paths, {}), /catalog must be an array/);
  assert.throws(() => verifyReleaseInputs(paths.slice(1), apps), /inventory/);
  assert.throws(() => verifyReleaseInputs([...paths.slice(1), paths[1]], apps), /inventory/);
  assert.throws(() => verifyReleaseInputs(paths, apps.slice(1)), /missing or duplicate validator/);
  assert.throws(() => verifyReleaseInputs(paths, [...apps, apps[0]]), /missing or duplicate validator/);
});
