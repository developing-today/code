// Regression guard for #31436, #31589 and #32027. Check both the
// production inventory and the command that the workflows actually run.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { testFiles } from "../scripts/test-files.mjs";

const root = fileURLToPath(new URL("../", import.meta.url));

test("npm test discovers exactly the sorted top-level suite, once per file", () => {
  const pkg = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));
  assert.equal(pkg.scripts.test, "node scripts/run-tests.mjs");
  const expected = readdirSync(join(root, "test"))
    .filter((name) => name.endsWith(".test.ts"))
    .map((name) => "test/" + name)
    .sort();
  assert.deepEqual(testFiles(root), expected);
});

test("the runner rejects an empty suite and propagates a newly added failure", (t) => {
  const cwd = mkdtempSync(join(tmpdir(), "hosted worker tests-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  mkdirSync(join(cwd, "test"));
  const env = { ...process.env };
  // The fixture invokes a separate top-level Node test runner.
  delete env.NODE_TEST_CONTEXT;
  const run = () => {
    const result = spawnSync(process.execPath, [join(root, "scripts/run-tests.mjs")], {
      cwd,
      env,
      encoding: "utf8",
      timeout: 30000,
    });
    assert.ifError(result.error);
    assert.equal(result.signal, null);
    return { status: result.status, output: result.stdout + result.stderr };
  };
  const empty = run();
  assert.equal(empty.status, 1);
  assert.match(empty.output, /No test\/\*\.test\.ts/);
  writeFileSync(join(cwd, "test", "ignored.ts"), 'throw new Error("helper was run")');
  writeFileSync(join(cwd, "test", "existing.test.ts"), "const ok: boolean = true;");
  const passing = run();
  assert.equal(passing.status, 0, passing.output);
  writeFileSync(join(cwd, "test", "new suite.test.ts"), 'throw new Error("new suite ran")');
  const failing = run();
  assert.equal(failing.status, 1);
  assert.match(failing.output, /new suite ran/);
});
