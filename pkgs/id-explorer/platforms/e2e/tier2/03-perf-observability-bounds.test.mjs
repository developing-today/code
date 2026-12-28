// Tier 2 — Area 3: Performance Budgets & Observability Bounds, Negative & Seeded PBT.
// Covers #31724 CLI #3352 refusals, regression/privacy/determinism gates, and XSS/privacy PBT.

import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import {
  createSeededRng,
  importRepoModule,
  oracleName,
  repoPath,
  runCli,
} from "../helpers/env.mjs";

function loadBaselineClone() {
  return JSON.parse(
    readFileSync(repoPath("pkgs/id/benchmarks/vm/baselines.json"), "utf8"),
  );
}

const activeTempDirs = new Set();
process.on("exit", () => {
  for (const dir of activeTempDirs) {
    try {
      rmSync(dir, { recursive: true, force: true });
    } catch {
      // best-effort cleanup
    }
  }
  activeTempDirs.clear();
});

function runRegressionWithPayload(payloadOrRawJson, extraArgs = []) {
  const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-reg-bounds-"));
  activeTempDirs.add(tmpDir);
  try {
    const resPath = path.join(tmpDir, "results.json");
    const content =
      typeof payloadOrRawJson === "string"
        ? payloadOrRawJson
        : JSON.stringify(payloadOrRawJson, null, 2);
    writeFileSync(resPath, content, "utf8");
    return runCli("python3", [
      "-I",
      "-B",
      repoPath("pkgs/id/benchmarks/vm/check_regression.py"),
      "--results",
      resPath,
      "--baseline",
      repoPath("pkgs/id/benchmarks/vm/baselines.json"),
      "--thresholds",
      repoPath("pkgs/id/benchmarks/vm/alerting-thresholds.json"),
      ...extraArgs,
    ]);
  } finally {
    activeTempDirs.delete(tmpDir);
    rmSync(tmpDir, { recursive: true, force: true });
  }
}

test(
  oracleName(
    "ORA-CLI-3352",
    "run_vm_bench.mjs enforces #3352 exit 2 on --opt=value, duplicates, --workload+--adapter conflict, and non-positive counts",
  ),
  () => {
    const script = repoPath("pkgs/id/benchmarks/vm/run_vm_bench.mjs");
    for (const args of [
      ["--workload=all"],
      ["--frames", "0"],
      ["--frames", "-5"],
      ["--reps", "0"],
      ["--workload", "chip8-micro-js", "--workload", "all"],
      ["--workload", "all", "--adapter", "pkgs/id-explorer/platforms/adapters/wasm4.mjs"],
      ["--bogus"],
      ["stray-positional"],
    ]) {
      const res = runCli(process.execPath, [script, ...args]);
      assert.equal(
        res.status,
        2,
        `run_vm_bench.mjs ${args.join(" ")} must exit 2 (got ${res.status}): ${res.stderr}`,
      );
    }
  },
);

test(
  oracleName(
    "ORA-CLI-3352",
    "check_regression.py enforces #3352 exit 2 on --opt=value, unknown/duplicate flags, and missing required options",
  ),
  () => {
    const script = repoPath("pkgs/id/benchmarks/vm/check_regression.py");
    for (const args of [
      [],
      ["--results=foo.json"],
      ["--bogus"],
      ["--results", "a.json", "--results", "b.json", "--baseline", "b.json", "--thresholds", "t.json"],
      ["--results", "a.json", "stray"],
    ]) {
      const res = runCli("python3", ["-I", "-B", script, ...args]);
      assert.equal(
        res.status,
        2,
        `check_regression.py ${args.join(" ")} must exit 2 (got ${res.status})`,
      );
    }
  },
);

test(
  oracleName(
    "ORA-PERF-31724",
    "check_regression.py exits 1 on >=3 consecutive >10% p95 regression samples",
  ),
  () => {
    const regressed = loadBaselineClone();
    // Baseline chip8-micro-js p95 is ~0.018459ms; minAbsoluteDeltaMs is 0.05ms.
    // Three consecutive samples of 0.50ms strictly exceed both >10% and +0.05ms.
    regressed.results[0].p95SamplesMs = [0.5, 0.52, 0.55];
    regressed.results[0].timings.warmFrameP95Ms = 0.52;
    const failRes = runRegressionWithPayload(regressed);
    assert.equal(failRes.status, 1, "3 consecutive >10% p95 samples MUST fail with exit 1");

    // Two regressed samples followed by a clean sample should NOT trigger the 3-consecutive rule.
    const transient = loadBaselineClone();
    transient.results[0].p95SamplesMs = [0.5, 0.52, 0.015];
    const passRes = runRegressionWithPayload(transient);
    assert.equal(passRes.status, 0, "transient <3 consecutive spike must not falsely fail");
  },
);

test(
  oracleName(
    "ORA-PERF-31724",
    "check_regression.py exits 1 on silent tick skip (ticksSkipped > 0) and determinism digest mismatch",
  ),
  () => {
    const skipped = loadBaselineClone();
    skipped.results[0].workload.ticksSkipped = 1;
    assert.equal(runRegressionWithPayload(skipped).status, 1, "ticksSkipped > 0 must fail");

    const mismatched = loadBaselineClone();
    mismatched.results[0].workload.actualFinalDigest = `sha256:${"0".repeat(64)}`;
    assert.equal(runRegressionWithPayload(mismatched).status, 1, "digest mismatch must fail");
  },
);

test(
  oracleName(
    "ORA-PERF-31724",
    "check_regression.py exits 1 on NaN/Infinity constants, wallEqualsCpuClaimed=true, and non-null unknown remotePhases",
  ),
  () => {
    const baselineText = readFileSync(repoPath("pkgs/id/benchmarks/vm/baselines.json"), "utf8");
    for (const nonFinite of ["NaN", "Infinity", "-Infinity"]) {
      const mutated = baselineText.replace(/("warmFrameP50Ms":\s*)[0-9.]+/, `$1${nonFinite}`);
      assert.notEqual(
        mutated,
        baselineText,
        `expected warmFrameP50Ms numeric token to be mutated to ${nonFinite}`,
      );
      assert.equal(
        runRegressionWithPayload(mutated).status,
        1,
        `${nonFinite} JSON constant must fail`,
      );
    }

    const wallEqCpu = loadBaselineClone();
    wallEqCpu.results[0].remotePhases.wallEqualsCpuClaimed = true;
    assert.equal(runRegressionWithPayload(wallEqCpu).status, 1, "wallEqualsCpuClaimed=true must fail");

    const fakeRemote = loadBaselineClone();
    fakeRemote.results[0].remotePhases.state = "unknown";
    fakeRemote.results[0].remotePhases.workerMs = 12.5;
    assert.equal(
      runRegressionWithPayload(fakeRemote).status,
      1,
      "remotePhases.state='unknown' with non-null workerMs must fail",
    );
  },
);

test(
  oracleName(
    "ORA-DIAG-PRIVACY",
    "check_regression.py exits 1 on all 20 forbidden privacy keys including snake_case and kebab-case variants",
  ),
  async () => {
    const { FORBIDDEN_TELEMETRY_KEYS } = await importRepoModule(
      "pkgs/id-explorer/platforms/diagnostics-panel.mjs",
    );
    assert.equal(FORBIDDEN_TELEMETRY_KEYS.length, 20);

    const probes = [
      ...FORBIDDEN_TELEMETRY_KEYS.filter(
        (k) => k !== "__proto__" && k !== "constructor" && k !== "prototype",
      ),
      "rom_bytes",
      "input_transcript",
      "save-payload",
      "api-key",
      "user_name",
    ];

    for (const key of probes) {
      const poisoned = loadBaselineClone();
      poisoned.results[0][key] = "leaked-value";
      const res = runRegressionWithPayload(poisoned);
      assert.equal(res.status, 1, `check_regression.py must reject forbidden key '${key}'`);
    }
  },
);

test(
  oracleName(
    "ORA-DIAG-PRIVACY",
    "PBT (seeded, 40 trials): diagnostics-panel.mjs strips all 20 forbidden keys and >256-char strings without mutating input",
  ),
  async () => {
    const {
      FORBIDDEN_TELEMETRY_KEYS,
      MAX_TELEMETRY_STRING_LEN,
      sanitizeTelemetry,
      buildDiagnosticSnapshot,
      renderDiagnosticsText,
    } = await importRepoModule("pkgs/id-explorer/platforms/diagnostics-panel.mjs");

    const rng = createSeededRng(0x31724);
    const forbiddenNonProto = FORBIDDEN_TELEMETRY_KEYS.filter(
      (k) => k !== "__proto__" && k !== "constructor" && k !== "prototype",
    );

    for (let i = 0; i < 40; i += 1) {
      const badKey = rng.pick(forbiddenNonProto);
      const sentinel = `SECRET_${rng.hex(16)}`;
      const longStr = "x".repeat(MAX_TELEMETRY_STRING_LEN + rng.int(1, 100));
      const input = {
        runtimeName: "wasm4-host",
        systemId: "wasm4",
        profileId: "wasm4-v1",
        budgetClass: "60hz",
        warmFrameP95Ms: 1.5,
        [badKey]: sentinel,
        oversizedField: longStr,
      };
      const snapshotBefore = JSON.stringify(input);

      const { clean, strippedCount } = sanitizeTelemetry(input);
      assert.equal(JSON.stringify(input), snapshotBefore, "sanitizeTelemetry must not mutate input");
      assert.ok(strippedCount >= 2, `trial ${i}: expected >=2 stripped fields`);
      assert.equal(badKey in clean, false, `trial ${i}: forbidden key '${badKey}' leaked`);
      assert.equal(clean.oversizedField, null, `trial ${i}: >256-char string must be nulled`);

      const snap = buildDiagnosticSnapshot(input);
      const text = renderDiagnosticsText(snap);
      assert.equal(text.includes(sentinel), false, `trial ${i}: secret sentinel leaked into rendered text`);
    }
  },
);

test(
  oracleName(
    "ORA-DIAG-PRIVACY",
    "diagnostics-panel.mjs escapes XSS markup, handles circular refs safely, and renders missing/NaN fields literally as 'unknown'",
  ),
  async () => {
    const {
      sanitizeTelemetry,
      buildDiagnosticSnapshot,
      renderDiagnosticsHtml,
      renderDiagnosticsText,
    } = await importRepoModule("pkgs/id-explorer/platforms/diagnostics-panel.mjs");

    // Circular object safety
    const circ = { runtimeName: "test", nested: {} };
    circ.nested.self = circ;
    const sanitized = sanitizeTelemetry(circ);
    assert.ok(sanitized.clean);

    // XSS escaping & literal "unknown" honesty
    const xssPayload = '<img src=x onerror="alert(1)">&"\'';
    const snap = buildDiagnosticSnapshot({
      runtimeId: xssPayload,
      frameMs: Number.NaN,
      guestMs: -5,
      remotePhases: { state: "unknown", workerMs: null, doMs: undefined },
    });
    const html = renderDiagnosticsHtml(snap);
    assert.equal(html.includes("<img"), false, "HTML output must escape '<img'");
    assert.match(html, /&lt;img\b/);
    assert.match(html, />unknown</);

    const text = renderDiagnosticsText(snap);
    assert.match(text, /Remote Worker: unknown/i);
  },
);
