import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {
  E2EAssertionError,
  MissingArtifactError,
  ProtocolViolationError,
  TimeoutError,
  assertions,
} from './assertions.mjs';
import * as domProbe from './probes/dom.mjs';
import * as geminiProbe from './probes/gemini.mjs';
import * as gitDriveProbe from './probes/git_drive.mjs';
import * as gopherProbe from './probes/gopher.mjs';
import * as httpProbe from './probes/http.mjs';
import * as rustProbe from './probes/rust.mjs';
import * as sshProbe from './probes/ssh.mjs';
import * as stdioProbe from './probes/stdio.mjs';
import * as telnetProbe from './probes/telnet.mjs';
import * as wasmProbe from './probes/wasm.mjs';
import {
  DEFAULT_DRIVE_ROOT_ID,
  DEFAULT_FLEET_REPO,
  DEFAULT_TARGET_REPO,
  discoverTargets,
  ensureToolchainPath,
  normalizeBranchCandidate,
  resolveGitBranchName,
} from './targets.mjs';
import { computeFeatureCoverage } from '../suites/registry.mjs';

export const PROBES = Object.freeze({
  wasm: wasmProbe,
  stdio: stdioProbe,
  http: httpProbe,
  dom: domProbe,
  gopher: gopherProbe,
  gemini: geminiProbe,
  telnet: telnetProbe,
  ssh: sshProbe,
  rust: rustProbe,
  git_drive: gitDriveProbe,
  gitDrive: gitDriveProbe,
});

const ACTIVE_TEST_TMP_DIRS = new Set();
let activeTmpExitHookInstalled = false;

export function cleanupActiveTestTempDirsSync() {
  for (const dir of Array.from(ACTIVE_TEST_TMP_DIRS)) {
    try {
      fs.rmSync(dir, { recursive: true, force: true });
    } catch {
      // ignore
    }
    ACTIVE_TEST_TMP_DIRS.delete(dir);
  }
}

function ensureActiveTmpExitHook() {
  if (activeTmpExitHookInstalled) return;
  activeTmpExitHookInstalled = true;
  process.on('exit', cleanupActiveTestTempDirsSync);
}

/**
 * Construct the uniform opaque-box test context passed to every test `run(ctx)`.
 * CRITICAL INTEGRITY INVARIANT: No `isSelfTest` boolean exists anywhere on `ctx`;
 * real runs, compliant fixture runs, empty-target runs, and mutated runs all share
 * the exact same shape.
 */
export function createTestContext({
  repoRoot = DEFAULT_TARGET_REPO,
  fleetRoot = DEFAULT_FLEET_REPO,
  baseRef = 'main',
  headRef = 'HEAD',
  branchName = null,
  driveMode = 'live',
  drivePath = null,
  driveRootId = DEFAULT_DRIVE_ROOT_ID,
  driveRepoName = 'developing-today-code',
  branchFolderId = null,
  endpoints = {},
  targets = {},
  tmpDir = null,
  timeoutMs = 30000,
  notes = null,
} = {}) {
  ensureToolchainPath();
  const resolvedRepo = repoRoot ? path.resolve(repoRoot) : null;
  const resolvedFleet = fleetRoot ? path.resolve(fleetRoot) : null;
  const discoveredTargets = discoverTargets(resolvedRepo, resolvedFleet, targets);
  const resolvedBranchName = normalizeBranchCandidate(branchName)
    ?? resolveGitBranchName(resolvedRepo, headRef, discoveredTargets.manifestJson);
  const ownedTmpDirs = [];
  const noteList = notes ?? [];

  const effectiveTmpDir = tmpDir || fs.mkdtempSync(path.join(os.tmpdir(), 'e2e-test-ctx-'));
  const ownsRootTmp = !tmpDir;
  if (ownsRootTmp) {
    ensureActiveTmpExitHook();
    ACTIVE_TEST_TMP_DIRS.add(effectiveTmpDir);
  }

  return {
    repoRoot: resolvedRepo,
    fleetRoot: resolvedFleet,
    baseRef,
    headRef,
    branchName: resolvedBranchName,
    driveMode,
    drivePath,
    driveRootId,
    driveRepoName,
    branchFolderId,
    endpoints: { ...endpoints },
    targets: discoveredTargets,
    tmpDir: effectiveTmpDir,
    timeoutMs,
    probes: PROBES,
    assert: assertions,
    mkTempDir(prefix = 'sub-') {
      const dir = fs.mkdtempSync(path.join(effectiveTmpDir, prefix));
      ownedTmpDirs.push(dir);
      return dir;
    },
    note(msg) {
      noteList.push(String(msg));
    },
    _cleanup() {
      for (const dir of ownedTmpDirs) {
        fs.rmSync(dir, { recursive: true, force: true });
      }
      ownedTmpDirs.length = 0;
      if (ownsRootTmp) {
        try {
          fs.rmSync(effectiveTmpDir, { recursive: true, force: true });
        } finally {
          ACTIVE_TEST_TMP_DIRS.delete(effectiveTmpDir);
        }
      }
    },
  };
}

function classifyError(err) {
  if (err instanceof MissingArtifactError || err?.code === 'MISSING_ARTIFACT') {
    return { status: 'FAIL', errorCode: 'MISSING_ARTIFACT' };
  }
  if (err instanceof TimeoutError || err?.code === 'TIMEOUT') {
    return { status: 'FAIL', errorCode: 'TIMEOUT' };
  }
  if (err instanceof ProtocolViolationError || err?.code === 'PROTOCOL_VIOLATION') {
    return { status: 'FAIL', errorCode: 'PROTOCOL_VIOLATION' };
  }
  if (err instanceof E2EAssertionError || err?.name === 'AssertionError') {
    return { status: 'FAIL', errorCode: err.code || 'ASSERTION_FAILED' };
  }
  return { status: 'ERROR', errorCode: err?.code || 'UNEXPECTED_ERROR' };
}

async function runSingleTest(test, baseCtxOptions) {
  const startedAt = Date.now();
  const notes = [];
  ensureActiveTmpExitHook();
  const perTestTmp = fs.mkdtempSync(path.join(os.tmpdir(), 'e2e-case-'));
  ACTIVE_TEST_TMP_DIRS.add(perTestTmp);
  const timeoutMs = baseCtxOptions.timeoutMs ?? 30000;

  let ctx = null;
  let timer = null;
  try {
    ctx = createTestContext({
      ...baseCtxOptions,
      tmpDir: perTestTmp,
      timeoutMs,
      notes,
    });
    await Promise.race([
      Promise.resolve().then(() => test.run(ctx)),
      new Promise((_, reject) => {
        timer = setTimeout(() => {
          reject(new TimeoutError(`test "${test.id}"`, timeoutMs));
        }, timeoutMs);
      }),
    ]);

    return {
      id: test.id,
      tier: test.tier,
      suite: test.suite,
      features: test.features,
      edgeCases: test.edgeCases ?? [],
      title: test.title,
      tags: test.tags ?? [],
      status: 'PASS',
      durationMs: Date.now() - startedAt,
      errorCode: null,
      error: null,
      details: null,
      notes,
    };
  } catch (err) {
    const { status, errorCode } = classifyError(err);
    return {
      id: test.id,
      tier: test.tier,
      suite: test.suite,
      features: test.features,
      edgeCases: test.edgeCases ?? [],
      title: test.title,
      tags: test.tags ?? [],
      status,
      durationMs: Date.now() - startedAt,
      errorCode,
      error: err?.message ?? String(err),
      details: err?.details ?? null,
      notes,
    };
  } finally {
    if (timer) clearTimeout(timer);
    if (ctx) {
      try {
        ctx._cleanup();
      } catch {
        // ignore
      }
    }
    try {
      fs.rmSync(perTestTmp, { recursive: true, force: true });
    } finally {
      ACTIVE_TEST_TMP_DIRS.delete(perTestTmp);
    }
  }
}

/**
 * Execute an array of validated tests through the uniform opaque-box runner.
 */
export async function runTests(tests, ctxOptions = {}, { onResult = null } = {}) {
  const startedAtIso = new Date().toISOString();
  const startTime = Date.now();
  const results = [];

  for (const test of tests) {
    const res = await runSingleTest(test, ctxOptions);
    results.push(res);
    if (typeof onResult === 'function') {
      onResult(res);
    }
  }

  const passed = results.filter((r) => r.status === 'PASS').length;
  const failed = results.filter((r) => r.status === 'FAIL').length;
  const errored = results.filter((r) => r.status === 'ERROR').length;
  const missingArtifacts = results.filter((r) => r.errorCode === 'MISSING_ARTIFACT').length;

  const rawRepoRoot = ctxOptions.repoRoot === undefined ? DEFAULT_TARGET_REPO : ctxOptions.repoRoot;
  const rawFleetRoot = ctxOptions.fleetRoot === undefined ? DEFAULT_FLEET_REPO : ctxOptions.fleetRoot;
  const resolvedRepoRoot = typeof rawRepoRoot === 'string' && rawRepoRoot ? path.resolve(rawRepoRoot) : null;
  const resolvedFleetRoot = typeof rawFleetRoot === 'string' && rawFleetRoot ? path.resolve(rawFleetRoot) : null;
  const resolvedBranchName = normalizeBranchCandidate(ctxOptions.branchName)
    ?? resolveGitBranchName(resolvedRepoRoot, ctxOptions.headRef ?? 'HEAD', ctxOptions.targets?.manifestJson ?? null);

  return {
    schemaVersion: 1,
    startedAt: startedAtIso,
    finishedAt: new Date().toISOString(),
    durationMs: Date.now() - startTime,
    config: {
      repoRoot: resolvedRepoRoot,
      fleetRoot: resolvedFleetRoot,
      baseRef: ctxOptions.baseRef ?? 'main',
      headRef: ctxOptions.headRef ?? 'HEAD',
      branchName: resolvedBranchName,
      driveMode: ctxOptions.driveMode ?? 'live',
      drivePath: ctxOptions.drivePath ?? null,
      timeoutMs: ctxOptions.timeoutMs ?? 30000,
    },
    summary: {
      total: results.length,
      passed,
      failed,
      errored,
      missingArtifacts,
    },
    featureCoverage: computeFeatureCoverage(tests),
    results,
  };
}

/**
 * Render a clean, human-readable summary table for terminal or stderr output.
 */
export function formatHumanSummary(report) {
  const lines = [];
  const s = report.summary;
  lines.push(`=== E2E Multi-Platform Harness Report ===`);
  lines.push(`Target Repo : ${report.config.repoRoot}`);
  lines.push(`Fleet Repo  : ${report.config.fleetRoot}`);
  lines.push(`Refs        : ${report.config.baseRef}..${report.config.headRef}`);
  lines.push(`Drive Mode  : ${report.config.driveMode}${report.config.drivePath ? ` (${report.config.drivePath})` : ''}`);
  lines.push(`Duration    : ${report.durationMs}ms`);
  lines.push(`Summary     : total=${s.total} passed=${s.passed} failed=${s.failed} errored=${s.errored} missing_artifacts=${s.missingArtifacts}`);
  lines.push(`Features    : ${report.featureCoverage.coveredCount}/${report.featureCoverage.totalInventory} covered`);
  lines.push('');

  for (const r of report.results) {
    const badge = r.status === 'PASS' ? '[PASS]' : (r.status === 'ERROR' ? '[ERR ]' : '[FAIL]');
    const codePart = r.errorCode ? ` (${r.errorCode})` : '';
    lines.push(`${badge} T${r.tier} [${r.suite}] ${r.id} (${r.durationMs}ms)${codePart}`);
    if (r.error) {
      lines.push(`       -> ${r.error}`);
    }
  }
  return lines.join('\n');
}
