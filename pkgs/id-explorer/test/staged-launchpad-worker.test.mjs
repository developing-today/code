import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

test("oracle: staged workerd requires all release Wasm imports and unambiguous catalog pins", async () => {
  const { declaredReleaseInputs, verifyReleaseInputs } = await import("./staged-launchpad-worker.mjs");
  const code = readFileSync(new URL("../src/realms-release.ts", import.meta.url), "utf8");
  const paths = await declaredReleaseInputs(code);
  const apps = paths.filter(name => name.startsWith("built/try/player/apps/"))
    .map(name => ({ id: name.split("/").pop().replace("-web.wasm", ""), wasmSha256: "ab".repeat(32) }));
  assert.equal(verifyReleaseInputs(paths, apps).size, 30);
  const duplicate = await declaredReleaseInputs(code + '\nimport extra from "../built/try/live/driftline.wasm";');
  assert.equal(duplicate.length, paths.length + 1);
  assert.throws(() => verifyReleaseInputs(duplicate, apps), /inventory/);
  assert.throws(() => verifyReleaseInputs(paths, {}), /catalog must be an array/);
  assert.throws(() => verifyReleaseInputs(paths.slice(1), apps), /inventory/);
  assert.throws(() => verifyReleaseInputs([...paths.slice(1), paths[1]], apps), /inventory/);
  assert.throws(() => verifyReleaseInputs(paths, apps.slice(1)), /missing or duplicate validator/);
  assert.throws(() => verifyReleaseInputs(paths, [...apps, apps[0]]), /missing or duplicate validator/);
});
