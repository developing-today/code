// Tier 1 — Area 3: Performance Budgets & Observability (#31724, Contract #5).
// Covers Feature Inventory #7, #8.

import assert from "node:assert/strict";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { importRepoModule, oracleName, repoPath, runCli } from "../helpers/env.mjs";

const CHIP8_PINNED_DIGEST =
  "sha256:33d3d223e2dadbdc22b1e832c0ce63144260d53ba9e7b476ebb504cb9c2552ea";
const WASM4_PINNED_DIGEST =
  "sha256:1b816589281620675853a6723fdc8de9b3598a218cdd2b5f28fc7a65241ee8e5";

test(
  oracleName(
    "ORA-PERF-31724",
    "run_vm_bench.mjs --workload chip8-micro-js produces pinned deterministic SHA-256 digest and passes 60Hz budget",
  ),
  () => {
    const res = runCli(process.execPath, [
      repoPath("pkgs/id/benchmarks/vm/run_vm_bench.mjs"),
      "--workload",
      "chip8-micro-js",
      "--frames",
      "120",
      "--reps",
      "3",
    ]);
    assert.equal(res.status, 0, `run_vm_bench failed: ${res.stderr}`);
    const suite = JSON.parse(res.stdout);
    assert.equal(suite.schema, "id.vm-bench-suite/v1");
    assert.equal(suite.results.length, 1);
    const r = suite.results[0];
    assert.equal(r.workload.actualFinalDigest, CHIP8_PINNED_DIGEST);
    assert.equal(r.workload.expectedFinalDigest, CHIP8_PINNED_DIGEST);
    assert.equal(r.workload.ticksSkipped, 0);
    assert.equal(r.budget.budgetClass, "60hz");
    assert.equal(r.budget.passed, true);
    assert.equal(r.status, "ok");
  },
);

test(
  oracleName(
    "ORA-PERF-31724",
    "run_vm_bench.mjs --workload wasm4-micro-wasm produces pinned deterministic SHA-256 digest and passes 60Hz budget",
  ),
  () => {
    const res = runCli(process.execPath, [
      repoPath("pkgs/id/benchmarks/vm/run_vm_bench.mjs"),
      "--workload",
      "wasm4-micro-wasm",
      "--frames",
      "120",
      "--reps",
      "3",
    ]);
    assert.equal(res.status, 0, `run_vm_bench failed: ${res.stderr}`);
    const suite = JSON.parse(res.stdout);
    assert.equal(suite.results.length, 1);
    const r = suite.results[0];
    assert.equal(r.workload.actualFinalDigest, WASM4_PINNED_DIGEST);
    assert.equal(r.workload.expectedFinalDigest, WASM4_PINNED_DIGEST);
    assert.equal(r.workload.ticksSkipped, 0);
    assert.equal(r.budget.passed, true);
    assert.equal(r.status, "ok");
  },
);

test(
  oracleName(
    "ORA-PERF-31724",
    "benchmark output satisfies vm-result-v1.schema.json structure, unknown local remotePhases, and 3 physicalPending targets",
  ),
  () => {
    const schema = JSON.parse(
      readFileSync(repoPath("pkgs/id/benchmarks/vm/vm-result-v1.schema.json"), "utf8"),
    );
    const res = runCli(process.execPath, [
      repoPath("pkgs/id/benchmarks/vm/run_vm_bench.mjs"),
      "--workload",
      "all",
      "--frames",
      "120",
      "--reps",
      "3",
    ]);
    assert.equal(res.status, 0, `run_vm_bench failed: ${res.stderr}`);
    const suite = JSON.parse(res.stdout);

    assert.equal(suite.physicalPending.length, 3);
    assert.deepEqual(
      suite.physicalPending.map((p) => p.targetId),
      ["android-webview-midrange", "android-webview-lowend", "desktop-arm64"],
    );

    for (const r of suite.results) {
      assert.equal(r.schema, "id.vm-bench-result/v1");
      assert.equal(r.schemaVersion, 1);
      for (const reqKey of schema.required) {
        assert.ok(reqKey in r, `missing top-level key '${reqKey}'`);
      }
      for (const key of Object.keys(r)) {
        assert.ok(key in schema.properties, `unexpected additional property '${key}'`);
      }
      for (const reqW of schema.properties.workload.required) {
        assert.ok(reqW in r.workload, `missing workload.${reqW}`);
      }
      for (const reqT of schema.properties.timings.required) {
        assert.ok(reqT in r.timings, `missing timings.${reqT}`);
      }
      assert.equal(r.remotePhases.state, "unknown");
      assert.equal(r.remotePhases.wallEqualsCpuClaimed, false);
      for (const f of ["workerMs", "doMs", "d1Ms", "queueMs", "networkMs"]) {
        assert.equal(r.remotePhases[f], null, `local remotePhases.${f} must be null when unknown`);
      }
      assert.equal(r.privacy.sanitized, true);
    }
  },
);

test(
  oracleName(
    "ORA-PERF-31724",
    "check_regression.py passes against baselines.json and alerting-thresholds.json on live benchmark run",
  ),
  () => {
    const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-vm-bench-"));
    try {
      const resultsPath = path.join(tmpDir, "results.json");
      const bench = runCli(process.execPath, [
        repoPath("pkgs/id/benchmarks/vm/run_vm_bench.mjs"),
        "--workload",
        "all",
        "--frames",
        "120",
        "--reps",
        "3",
        "--out",
        resultsPath,
      ]);
      assert.equal(bench.status, 0, `run_vm_bench failed: ${bench.stderr}`);

      const reg = runCli("python3", [
        "-I",
        repoPath("pkgs/id/benchmarks/vm/check_regression.py"),
        "--results",
        resultsPath,
        "--baseline",
        repoPath("pkgs/id/benchmarks/vm/baselines.json"),
        "--thresholds",
        repoPath("pkgs/id/benchmarks/vm/alerting-thresholds.json"),
        "--strict-budgets",
      ]);
      assert.equal(
        reg.status,
        0,
        `check_regression.py failed (exit ${reg.status}):\nstdout: ${reg.stdout}\nstderr: ${reg.stderr}`,
      );
    } finally {
      rmSync(tmpDir, { recursive: true, force: true });
    }
  },
);

test(
  oracleName(
    "ORA-PERF-31724",
    "alerting-thresholds.json enforces 60Hz/30Hz/turn budgets, 10% repeated p95 rule, and 3 physicalPending targets",
  ),
  () => {
    const cfg = JSON.parse(
      readFileSync(repoPath("pkgs/id/benchmarks/vm/alerting-thresholds.json"), "utf8"),
    );
    assert.equal(cfg.schema, "id.vm-alerting-thresholds/v1");
    assert.equal(cfg.frameBudgets["60hz"].fullFrameMs, 16.7);
    assert.equal(cfg.frameBudgets["30hz"].fullFrameMs, 33.3);
    assert.equal(cfg.frameBudgets.turn.fullFrameMs, 250.0);
    assert.equal(cfg.regression.repeatedP95ThresholdPct, 10.0);
    assert.equal(cfg.regression.minConsecutiveSamples, 3);
    assert.deepEqual(cfg.physicalPendingTargets, [
      "android-webview-midrange",
      "android-webview-lowend",
      "desktop-arm64",
    ]);
  },
);

test(
  oracleName(
    "ORA-DIAG-PRIVACY",
    "diagnostics-panel.mjs builds deep-frozen privacy-safe snapshot and renders text, HTML, and ARIA DOM",
  ),
  async () => {
    const {
      buildDiagnosticSnapshot,
      renderDiagnosticsText,
      renderDiagnosticsHtml,
      renderDiagnosticsDom,
    } = await importRepoModule("pkgs/id-explorer/platforms/diagnostics-panel.mjs");

    const snap = buildDiagnosticSnapshot({
      runtimeId: "wasm4-host",
      runtimeVersion: "1.0.0",
      systemId: "wasm4",
      profileId: "wasm4-v1",
      budgetClass: "60hz",
      frameMs: 1.25,
      guestMs: 0.42,
      abiMs: 0.08,
      renderMs: 0.21,
      remotePhases: { state: "unknown" },
    });
    assert.equal(Object.isFrozen(snap), true);
    assert.equal(snap.privacy.sanitized, true);
    assert.equal(snap.remotePhases.state, "unknown");
    assert.equal(snap.remotePhases.wallEqualsCpuClaimed, false);

    const text = renderDiagnosticsText(snap);
    assert.match(text, /^VM Performance Diagnostics\b/);
    assert.match(text, /unknown/);

    const html = renderDiagnosticsHtml(snap);
    assert.match(html, /role="region"/);
    assert.match(html, /aria-label="VM Performance Diagnostics"/);

    // Lightweight synthetic document to verify createElement + textContent DOM rendering.
    const fakeDoc = {
      createElement(tag) {
        return {
          tag,
          attrs: {},
          children: [],
          textContent: "",
          setAttribute(k, v) { this.attrs[k] = String(v); },
          appendChild(child) { this.children.push(child); return child; },
        };
      },
    };
    const dom = renderDiagnosticsDom(snap, fakeDoc);
    assert.equal(dom.tag, "section");
    assert.equal(dom.attrs.role, "region");
    assert.equal(dom.attrs["aria-label"], "VM Performance Diagnostics");
    assert.ok(dom.children.length >= 2);
  },
);

test(
  oracleName(
    "ORA-DIAG-PRIVACY",
    "vm_observability.rs is publicly exported in id-worlds with MetricSlug privacy bans and RemotePhaseBreakdown::unknown()",
  ),
  () => {
    const libRs = readFileSync(repoPath("pkgs/id/crates/id-worlds/src/lib.rs"), "utf8");
    assert.match(libRs, /pub\s+mod\s+vm_observability\s*;/);

    const obsRs = readFileSync(
      repoPath("pkgs/id/crates/id-worlds/src/vm_observability.rs"),
      "utf8",
    );
    for (const symbol of [
      "pub const MAX_METRIC_SLUG_LEN",
      "pub const FORBIDDEN_SLUG_TOKENS",
      "pub enum TargetTier",
      "pub enum BudgetClass",
      "pub enum RemotePhaseState",
      "pub struct MetricSlug",
      "pub struct RemotePhaseBreakdown",
      "pub struct VmFrameMetrics",
      "pub const fn unknown()",
    ]) {
      assert.ok(obsRs.includes(symbol), `vm_observability.rs missing public symbol: ${symbol}`);
    }
  },
);

test(
  oracleName(
    "ORA-DIAG-PRIVACY",
    "prod-lines-check.sh enforces <=2500 prod lines on Epic #31813 Rust modules with no grandfathering and vm_observability isolated from sandbox.rs/app_manifest.rs",
  ),
  () => {
    const guarded = [
      "crates/id-worlds/src/vm_observability.rs",
      "crates/id-worlds/src/sandbox.rs",
      "crates/id-cli/src/app_manifest.rs",
      "crates/id-caps/src/world_caps/catalog.rs",
    ];
    const scriptPath = repoPath("pkgs/id/scripts/prod-lines-check.sh");
    const checkEnv = { ...process.env };
    delete checkEnv.PROD_LINES_LIMIT;

    const summaryRe = new RegExp(
      `prod-lines-check: ${guarded.length} production files scanned \\(limit 2500\\), .* 0 test-only skips, 0 grandfathered`,
    );

    const tmpRoot = mkdtempSync(path.join(os.tmpdir(), "e2e-prod-lines-"));
    let tmpOverflowRoot = null;
    try {
      for (const rel of guarded) {
        const dest = path.join(tmpRoot, rel);
        mkdirSync(path.dirname(dest), { recursive: true });
        copyFileSync(repoPath("pkgs/id", rel), dest);
      }
      const res = runCli("bash", [scriptPath], {
        env: { ...checkEnv, PROD_LINES_ROOT: tmpRoot },
      });
      assert.equal(
        res.status,
        0,
        `prod-lines-check.sh failed (exit ${res.status}):\nstdout: ${res.stdout}\nstderr: ${res.stderr}`,
      );
      assert.match(
        res.stdout,
        summaryRe,
        `prod-lines-check.sh must scan all ${guarded.length} guarded files with 0 test-only skips and 0 grandfathered:\n${res.stdout}`,
      );
      assert.equal(
        /^(?:grandfathered|test-only):/m.test(res.stdout),
        false,
        `prod-lines-check.sh must not grandfather or test-only-skip any guarded file:\n${res.stdout}`,
      );

      // Opaque-box negative behavioral verification: a 2,501-production-line copy at every
      // guarded path MUST fail with exit 1, zero skips/grandfathering, and all 4 paths flagged.
      tmpOverflowRoot = mkdtempSync(path.join(os.tmpdir(), "e2e-prod-lines-overflow-"));
      const overflowPayload = "fn l() {}\n".repeat(2501);
      for (const rel of guarded) {
        const dest = path.join(tmpOverflowRoot, rel);
        mkdirSync(path.dirname(dest), { recursive: true });
        writeFileSync(dest, overflowPayload, "utf8");
      }
      const overflowRes = runCli("bash", [scriptPath], {
        env: { ...checkEnv, PROD_LINES_ROOT: tmpOverflowRoot },
      });
      assert.equal(
        overflowRes.status,
        1,
        `prod-lines-check.sh must reject 2501-line copies of all ${guarded.length} guarded files (got exit ${overflowRes.status}):\nstdout: ${overflowRes.stdout}\nstderr: ${overflowRes.stderr}`,
      );
      assert.match(
        overflowRes.stdout,
        summaryRe,
        `prod-lines-check.sh overflow run must scan all ${guarded.length} files with 0 skips and 0 grandfathered:\n${overflowRes.stdout}`,
      );
      assert.equal(
        /^(?:grandfathered|test-only):/m.test(overflowRes.stdout),
        false,
        `prod-lines-check.sh overflow run must not grandfather or test-only-skip any guarded file:\n${overflowRes.stdout}`,
      );
      const overflowCombined = `${overflowRes.stdout}\n${overflowRes.stderr}`;
      assert.ok(
        overflowCombined.includes(`${guarded.length} file(s) over the limit`),
        `prod-lines-check.sh overflow output must report '${guarded.length} file(s) over the limit':\n${overflowCombined}`,
      );
      for (const rel of guarded) {
        assert.ok(
          overflowCombined.includes(rel),
          `prod-lines-check.sh overflow output must identify guarded path ${rel}:\n${overflowCombined}`,
        );
      }
    } finally {
      rmSync(tmpRoot, { recursive: true, force: true });
      if (tmpOverflowRoot) {
        rmSync(tmpOverflowRoot, { recursive: true, force: true });
      }
    }

    // Match prod-lines-check.sh's exact #1078 POSIX (LC_ALL=C) awk production-line rule:
    // count lines before the first `#[cfg(test)]` or `#[cfg(all(test, ...))]` gate.
    const countProdLines = (src) => {
      if (src.length === 0) return 0;
      const normalized = src.endsWith("\n") ? src.slice(0, -1) : src;
      let count = 0;
      for (const line of normalized.split("\n")) {
        if (/^[ \t\r\f\v]*#\[cfg\((?:test\)\]|all\(test[,\)])/.test(line)) break;
        count += 1;
      }
      return count;
    };

    const sourcesByFile = {};
    for (const rel of guarded) {
      const src = readFileSync(repoPath("pkgs/id", rel), "utf8");
      sourcesByFile[rel] = src;
      const prodLines = countProdLines(src);
      assert.ok(
        prodLines > 0 && prodLines <= 2500,
        `${rel} production lines must be within (0, 2500] per prod-lines-check.sh (got ${prodLines})`,
      );
    }

    // Enforce Epic #31813 architectural isolation: VM telemetry stays in sibling
    // vm_observability.rs and is never inlined into sandbox.rs or app_manifest.rs.
    const sandboxSrc = sourcesByFile["crates/id-worlds/src/sandbox.rs"];
    const manifestSrc = sourcesByFile["crates/id-cli/src/app_manifest.rs"];
    assert.equal(
      /\b(?:pub\s+)?(?:struct|enum)\s+(?:VmFrameMetrics|MetricSlug|RemotePhaseBreakdown)\b/.test(
        sandboxSrc,
      ),
      false,
      "sandbox.rs must not inline VmFrameMetrics, MetricSlug, or RemotePhaseBreakdown (keep in sibling vm_observability.rs)",
    );
    assert.equal(
      /\b(?:VmFrameMetrics|MetricSlug|RemotePhaseBreakdown)\b/.test(sandboxSrc),
      false,
      "sandbox.rs must not inline Epic #31813 VM telemetry types (keep in sibling vm_observability.rs)",
    );
    assert.equal(
      /\b(?:VmFrameMetrics|MetricSlug|RemotePhaseBreakdown|vm_observability)\b/.test(manifestSrc),
      false,
      "app_manifest.rs must not inline VmFrameMetrics, MetricSlug, RemotePhaseBreakdown, or vm_observability",
    );
  },
);

test(
  oracleName(
    "ORA-PERF-31724",
    "run_vm_bench.mjs --adapter executes pkgs/id-explorer/platforms/adapters/wasm4.mjs directly via Contract #3 bridge",
  ),
  () => {
    const res = runCli(process.execPath, [
      repoPath("pkgs/id/benchmarks/vm/run_vm_bench.mjs"),
      "--adapter",
      repoPath("pkgs/id-explorer/platforms/adapters/wasm4.mjs"),
      "--frames",
      "30",
      "--reps",
      "1",
    ]);
    assert.equal(
      res.status,
      0,
      `run_vm_bench.mjs --adapter failed on wasm4.mjs (M7 createAdapter/fixture bridge gap): ${res.stderr || res.stdout}`,
    );
    const suite = JSON.parse(res.stdout);
    assert.equal(suite.results.length, 1);
    assert.equal(suite.results[0].status, "ok");
  },
);
