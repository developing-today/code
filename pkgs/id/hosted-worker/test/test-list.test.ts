// Every test file runs in `npm test`, which is what the deploy and the
// nightly workflow run. The list in package.json is written by hand,
// and 50 files had been added to test/ without it, 13 of them failing
// with nobody seeing (#31436 was one). Oracle: the directory listing
// against the script's own arguments.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";

/** Files that fail today and are left out until fixed. Each one fixed
 * moves into the package.json list and off this one; nothing new may
 * be added here. */
const FAILING_UNLISTED = new Set([
  "test/blob-holder-scale-0243z.test.ts",
  "test/export-scale.test.ts",
  "test/initial-binding-route-scale-0243z.test.ts",
  "test/log-routes-scale-0243z.test.ts",
  "test/migration-snapshot-scale-0200z.test.ts",
  "test/object-plane-r2-scale-0456z.test.ts",
  "test/persistent-account-directory-scale-0456z.test.ts",
  "test/provisioning-surface-scale-0243z.test.ts",
  "test/publish-index-scale-2202z.test.ts",
  "test/range-scale-0426z.test.ts",
  "test/references-scale-0043z.test.ts",
  "test/tenant-ops-scale-0456z.test.ts",
  "test/tenant-worker-upload-scale-0426z.test.ts",
]);

const listed = (): Set<string> => {
  const pkg = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8")) as {
    scripts: { test: string };
  };
  return new Set(pkg.scripts.test.split(/\s+/).filter((arg) => arg.startsWith("test/")));
};

const onDisk = (): string[] =>
  readdirSync(new URL(".", import.meta.url))
    .filter((name) => name.endsWith(".test.ts"))
    .map((name) => `test/${name}`)
    .sort();

test("every test file is in npm test, or on the failing list", () => {
  const inScript = listed();
  const missing = onDisk().filter((file) => !inScript.has(file) && !FAILING_UNLISTED.has(file));
  assert.deepEqual(missing, [], "add these to the test script in package.json");
});

test("the failing list holds only files that exist and are still left out", () => {
  const inScript = listed();
  const files = new Set(onDisk());
  for (const file of FAILING_UNLISTED) {
    assert.ok(files.has(file), `${file} is gone: take it off the failing list`);
    assert.ok(!inScript.has(file), `${file} now runs: take it off the failing list`);
  }
});

test("the test script names no file twice and none that is missing", () => {
  const pkg = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8")) as {
    scripts: { test: string };
  };
  const args = pkg.scripts.test.split(/\s+/).filter((arg) => arg.startsWith("test/"));
  assert.equal(new Set(args).size, args.length, "a file is listed twice");
  const files = new Set(onDisk());
  assert.deepEqual(
    args.filter((arg) => !files.has(arg)),
    [],
    "the script names files that do not exist",
  );
});
