// Self-test for pkgs/id-explorer/platforms/e2e/run_e2e.mjs.
// Oracles: ORA-CLI-3352 (#3352 strict CLI argument contract) and
// ORA-CLI-ANTISKIP (fail-closed anti-skip / JSON report contract).

import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { oracleName, runCli } from "./helpers/env.mjs";
import { parseTapOutput, runE2eSuite } from "./run_e2e.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const RUNNER_PATH = path.join(HERE, "run_e2e.mjs");

function runRunner(args, opts = {}) {
  return runCli(process.execPath, [RUNNER_PATH, ...args], opts);
}

test(oracleName("ORA-CLI-3352", "--help prints usage to stdout and exits 0 with no side effects"), () => {
  const res = runRunner(["--help"]);
  assert.equal(res.status, 0);
  assert.match(res.stdout, /Usage:/);
  assert.match(res.stdout, /--tier <1\|2\|3\|4\|5\|all>/);
  assert.equal(res.stderr, "");
});

test(oracleName("ORA-CLI-3352", "rejects unknown flag (--bogus) with exit 2 naming offending arg"), () => {
  const res = runRunner(["--bogus"]);
  assert.equal(res.status, 2);
  assert.match(res.stderr, /--bogus/);
});

test(oracleName("ORA-CLI-3352", "rejects --help combined with unknown flag (--bogus) with exit 2"), () => {
  const res = runRunner(["--help", "--bogus"]);
  assert.equal(res.status, 2);
  assert.match(res.stderr, /--bogus/);
});

test(oracleName("ORA-CLI-3352", "rejects --opt=value syntax (--tier=1) with exit 2"), () => {
  const res = runRunner(["--tier=1"]);
  assert.equal(res.status, 2);
  assert.match(res.stderr, /--tier=1/);
});

test(oracleName("ORA-CLI-3352", "rejects missing required --tier option with exit 2"), () => {
  const res = runRunner([]);
  assert.equal(res.status, 2);
  assert.match(res.stderr, /--tier/);
});

test(oracleName("ORA-CLI-3352", "rejects invalid --tier value (6) with exit 2"), () => {
  const res = runRunner(["--tier", "6"]);
  assert.equal(res.status, 2);
  assert.match(res.stderr, /6/);
});

test(oracleName("ORA-CLI-3352", "rejects duplicate --tier option with exit 2"), () => {
  const res = runRunner(["--tier", "1", "--tier", "2"]);
  assert.equal(res.status, 2);
  assert.match(res.stderr, /duplicate/i);
});

test(oracleName("ORA-CLI-3352", "rejects stray positional argument with exit 2"), () => {
  const res = runRunner(["--tier", "1", "extra-positional"]);
  assert.equal(res.status, 2);
  assert.match(res.stderr, /extra-positional/);
});

test(oracleName("ORA-CLI-3352", "rejects missing --json value at EOF and flag-as-value (--json --tier 1) with exit 2"), () => {
  const eofRes = runRunner(["--tier", "1", "--json"]);
  assert.equal(eofRes.status, 2);
  assert.match(eofRes.stderr, /--json/);

  const flagAsVal = runRunner(["--json", "--tier", "1"]);
  assert.equal(flagAsVal.status, 2);
  assert.match(flagAsVal.stderr, /--json/);
});

test(oracleName("ORA-CLI-3352", "rejects nonexistent --repo-root before writing --json with exit 2"), () => {
  const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-runner-badroot-"));
  const jsonOut = path.join(tmpDir, "should-not-exist.json");
  try {
    const nonexistent = path.join(tmpDir, "does-not-exist");
    const res = runRunner(["--tier", "1", "--repo-root", nonexistent, "--json", jsonOut]);
    assert.equal(res.status, 2);
    assert.match(res.stderr, /--repo-root/);
    assert.throws(() => readFileSync(jsonOut, "utf8"), /ENOENT/);
  } finally {
    rmSync(tmpDir, { recursive: true, force: true });
  }
});

test(oracleName("ORA-CLI-ANTISKIP", "fails closed on skipped and todo tests and emits valid id.vm-e2e-report/v1 JSON"), async () => {
  const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-runner-antiskip-"));
  try {
    const fakeE2e = path.join(tmpDir, "e2e");
    const tier1 = path.join(fakeE2e, "tier1");
    mkdirSync(tier1, { recursive: true });
    writeFileSync(
      path.join(tier1, "01-pass.test.mjs"),
      [
        'import test from "node:test";',
        'import assert from "node:assert/strict";',
        'test("[ORA-CLI-ANTISKIP] passing leaf", () => { assert.equal(1 + 1, 2); });',
        'test("[ORA-CLI-ANTISKIP] skipped leaf", { skip: "must fail closed" }, () => {});',
        'test("[ORA-CLI-ANTISKIP] todo leaf", { todo: "must fail closed" }, () => {});',
      ].join("\n"),
      "utf8",
    );

    const report = await runE2eSuite({
      tier: "1",
      repoRoot: tmpDir,
      e2eDir: fakeE2e,
      quiet: true,
    });

    assert.equal(report.schema, "id.vm-e2e-report/v1");
    assert.equal(report.selectedTier, "1");
    assert.equal(report.exitCode, 1, "skip/todo MUST force exitCode 1");
    assert.equal(report.summary.total, 3);
    assert.equal(report.summary.passed, 1);
    assert.equal(report.summary.skipped, 1);
    assert.equal(report.summary.todo, 1);
    assert.equal(report.summary.failed, 0);
    assert.ok(report.failures.some((f) => f.kind === "skip"));
    assert.ok(report.failures.some((f) => f.kind === "todo"));
  } finally {
    rmSync(tmpDir, { recursive: true, force: true });
  }
});

test(oracleName("ORA-CLI-ANTISKIP", "returns exitCode 0 when all leaf tests pass and honors E2E_REPO_ROOT redirection"), async () => {
  const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-runner-green-"));
  try {
    const fakeE2e = path.join(tmpDir, "e2e");
    const tier2 = path.join(fakeE2e, "tier2");
    const targetRepo = path.join(tmpDir, "target-repo");
    mkdirSync(tier2, { recursive: true });
    mkdirSync(targetRepo, { recursive: true });
    writeFileSync(
      path.join(tier2, "01-env-check.test.mjs"),
      [
        'import test from "node:test";',
        'import assert from "node:assert/strict";',
        'test("[ORA-CLI-ANTISKIP] verifies E2E_REPO_ROOT", () => {',
        `  assert.equal(process.env.E2E_REPO_ROOT, ${JSON.stringify(targetRepo)});`,
        "});",
      ].join("\n"),
      "utf8",
    );

    const report = await runE2eSuite({
      tier: "2",
      repoRoot: targetRepo,
      e2eDir: fakeE2e,
      quiet: true,
    });

    assert.equal(report.schema, "id.vm-e2e-report/v1");
    assert.equal(report.repoRoot, targetRepo);
    assert.equal(report.exitCode, 0);
    assert.equal(report.summary.total, 1);
    assert.equal(report.summary.passed, 1);
    assert.equal(report.summary.failed, 0);
    assert.equal(report.summary.skipped, 0);
    assert.equal(report.summary.todo, 0);
    assert.equal(report.failures.length, 0);
  } finally {
    rmSync(tmpDir, { recursive: true, force: true });
  }
});

test(oracleName("ORA-CLI-ANTISKIP", "fails closed when selected tier directory has 0 test files or TAP reports process crash"), async () => {
  const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-runner-empty-"));
  try {
    const fakeE2e = path.join(tmpDir, "e2e");
    mkdirSync(path.join(fakeE2e, "tier3"), { recursive: true });
    const report = await runE2eSuite({
      tier: "3",
      repoRoot: tmpDir,
      e2eDir: fakeE2e,
      quiet: true,
    });
    assert.equal(report.exitCode, 1);
    assert.equal(report.summary.total, 0);
    assert.equal(report.summary.failed, 1);
    assert.match(report.failures[0].error, /0 \*\.test\.mjs/);

    const crashParsed = parseTapOutput("", {
      tier: "tier1",
      file: "broken.test.mjs",
      exitStatus: 1,
      stderr: "SyntaxError: Unexpected token",
    });
    assert.equal(crashParsed.failed, 1);
    assert.match(crashParsed.failures[0].error, /SyntaxError/);
  } finally {
    rmSync(tmpDir, { recursive: true, force: true });
  }
});

test(
  oracleName("ORA-CLI-ANTISKIP", "CLI --json <tmpPath> writes valid id.vm-e2e-report/v1 matching summary and tier totals"),
  { timeout: 180000 },
  () => {
    const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-runner-jsoncli-"));
    try {
      const outFile = path.join(tmpDir, "report.json");
      const res = runRunner(["--tier", "1", "--json", outFile], { timeoutMs: 150000 });
      assert.ok(
        res.status === 0 || res.status === 1,
        `expected exit 0 or 1, got ${res.status} (signal=${res.signal} error=${res.error?.code ?? "none"})`,
      );
      const parsed = JSON.parse(readFileSync(outFile, "utf8"));
      assert.equal(parsed.schema, "id.vm-e2e-report/v1");
      assert.equal(parsed.selectedTier, "1");
      assert.equal(parsed.exitCode, res.status);
      assert.ok(parsed.summary.total > 0);
      assert.equal(parsed.summary.total, parsed.tiers.tier1.total);
      assert.equal(parsed.summary.passed, parsed.tiers.tier1.passed);
      assert.equal(parsed.summary.failed, parsed.tiers.tier1.failed);
      assert.equal(parsed.summary.skipped, 0);
      assert.equal(parsed.summary.todo, 0);
    } finally {
      rmSync(tmpDir, { recursive: true, force: true });
    }
  },
);

test(oracleName("ORA-CLI-3352", "rejects combining --help with --tier, --json, or --repo-root with exit 2 before side effects"), () => {
  const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-runner-helpcombo-"));
  const jsonOut = path.join(tmpDir, "should-not-exist.json");
  try {
    for (const args of [
      ["--tier", "1", "--help"],
      ["--tier", "1", "--json", jsonOut, "--help"],
      ["--repo-root", "/tmp/does-not-exist-xyz", "--help"],
      ["--help", "--repo-root", "/tmp/does-not-exist-xyz"],
    ]) {
      const res = runRunner(args);
      assert.equal(res.status, 2, `expected exit 2 for ${args.join(" ")}, got ${res.status}`);
      assert.match(res.stderr, /--help/);
      assert.throws(() => readFileSync(jsonOut, "utf8"), /ENOENT/);
    }
  } finally {
    rmSync(tmpDir, { recursive: true, force: true });
  }
});

test(oracleName("ORA-CLI-3352", "rejects --json pointing to an existing directory or through a regular-file parent with exit 2 before running tests"), () => {
  const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-runner-jsondir-"));
  try {
    const existingDir = path.join(tmpDir, "existing-dir");
    mkdirSync(existingDir, { recursive: true });
    const dirRes = runRunner(["--tier", "1", "--json", existingDir]);
    assert.equal(dirRes.status, 2, `expected exit 2 for --json <dir>, got ${dirRes.status}`);
    assert.match(dirRes.stderr, /not a directory|directory/i);

    const regularFile = path.join(tmpDir, "not-a-dir");
    writeFileSync(regularFile, "hello", "utf8");
    const fileParentRes = runRunner(["--tier", "1", "--json", path.join(regularFile, "report.json")]);
    assert.equal(fileParentRes.status, 2, `expected exit 2 for --json <file>/report.json, got ${fileParentRes.status}`);
    assert.match(fileParentRes.stderr, /not a directory/i);
  } finally {
    rmSync(tmpDir, { recursive: true, force: true });
  }
});

test(oracleName("ORA-CLI-ANTISKIP", "fails closed on describe.skip, describe({skip}), suite.skip, nested describe.skip, and describe.todo"), async () => {
  const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-runner-suiteskip-"));
  try {
    const cases = [
      {
        name: "describe-skip",
        expectedKind: "skip",
        code: [
          'import { describe, it } from "node:test";',
          'describe("ok", () => { it("a", () => {}); });',
          'describe.skip("skipped_suite", () => { it("b", () => { throw new Error("boom"); }); });',
        ].join("\n"),
      },
      {
        name: "describe-opt-skip",
        expectedKind: "skip",
        code: [
          'import { describe, it } from "node:test";',
          'describe("ok", () => { it("a", () => {}); });',
          'describe("skipped_opt", { skip: "deferred" }, () => { it("b", () => {}); });',
        ].join("\n"),
      },
      {
        name: "suite-skip",
        expectedKind: "skip",
        code: [
          'import { suite, it } from "node:test";',
          'suite("ok", () => { it("a", () => {}); });',
          'suite.skip("skipped_suite_alias", () => { it("b", () => {}); });',
        ].join("\n"),
      },
      {
        name: "nested-describe-skip",
        expectedKind: "skip",
        code: [
          'import { describe, it } from "node:test";',
          'describe("outer", () => {',
          '  it("a", () => {});',
          '  describe.skip("inner_skip", () => { it("b", () => {}); });',
          '});',
        ].join("\n"),
      },
      {
        name: "describe-empty-todo",
        expectedKind: "todo",
        code: [
          'import { describe, it } from "node:test";',
          'describe("ok", () => { it("a", () => {}); });',
          'describe.todo("empty_todo_suite", () => {});',
        ].join("\n"),
      },
    ];

    for (const item of cases) {
      const fakeE2e = path.join(tmpDir, item.name);
      const tier1 = path.join(fakeE2e, "tier1");
      mkdirSync(tier1, { recursive: true });
      writeFileSync(path.join(tier1, "01-case.test.mjs"), item.code, "utf8");

      const report = await runE2eSuite({
        tier: "1",
        repoRoot: tmpDir,
        e2eDir: fakeE2e,
        quiet: true,
      });

      assert.equal(report.exitCode, 1, `${item.name}: MUST fail closed with exitCode 1`);
      if (item.expectedKind === "skip") {
        assert.ok(report.summary.skipped >= 1, `${item.name}: expected skipped >= 1`);
      } else {
        assert.ok(report.summary.todo >= 1, `${item.name}: expected todo >= 1`);
      }
      assert.ok(
        report.failures.some((f) => f.kind === item.expectedKind),
        `${item.name}: expected failure entry with kind '${item.expectedKind}'`,
      );
    }
  } finally {
    rmSync(tmpDir, { recursive: true, force: true });
  }
});

test(oracleName("ORA-CLI-ANTISKIP", "fails closed on throwing suite after() and before() hooks with true root-cause error message"), async () => {
  const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-runner-hooks-"));
  try {
    // after() throws inside describe()
    const afterE2e = path.join(tmpDir, "after");
    mkdirSync(path.join(afterE2e, "tier1"), { recursive: true });
    writeFileSync(
      path.join(afterE2e, "tier1/01-after.test.mjs"),
      [
        'import { describe, it, after } from "node:test";',
        'describe("cleanup_suite", () => {',
        '  after(() => { throw new Error("after cleanup boom"); });',
        '  it("passing_leaf", () => {});',
        '});',
      ].join("\n"),
      "utf8",
    );
    const afterRep = await runE2eSuite({ tier: "1", repoRoot: tmpDir, e2eDir: afterE2e, quiet: true });
    assert.equal(afterRep.exitCode, 1, "throwing after() hook MUST fail closed");
    assert.equal(afterRep.summary.passed, 1);
    assert.equal(afterRep.summary.failed, 1);
    assert.ok(
      afterRep.failures.some((f) => f.kind === "fail" && /after cleanup boom/.test(f.error)),
      `expected root-cause error 'after cleanup boom', got: ${JSON.stringify(afterRep.failures)}`,
    );

    // before() throws inside describe()
    const beforeE2e = path.join(tmpDir, "before");
    mkdirSync(path.join(beforeE2e, "tier1"), { recursive: true });
    writeFileSync(
      path.join(beforeE2e, "tier1/01-before.test.mjs"),
      [
        'import { describe, it, before } from "node:test";',
        'describe("setup_suite", () => {',
        '  before(() => { throw new Error("before setup boom"); });',
        '  it("blocked_leaf", () => {});',
        '});',
      ].join("\n"),
      "utf8",
    );
    const beforeRep = await runE2eSuite({ tier: "1", repoRoot: tmpDir, e2eDir: beforeE2e, quiet: true });
    assert.equal(beforeRep.exitCode, 1, "throwing before() hook MUST fail closed");
    assert.ok(beforeRep.summary.failed >= 1);
    assert.ok(
      beforeRep.failures.some((f) => f.kind === "fail" && /before setup boom/.test(f.error)),
      `expected root-cause error 'before setup boom', got: ${JSON.stringify(beforeRep.failures)}`,
    );
  } finally {
    rmSync(tmpDir, { recursive: true, force: true });
  }
});

test(oracleName("ORA-CLI-ANTISKIP", "nested t.test() counts leaf tests accurately without double-counting parent containers or subtestsFailed"), async () => {
  const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-runner-nested-"));
  try {
    // Passing nested t.test(): 1 parent + 2 leaves => total=2, passed=2
    const passE2e = path.join(tmpDir, "nested-pass");
    mkdirSync(path.join(passE2e, "tier1"), { recursive: true });
    writeFileSync(
      path.join(passE2e, "tier1/01-nested-pass.test.mjs"),
      [
        'import test from "node:test";',
        'test("parent", async (t) => {',
        '  await t.test("c1", () => {});',
        '  await t.test("c2", () => {});',
        '});',
      ].join("\n"),
      "utf8",
    );
    const passRep = await runE2eSuite({ tier: "1", repoRoot: tmpDir, e2eDir: passE2e, quiet: true });
    assert.equal(passRep.exitCode, 0);
    assert.equal(passRep.summary.total, 2, "must count 2 leaves, not 3");
    assert.equal(passRep.summary.passed, 2);
    assert.equal(passRep.summary.failed, 0);
    assert.equal(passRep.failures.length, 0);

    // 1 passing leaf + 1 failing leaf => total=2, passed=1, failed=1, 1 failure entry (c2 only)
    const failE2e = path.join(tmpDir, "nested-fail");
    mkdirSync(path.join(failE2e, "tier1"), { recursive: true });
    writeFileSync(
      path.join(failE2e, "tier1/01-nested-fail.test.mjs"),
      [
        'import test from "node:test";',
        'test("parent", async (t) => {',
        '  await t.test("c1", () => {});',
        '  await t.test("c2", () => { throw new Error("c2 boom"); });',
        '});',
      ].join("\n"),
      "utf8",
    );
    const failRep = await runE2eSuite({ tier: "1", repoRoot: tmpDir, e2eDir: failE2e, quiet: true });
    assert.equal(failRep.exitCode, 1);
    assert.equal(failRep.summary.total, 2, "must count 2 leaves, not 3");
    assert.equal(failRep.summary.passed, 1);
    assert.equal(failRep.summary.failed, 1);
    assert.equal(failRep.failures.length, 1, "must not double-count parent subtestsFailed");
    assert.equal(failRep.failures[0].name, "c2");
    assert.match(failRep.failures[0].error, /c2 boom/);
  } finally {
    rmSync(tmpDir, { recursive: true, force: true });
  }
});

test(oracleName("ORA-CLI-ANTISKIP", "per-file zero-test fail-closed guard fails overall exitCode even when a sibling file passes"), async () => {
  const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-runner-emptyfile-"));
  try {
    const fakeE2e = path.join(tmpDir, "e2e");
    const tier1 = path.join(fakeE2e, "tier1");
    mkdirSync(tier1, { recursive: true });
    writeFileSync(
      path.join(tier1, "01-passing.test.mjs"),
      'import test from "node:test";\ntest("[ORA-CLI-ANTISKIP] passes", () => {});\n',
      "utf8",
    );
    writeFileSync(
      path.join(tier1, "02-empty-suite.test.mjs"),
      'import { describe } from "node:test";\ndescribe("empty", () => {});\n',
      "utf8",
    );
    writeFileSync(
      path.join(tier1, "03-no-tests.test.mjs"),
      "// intentionally registers zero tests\n",
      "utf8",
    );

    const report = await runE2eSuite({
      tier: "1",
      repoRoot: tmpDir,
      e2eDir: fakeE2e,
      quiet: true,
    });

    assert.equal(report.exitCode, 1, "empty test files MUST force exitCode 1");
    assert.equal(report.summary.total, 1);
    assert.equal(report.summary.passed, 1);
    assert.equal(report.summary.failed, 2);
    const emptyFailures = report.failures.filter((f) => f.kind === "empty");
    assert.equal(emptyFailures.length, 2);
    assert.ok(emptyFailures.some((f) => f.file === "02-empty-suite.test.mjs"));
    assert.ok(emptyFailures.some((f) => f.file === "03-no-tests.test.mjs"));
  } finally {
    rmSync(tmpDir, { recursive: true, force: true });
  }
});
