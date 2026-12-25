// Every test file runs in `npm test`, which is what the deploy and the
// nightly workflow run. The list in package.json is written by hand,
// and 50 files had been added to test/ without it, 13 of them failing
// with nobody seeing (#31436, #31589). Oracle: the directory listing
// against the script's own arguments.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";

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

test("every test file is in npm test", () => {
  const inScript = listed();
  const missing = onDisk().filter((file) => !inScript.has(file));
  assert.deepEqual(missing, [], "add these to the test script in package.json");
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
