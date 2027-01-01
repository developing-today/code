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
  const { VM_CORE_SYSTEM_MAP, VM_HISTORICAL_CORES } = await import("../src/vm-score-verifier.mjs");
  assert.equal(inventory.size, 34);
  const current = new Map(inventory);
  for (const { path } of VM_HISTORICAL_CORES) current.delete("src/" + path.slice(2));

  // Exercise both inventory transitions independently of the candidate.
  for (const { systemId, sha256, path } of VM_HISTORICAL_CORES) {
    const active = VM_CORE_SYSTEM_MAP[systemId].slice(3);
    const archive = "src/" + path.slice(2);
    assert.equal(inventory.get(archive), sha256);
    for (const name of [active, archive]) {
      const bytes = readFileSync(new URL("../" + name, import.meta.url));
      assert.equal(createHash("sha256").update(bytes).digest("hex"), inventory.get(name), name);
    }
    const previous = new Map(current);
    previous.set(active, sha256);
    const initial = paths.filter(name => name !== archive);
    const expected = new Map(inventory);
    expected.delete(archive);
    expected.set(active, sha256);
    assert.deepEqual(verifyReleaseInventory(initial, previous), expected);
    assert.throws(() => verifyReleaseInventory(paths, previous), /inventory/);
    previous.set(active, "cd".repeat(32));
    assert.throws(() => verifyReleaseInventory(initial, previous), /inventory/);
    assert.throws(() => verifyReleaseInventory([...initial, active], previous), /inventory/);
    assert.throws(() => verifyReleaseInventory([...paths, archive], previous), /inventory/);
    const updated = verifyReleaseInventory(paths, previous);
    assert.equal(updated.get(active), "cd".repeat(32));
    assert.equal(updated.get(archive), sha256);
  }
  const duplicate = await declaredReleaseInputs(code + '\nimport extra from "../built/try/live/driftline.wasm";');
  assert.equal(duplicate.length, paths.length + 1);
  assert.throws(() => verifyReleaseInputs(duplicate, apps), /inventory/);
  assert.throws(() => verifyReleaseInputs(paths, {}), /catalog must be an array/);
  assert.throws(() => verifyReleaseInputs(paths.slice(1), apps), /inventory/);
  assert.throws(() => verifyReleaseInputs([...paths.slice(1), paths[1]], apps), /inventory/);
  assert.throws(() => verifyReleaseInputs(paths, apps.slice(1)), /missing or duplicate validator/);
  assert.throws(() => verifyReleaseInputs(paths, [...apps, apps[0]]), /missing or duplicate validator/);
});
