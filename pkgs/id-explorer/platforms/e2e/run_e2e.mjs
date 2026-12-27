#!/usr/bin/env node
/**
 * Epic #31813 Opaque-Box E2E Test Suite Runner.
 *
 * Operator Script Argument Contract (#3352):
 *   Every CLI argument is declared below and validated strictly BEFORE any
 *   filesystem discovery, test execution, subprocess spawn, or report write.
 *
 * Usage:
 *   node pkgs/id-explorer/platforms/e2e/run_e2e.mjs --tier <1|2|3|4|5|all> [--json <path>] [--repo-root <path>]
 *   node pkgs/id-explorer/platforms/e2e/run_e2e.mjs --help
 *
 * Options:
 *   --tier <1|2|3|4|5|all>   Required (unless --help). Selects tier(s) to execute.
 *   --json <path>          Optional. Writes structured id.vm-e2e-report/v1 JSON summary.
 *   --repo-root <path>     Optional. Target repository root (must exist and be a directory).
 *                          Defaults to this runner's enclosing repository root.
 *   --help                 Standalone boolean flag. Prints usage to stdout and exits 0.
 *
 * Strict #3352 Refusals (exit code 2 before any side effects):
 *   - Any unknown or abbreviated flag (e.g. --bogus, -t, -h)
 *   - Any --opt=value syntax (must pass separate value token: --opt value)
 *   - Any duplicate flag or option
 *   - Any stray positional argument
 *   - Any missing, empty, whitespace-only, or '-'-prefixed option value
 *   - Combining --help with --tier, --json, or --repo-root
 *   - Any --tier value outside {1, 2, 3, 4, 5, all}
 *   - Missing --tier when --help is not passed
 *   - Nonexistent or non-directory --repo-root path
 *   - --json pointing to an existing directory or through a non-directory parent path
 *
 * Exit Codes:
 *   0  100% pass: total > 0 && failed === 0 && skipped === 0 && todo === 0 && cancelled === 0
 *   1  Any test failure, skip, todo, cancellation, empty selected tier, or runtime error
 *   2  CLI usage error (#3352)
 */

import { spawn } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  realpathSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SELF_PATH = fileURLToPath(import.meta.url);
const E2E_DIR = path.dirname(SELF_PATH);
const DEFAULT_REPO_ROOT = path.resolve(E2E_DIR, "../../../..");

const ALLOWED_TIERS = new Set(["1", "2", "3", "4", "5", "all"]);
const VALUE_OPTIONS = new Set(["--tier", "--json", "--repo-root"]);

export class UsageError extends Error {
  constructor(message) {
    super(message);
    this.name = "UsageError";
  }
}

export function formatUsage() {
  return [
    "Usage:",
    "  node pkgs/id-explorer/platforms/e2e/run_e2e.mjs --tier <1|2|3|4|5|all> [--json <path>] [--repo-root <path>]",
    "  node pkgs/id-explorer/platforms/e2e/run_e2e.mjs --help",
    "",
    "Options:",
    "  --tier <1|2|3|4|5|all>  Required unless --help. Tier to execute.",
    "  --json <path>         Write structured id.vm-e2e-report/v1 JSON report.",
    "  --repo-root <path>    Target repository root (existing directory).",
    "  --help                Show this usage message and exit 0.",
    "",
    "Exit codes:",
    "  0  All tests passed (total > 0, failed == 0, skipped == 0, todo == 0)",
    "  1  Test failure, skip, todo, cancellation, or empty tier",
    "  2  CLI usage error (#3352)",
    "",
  ].join("\n");
}

/**
 * Strictly parse CLI arguments per #3352 before any side effects.
 */
export function parseCliArgs(argv) {
  if (!Array.isArray(argv)) {
    throw new UsageError("argv must be an array of strings");
  }
  const seen = new Set();
  const opts = {
    help: false,
    tier: null,
    jsonPath: null,
    repoRoot: DEFAULT_REPO_ROOT,
    repoRootExplicit: false,
  };

  for (let i = 0; i < argv.length; i += 1) {
    const token = argv[i];
    if (typeof token !== "string" || token.length === 0) {
      throw new UsageError(`empty argument at position ${i + 1}`);
    }
    if (token.startsWith("--") && token.includes("=")) {
      throw new UsageError(
        `unsupported '--opt=value' syntax for '${token}'; pass option and value as separate tokens`,
      );
    }
    if (!token.startsWith("-")) {
      throw new UsageError(`unexpected positional argument: '${token}'`);
    }
    if (token === "--help") {
      if (seen.has("--help")) {
        throw new UsageError("duplicate flag: '--help'");
      }
      seen.add("--help");
      opts.help = true;
      continue;
    }
    if (!VALUE_OPTIONS.has(token)) {
      throw new UsageError(`unknown flag: '${token}'`);
    }
    if (seen.has(token)) {
      throw new UsageError(`duplicate option: '${token}'`);
    }
    seen.add(token);

    if (i + 1 >= argv.length) {
      throw new UsageError(`missing value for option '${token}'`);
    }
    const val = argv[i + 1];
    i += 1;
    if (typeof val !== "string" || val.trim().length === 0 || val.startsWith("-")) {
      throw new UsageError(`invalid or missing value '${String(val)}' for option '${token}'`);
    }

    if (token === "--tier") {
      if (!ALLOWED_TIERS.has(val)) {
        throw new UsageError(
          `invalid --tier '${val}' (allowed: 1, 2, 3, 4, 5, all)`,
        );
      }
      opts.tier = val;
    } else if (token === "--json") {
      opts.jsonPath = val;
    } else if (token === "--repo-root") {
      opts.repoRoot = path.resolve(val);
      opts.repoRootExplicit = true;
    }
  }

  if (opts.help) {
    if (opts.tier !== null || opts.jsonPath !== null || opts.repoRootExplicit) {
      throw new UsageError(
        "'--help' is standalone and cannot be combined with '--tier', '--json', or '--repo-root'",
      );
    }
    return opts;
  }

  if (!opts.tier) {
    throw new UsageError("missing required option '--tier <1|2|3|4|5|all>'");
  }

  if (!existsSync(opts.repoRoot)) {
    throw new UsageError(`--repo-root does not exist: '${opts.repoRoot}'`);
  }
  let st;
  try {
    st = statSync(opts.repoRoot);
  } catch {
    throw new UsageError(`--repo-root is not readable: '${opts.repoRoot}'`);
  }
  if (!st.isDirectory()) {
    throw new UsageError(`--repo-root is not a directory: '${opts.repoRoot}'`);
  }

  if (opts.jsonPath !== null) {
    const resolvedJson = path.resolve(opts.jsonPath);
    if (existsSync(resolvedJson)) {
      let jst;
      try {
        jst = statSync(resolvedJson);
      } catch {
        throw new UsageError(`--json path is not accessible: '${opts.jsonPath}'`);
      }
      if (jst.isDirectory()) {
        throw new UsageError(`--json path must be a file, not a directory: '${opts.jsonPath}'`);
      }
    } else {
      let parent = path.dirname(resolvedJson);
      while (parent && parent !== path.dirname(parent)) {
        if (existsSync(parent)) {
          let pst;
          try {
            pst = statSync(parent);
          } catch {
            throw new UsageError(`--json parent directory is not accessible: '${parent}'`);
          }
          if (!pst.isDirectory()) {
            throw new UsageError(
              `--json parent path is not a directory: '${parent}' (from '${opts.jsonPath}')`,
            );
          }
          break;
        }
        parent = path.dirname(parent);
      }
    }
  }

  return opts;
}

/**
 * Parse Node 22 `node --test --test-reporter=tap` output into structured leaf counts and failures.
 *
 * Fail-closed guarantees:
 * - Captures `# SKIP` and `# TODO` directives on BOTH leaf tests AND `type: 'suite'` entries
 *   (`describe.skip`, `suite.skip`, nested `describe.skip`, `describe.todo`).
 * - Captures `not ok` suite failures whose `failureType !== 'subtestsFailed'` (e.g., `hookFailed`
 *   when `before()` / `after()` throws inside `describe()`).
 * - Counts only leaf tests for nested `t.test()` hierarchies (excluding parent container wrappers
 *   and suppressing duplicate `failureType: 'subtestsFailed'` parent failures, while preserving
 *   real parent-body exceptions).
 * - Fails closed when a test file executes 0 tests (or only Node's synthetic empty-file pass).
 */
export function parseTapOutput(tapText, { tier, file, absFile = null, exitStatus, stderr }) {
  const lines = String(tapText || "").split(/\r?\n/);

  const summary = {
    total: null,
    passed: null,
    failed: null,
    cancelled: null,
    skipped: null,
    todo: null,
  };

  let sawAnyTapEntry = false;
  let leafTotal = 0;
  let leafPassed = 0;
  let leafFailed = 0;
  let leafCancelled = 0;
  let leafSkipped = 0;
  let leafTodo = 0;
  const hasChildrenAtDepth = new Set();
  const failures = [];

  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i];

    // Trailing authoritative Node test summary directives (unindented).
    const mTests = /^# tests (\d+)$/.exec(line);
    if (mTests) { summary.total = Number(mTests[1]); continue; }
    const mPass = /^# pass (\d+)$/.exec(line);
    if (mPass) { summary.passed = Number(mPass[1]); continue; }
    const mFail = /^# fail (\d+)$/.exec(line);
    if (mFail) { summary.failed = Number(mFail[1]); continue; }
    const mCancel = /^# cancelled (\d+)$/.exec(line);
    if (mCancel) { summary.cancelled = Number(mCancel[1]); continue; }
    const mSkip = /^# skipped (\d+)$/.exec(line);
    if (mSkip) { summary.skipped = Number(mSkip[1]); continue; }
    const mTodo = /^# todo (\d+)$/.exec(line);
    if (mTodo) { summary.todo = Number(mTodo[1]); continue; }

    // Capture individual test/suite result lines (including indented subtests).
    const testMatch = /^(\s*)(not ok|ok)\s+\d+\s+-\s+(.*)$/.exec(line);
    if (!testMatch) continue;
    sawAnyTapEntry = true;

    const indent = testMatch[1];
    const depth = indent.length;
    const outcome = testMatch[2];
    const rest = testMatch[3];

    const isContainer = hasChildrenAtDepth.has(depth);
    hasChildrenAtDepth.delete(depth);
    if (depth >= 4) {
      hasChildrenAtDepth.add(depth - 4);
    }

    // Inspect optional YAML diagnostic block immediately following this line.
    let yamlType = null;
    let failureType = null;
    const errorLines = [];
    const yamlPrefix = `${indent}  `;
    const yamlContPrefix = `${indent}    `;
    if (i + 1 < lines.length && lines[i + 1] === `${yamlPrefix}---`) {
      let j = i + 2;
      let capturingError = false;
      while (j < lines.length && lines[j] !== `${yamlPrefix}...`) {
        const yLine = lines[j];
        if (yLine.startsWith(yamlPrefix)) {
          const content = yLine.slice(yamlPrefix.length);
          const typeMatch = /^type:\s*['"]?([\w-]+)['"]?/.exec(content);
          if (typeMatch) yamlType = typeMatch[1];
          const ftMatch = /^failureType:\s*['"]?([\w-]+)['"]?/.exec(content);
          if (ftMatch) failureType = ftMatch[1];
          const errMatch = /^error:\s*(.*)$/.exec(content);
          if (errMatch) {
            errorLines.push(errMatch[1]);
            capturingError = true;
          } else if (capturingError && yLine.startsWith(yamlContPrefix)) {
            errorLines.push(yLine.trim());
          } else if (capturingError && /^[a-zA-Z0-9_]+:/.test(content)) {
            capturingError = false;
          }
        }
        j += 1;
      }
      i = j;
    }

    const directiveMatch = /^(.*?)\s+#\s+(SKIP|TODO)(?:\s+(.*))?$/i.exec(rest);

    // 1. Suite entries (`describe` / `suite`): check SKIP/TODO and non-subtestsFailed hook/suite errors FIRST.
    if (yamlType === "suite") {
      if (directiveMatch) {
        const kind = directiveMatch[2].toLowerCase();
        const reason = directiveMatch[3] ? `: ${directiveMatch[3].trim()}` : "";
        if (!isContainer) {
          if (kind === "skip") leafSkipped += 1;
          else leafTodo += 1;
          failures.push({
            tier,
            file,
            name: directiveMatch[1].trim(),
            kind,
            error: `Forbidden ${kind.toUpperCase()} suite${reason}`,
          });
        } else if (kind === "skip" && leafSkipped === 0) {
          leafSkipped += 1;
          failures.push({
            tier,
            file,
            name: directiveMatch[1].trim(),
            kind,
            error: `Forbidden SKIP suite${reason}`,
          });
        } else if (kind === "todo" && leafTodo === 0) {
          leafTodo += 1;
          failures.push({
            tier,
            file,
            name: directiveMatch[1].trim(),
            kind,
            error: `Forbidden TODO suite${reason}`,
          });
        }
        continue;
      }

      if (outcome === "not ok" && failureType !== "subtestsFailed") {
        leafFailed += 1;
        failures.push({
          tier,
          file,
          name: rest.trim(),
          kind: "fail",
          error: errorLines.join(" ").trim() || `Suite failed (${failureType || "unknown"})`,
        });
      }
      continue;
    }

    // 2. Parent container tests (`test("parent", async (t) => { await t.test(...) })`):
    // do not double-count passing containers or `subtestsFailed` wrappers, but still fail closed
    // on parent-level SKIP/TODO directives or parent-body/hook exceptions.
    if (isContainer) {
      if (directiveMatch) {
        const kind = directiveMatch[2].toLowerCase();
        const reason = directiveMatch[3] ? `: ${directiveMatch[3].trim()}` : "";
        if (kind === "skip" && leafSkipped === 0) leafSkipped += 1;
        if (kind === "todo" && leafTodo === 0) leafTodo += 1;
        failures.push({
          tier,
          file,
          name: directiveMatch[1].trim(),
          kind,
          error: `Forbidden ${kind.toUpperCase()} test${reason}`,
        });
      } else if (outcome === "not ok" && failureType !== "subtestsFailed") {
        leafFailed += 1;
        failures.push({
          tier,
          file,
          name: rest.trim(),
          kind: "fail",
          error: errorLines.join(" ").trim() || "Parent test failed",
        });
      }
      continue;
    }

    // Ignore Node 22's synthetic empty-file pass (`ok 1 - <absFile>`) so zero-test files fail closed.
    if (
      outcome === "ok" &&
      !directiveMatch &&
      absFile &&
      rest.trim() === absFile
    ) {
      continue;
    }

    // 3. True leaf test entry.
    leafTotal += 1;
    if (directiveMatch) {
      const kind = directiveMatch[2].toLowerCase();
      if (kind === "skip") leafSkipped += 1;
      else leafTodo += 1;
      failures.push({
        tier,
        file,
        name: directiveMatch[1].trim(),
        kind,
        error: `Forbidden ${kind.toUpperCase()} test${directiveMatch[3] ? `: ${directiveMatch[3].trim()}` : ""}`,
      });
      continue;
    }

    if (outcome === "not ok") {
      if (failureType === "cancelledByParent" || failureType === "cancelled") {
        leafCancelled += 1;
        failures.push({
          tier,
          file,
          name: rest.trim(),
          kind: "cancelled",
          error: errorLines.join(" ").trim() || "Test was cancelled",
        });
      } else {
        leafFailed += 1;
        failures.push({
          tier,
          file,
          name: rest.trim(),
          kind: "fail",
          error: errorLines.join(" ").trim() || "Test assertion failed",
        });
      }
      continue;
    }

    leafPassed += 1;
  }

  let total = sawAnyTapEntry ? leafTotal : (summary.total ?? 0);
  let passed = sawAnyTapEntry ? leafPassed : (summary.passed ?? 0);
  let failed = sawAnyTapEntry ? leafFailed : (summary.failed ?? 0);
  let cancelled = sawAnyTapEntry
    ? Math.max(leafCancelled, summary.cancelled ?? 0)
    : (summary.cancelled ?? 0);
  let skipped = sawAnyTapEntry
    ? Math.max(leafSkipped, summary.skipped ?? 0)
    : (summary.skipped ?? 0);
  let todo = sawAnyTapEntry
    ? Math.max(leafTodo, summary.todo ?? 0)
    : (summary.todo ?? 0);

  // Fail closed if Node exited non-zero without reporting a failure in TAP (e.g., syntax/import error).
  if (exitStatus !== 0 && failed === 0 && cancelled === 0) {
    failed = 1;
    failures.push({
      tier,
      file,
      name: `${file} (process exit ${exitStatus})`,
      kind: "error",
      error: (stderr || tapText || `node test exited with status ${exitStatus}`).trim().slice(0, 600),
    });
  }

  // Fail closed if Node exited 0 without emitting the authoritative '# tests <N>' completion trailer
  // (e.g., process.exit(0) terminated mid-suite before remaining tests executed).
  if (exitStatus === 0 && summary.total === null && total > 0) {
    failed = Math.max(failed, 1);
    failures.push({
      tier,
      file,
      name: "<incomplete-tap>",
      kind: "error",
      error: "Incomplete TAP stream (missing '# tests <N>' summary trailer)",
    });
  }

  // Per-file zero-test fail-closed guard so per-file [FAIL] and overall exitCode never diverge.
  if (total === 0 && failed === 0 && skipped === 0 && todo === 0 && cancelled === 0) {
    failed = 1;
    failures.push({
      tier,
      file,
      name: file,
      kind: "empty",
      error: "test file executed 0 tests",
    });
  }

  return {
    total,
    passed,
    failed,
    cancelled,
    skipped,
    todo,
    failures,
  };
}

const MAX_CHILD_OUTPUT_BYTES = 32 * 1024 * 1024;
const CHILD_KILL_GRACE_MS = 4500;

function isProcessGroupAlive(pid) {
  if (typeof pid !== "number" || pid <= 0) return false;
  try {
    process.kill(process.platform !== "win32" ? -pid : pid, 0);
    return true;
  } catch (err) {
    return err?.code === "EPERM";
  }
}

function sendSignalToProcessGroup(pid, sig) {
  if (typeof pid !== "number" || pid <= 0) return;
  if (process.platform !== "win32") {
    try {
      process.kill(-pid, sig);
      return;
    } catch (err) {
      if (err?.code === "ESRCH") return;
    }
  }
  try {
    process.kill(pid, sig);
  } catch {
    // Process already exited.
  }
}

async function terminateProcessGroup(pid, graceMs = CHILD_KILL_GRACE_MS) {
  if (typeof pid !== "number" || pid <= 0) return;
  // Phase 1: Signal the direct node test child first so it forwards SIGTERM cleanly to
  // the test worker (allowing Playwright browser.close() and build teardown to remove temp dirs
  // without raw-killing Chromium mid-cleanup).
  try {
    process.kill(pid, "SIGTERM");
  } catch {
    // Leader already exited.
  }
  const phase1Ms = Math.min(3000, Math.floor(graceMs * 0.7));
  const phase1Deadline = Date.now() + phase1Ms;
  while (Date.now() < phase1Deadline && isProcessGroupAlive(pid)) {
    await new Promise((resolve) => setTimeout(resolve, 40));
  }
  // Phase 2: Sweep the entire process group with SIGTERM (unblocks sync subprocesses like python3).
  if (isProcessGroupAlive(pid)) {
    sendSignalToProcessGroup(pid, "SIGTERM");
    const phase2Deadline = Date.now() + Math.max(800, graceMs - phase1Ms);
    while (Date.now() < phase2Deadline && isProcessGroupAlive(pid)) {
      await new Promise((resolve) => setTimeout(resolve, 40));
    }
  }
  // Phase 3: Hard SIGKILL guarantee on any uncooperative survivors in the process group.
  if (isProcessGroupAlive(pid)) {
    sendSignalToProcessGroup(pid, "SIGKILL");
    const killDeadline = Date.now() + 300;
    while (Date.now() < killDeadline && isProcessGroupAlive(pid)) {
      await new Promise((resolve) => setTimeout(resolve, 25));
    }
  }
}

function runNodeTestFile(absFile, { cwd, env, signal = null }) {
  if (signal?.aborted) {
    return Promise.resolve({
      status: null,
      signal: "SIGTERM",
      stdout: "",
      stderr: "",
      tapOutput: "",
    });
  }

  const tapDir = mkdtempSync(path.join(os.tmpdir(), "e2e-runner-tap-"));
  const tapFile = path.join(tapDir, "report.tap");
  let tapDirRemoved = false;
  const cleanupTapDir = () => {
    if (tapDirRemoved) return;
    tapDirRemoved = true;
    process.off("exit", cleanupTapDir);
    try {
      rmSync(tapDir, { recursive: true, force: true });
    } catch {
      // Best-effort cleanup of ephemeral TAP directory.
    }
  };
  process.once("exit", cleanupTapDir);

  return new Promise((resolve) => {
    let child;
    try {
      child = spawn(
        process.execPath,
        [
          "--test-reporter=tap",
          `--test-reporter-destination=${tapFile}`,
          absFile,
        ],
        {
          cwd,
          env,
          stdio: ["ignore", "pipe", "pipe"],
          detached: process.platform !== "win32",
        },
      );
    } catch (spawnErr) {
      cleanupTapDir();
      const msg = spawnErr instanceof Error ? spawnErr.message : String(spawnErr);
      resolve({
        status: null,
        signal: null,
        stdout: "",
        stderr: msg,
        tapOutput: "",
      });
      return;
    }

    const childPid = child.pid;
    const stdoutChunks = [];
    const stderrChunks = [];
    let stdoutBytes = 0;
    let stderrBytes = 0;
    let settled = false;
    let terminatePromise = null;

    const appendChunk = (chunks, chunk, currentBytes) => {
      if (currentBytes >= MAX_CHILD_OUTPUT_BYTES) return currentBytes;
      const buf = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk);
      const remaining = MAX_CHILD_OUTPUT_BYTES - currentBytes;
      if (buf.length <= remaining) {
        chunks.push(buf);
        return currentBytes + buf.length;
      }
      chunks.push(buf.subarray(0, remaining));
      return MAX_CHILD_OUTPUT_BYTES;
    };

    child.stdout?.on("data", (chunk) => {
      stdoutBytes = appendChunk(stdoutChunks, chunk, stdoutBytes);
    });
    child.stderr?.on("data", (chunk) => {
      stderrBytes = appendChunk(stderrChunks, chunk, stderrBytes);
    });

    const onAbort = () => {
      if (!terminatePromise && typeof childPid === "number" && childPid > 0) {
        const killRun = terminateProcessGroup(childPid);
        terminatePromise = killRun;
        void killRun.finally(() => {
          if (!settled) {
            child.stdout?.destroy();
            child.stderr?.destroy();
            void finish(child.exitCode, child.signalCode, null);
          }
        });
      }
    };

    if (signal) {
      if (signal.aborted) {
        onAbort();
      } else {
        signal.addEventListener("abort", onAbort, { once: true });
      }
    }

    const finish = async (code, sig, err = null) => {
      if (settled) return;
      settled = true;
      if (signal) {
        signal.removeEventListener("abort", onAbort);
      }
      let tapOutput = "";
      try {
        if (terminatePromise) {
          await terminatePromise;
        } else if (signal?.aborted && typeof childPid === "number" && childPid > 0) {
          await terminateProcessGroup(childPid);
        }
        if (existsSync(tapFile)) {
          try {
            tapOutput = readFileSync(tapFile, "utf8");
          } catch {
            tapOutput = "";
          }
        }
      } finally {
        cleanupTapDir();
      }
      const stdout = Buffer.concat(stdoutChunks).toString("utf8");
      let stderr = Buffer.concat(stderrChunks).toString("utf8");
      if (err) {
        const msg = err instanceof Error ? err.message : String(err);
        stderr = stderr ? `${stderr}\n${msg}` : msg;
      }
      resolve({
        status: typeof code === "number" ? code : null,
        signal: sig ?? null,
        stdout,
        stderr,
        tapOutput,
      });
    };

    child.once("error", (err) => {
      void finish(null, null, err);
    });
    child.once("close", (code, sig) => {
      void finish(code, sig, null);
    });
  });
}

/**
 * Discover and execute selected tier(s), returning structured id.vm-e2e-report/v1 payload.
 */
export async function runE2eSuite({
  tier,
  repoRoot = DEFAULT_REPO_ROOT,
  e2eDir = E2E_DIR,
  quiet = false,
  signal = null,
}) {
  const tierKeys = tier === "all" ? ["tier1", "tier2", "tier3", "tier4", "tier5"] : [`tier${tier}`];

  const report = {
    schema: "id.vm-e2e-report/v1",
    repoRoot: path.resolve(repoRoot),
    selectedTier: tier,
    exitCode: 1,
    summary: {
      total: 0,
      passed: 0,
      failed: 0,
      skipped: 0,
      todo: 0,
      cancelled: 0,
    },
    tiers: {},
    failures: [],
  };

  for (const tierKey of tierKeys) {
    if (signal?.aborted) break;
    const tierPath = path.join(e2eDir, tierKey);
    const tierStats = {
      files: 0,
      total: 0,
      passed: 0,
      failed: 0,
      skipped: 0,
      todo: 0,
      cancelled: 0,
    };
    report.tiers[tierKey] = tierStats;

    if (!existsSync(tierPath) || !statSync(tierPath).isDirectory()) {
      tierStats.failed += 1;
      report.summary.failed += 1;
      report.failures.push({
        tier: tierKey,
        file: null,
        name: `${tierKey} discovery`,
        kind: "error",
        error: `Selected tier directory does not exist: ${tierPath}`,
      });
      continue;
    }

    const testFiles = readdirSync(tierPath)
      .filter((name) => name.endsWith(".test.mjs"))
      .sort();

    tierStats.files = testFiles.length;
    if (testFiles.length === 0) {
      tierStats.failed += 1;
      report.summary.failed += 1;
      report.failures.push({
        tier: tierKey,
        file: null,
        name: `${tierKey} discovery`,
        kind: "error",
        error: `Selected tier directory contains 0 *.test.mjs files: ${tierPath}`,
      });
      continue;
    }

    for (const fileName of testFiles) {
      if (signal?.aborted) break;
      const absFile = path.join(tierPath, fileName);
      const childEnv = {
        ...process.env,
        PYTHONDONTWRITEBYTECODE: "1",
        E2E_REPO_ROOT: report.repoRoot,
      };
      delete childEnv.NODE_TEST_CONTEXT;
      const res = await runNodeTestFile(absFile, {
        cwd: report.repoRoot,
        env: childEnv,
        signal,
      });
      if (signal?.aborted) break;

      const parsed = parseTapOutput(res.tapOutput, {
        tier: tierKey,
        file: fileName,
        absFile,
        exitStatus: res.status ?? 1,
        stderr: res.stderr || res.stdout,
      });

      tierStats.total += parsed.total;
      tierStats.passed += parsed.passed;
      tierStats.failed += parsed.failed;
      tierStats.skipped += parsed.skipped;
      tierStats.todo += parsed.todo;
      tierStats.cancelled += parsed.cancelled;

      report.summary.total += parsed.total;
      report.summary.passed += parsed.passed;
      report.summary.failed += parsed.failed;
      report.summary.skipped += parsed.skipped;
      report.summary.todo += parsed.todo;
      report.summary.cancelled += parsed.cancelled;
      report.failures.push(...parsed.failures);

      if (!quiet) {
        const statusLabel =
          parsed.failed === 0 && parsed.skipped === 0 && parsed.todo === 0 && parsed.cancelled === 0 && parsed.total > 0
            ? "PASS"
            : "FAIL";
        process.stdout.write(
          `[${statusLabel}] ${tierKey}/${fileName}: ${parsed.passed}/${parsed.total} passed` +
            (parsed.failed ? `, ${parsed.failed} failed` : "") +
            (parsed.skipped ? `, ${parsed.skipped} skipped` : "") +
            (parsed.todo ? `, ${parsed.todo} todo` : "") +
            "\n",
        );
      }
    }
  }

  const allGreen =
    !signal?.aborted &&
    report.summary.total > 0 &&
    report.summary.failed === 0 &&
    report.summary.skipped === 0 &&
    report.summary.todo === 0 &&
    report.summary.cancelled === 0 &&
    report.failures.length === 0;

  report.exitCode = allGreen ? 0 : 1;

  if (!quiet && !signal?.aborted) {
    process.stdout.write(
      `\nE2E Summary (--tier ${tier}): total=${report.summary.total} passed=${report.summary.passed} failed=${report.summary.failed} skipped=${report.summary.skipped} todo=${report.summary.todo} cancelled=${report.summary.cancelled} exit=${report.exitCode}\n`,
    );
    if (report.failures.length > 0) {
      process.stdout.write("Failures:\n");
      for (const f of report.failures) {
        process.stdout.write(
          `  - [${f.tier}${f.file ? `/${f.file}` : ""}] (${f.kind}) ${f.name}: ${f.error}\n`,
        );
      }
    }
  }

  return report;
}

async function main(argv) {
  let opts;
  try {
    opts = parseCliArgs(argv);
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    process.stderr.write(`usage error: ${msg}\n\n${formatUsage()}`);
    process.exit(2);
  }

  if (opts.help) {
    process.stdout.write(formatUsage());
    process.exit(0);
  }

  const shutdownController = new AbortController();
  let receivedSignal = null;
  const onSigterm = () => {
    if (receivedSignal) return;
    receivedSignal = "SIGTERM";
    shutdownController.abort("SIGTERM");
  };
  const onSigint = () => {
    if (receivedSignal) return;
    receivedSignal = "SIGINT";
    shutdownController.abort("SIGINT");
  };
  process.on("SIGTERM", onSigterm);
  process.on("SIGINT", onSigint);

  let report;
  try {
    report = await runE2eSuite({
      tier: opts.tier,
      repoRoot: opts.repoRoot,
      e2eDir: E2E_DIR,
      quiet: false,
      signal: shutdownController.signal,
    });
  } finally {
    process.off("SIGTERM", onSigterm);
    process.off("SIGINT", onSigint);
  }

  if (receivedSignal) {
    process.exit(receivedSignal === "SIGINT" ? 130 : 143);
  }

  if (opts.jsonPath) {
    const outPath = path.resolve(opts.jsonPath);
    mkdirSync(path.dirname(outPath), { recursive: true });
    writeFileSync(outPath, `${JSON.stringify(report, null, 2)}\n`, "utf8");
  }

  process.exit(report.exitCode);
}

function canonicalPath(p) {
  try {
    return realpathSync(p);
  } catch {
    return path.resolve(p);
  }
}

if (process.argv[1] && canonicalPath(process.argv[1]) === canonicalPath(SELF_PATH)) {
  main(process.argv.slice(2)).catch((err) => {
    const msg = err instanceof Error ? err.stack || err.message : String(err);
    process.stderr.write(`runner error: ${msg}\n`);
    process.exit(1);
  });
}
