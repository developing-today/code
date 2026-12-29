// Tier 3 — Cross-Feature Pairwise Interactions: Benchmarks, Diagnostics & Adapters (#31724).
// Verifies live adapter diagnostics -> diagnostics-panel.mjs -> privacy sanitization,
// run_vm_bench.mjs -> check_regression.py -> diagnostics-panel.mjs chain, CLI --adapter
// Contract #3 integration, alerting-thresholds.json <-> vm_observability.rs <-> adapters parity,
// repeatability, and DOM rendering structural parity with zero innerHTML usage.

import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import {
  getRepoRoot,
  importRepoModule,
  oracleName,
  repoPath,
  runCli,
  runPythonIsolated,
} from "../helpers/env.mjs";
import {
  CHIP8_FAMILY_SYSTEMS,
  loadSystemAdapter,
  loadSystemFixtures,
} from "../helpers/systems.mjs";

const activeTempDirs = new Set();
process.on("exit", () => {
  for (const dir of activeTempDirs) {
    try {
      rmSync(dir, { recursive: true, force: true });
    } catch {
      // Best-effort cleanup on process exit.
    }
    activeTempDirs.delete(dir);
  }
});

function makeTrackedTempDir(prefix) {
  const dir = mkdtempSync(path.join(os.tmpdir(), prefix));
  activeTempDirs.add(dir);
  return dir;
}

function removeTrackedTempDir(dir) {
  activeTempDirs.delete(dir);
  rmSync(dir, { recursive: true, force: true });
}

const STANDALONE_ADAPTERS = Object.freeze([
  "wasm4",
  "tic80",
  "uxn",
  "pico8",
  "microw8",
  "zmachine",
  "glulx",
  "vircon32",
  "zzt",
  "makecode-arcade",
  "pyxel",
  "liko12",
  "lowres-nx",
  "nes",
  "gb",
  "gbc",
  "gba",
]);

const STANDALONE_ADAPTER_MODULES = Object.freeze([
  "pkgs/id-explorer/platforms/adapters/gba.mjs",
  "pkgs/id-explorer/platforms/adapters/gb.mjs",
  "pkgs/id-explorer/platforms/adapters/glulx.mjs",
  "pkgs/id-explorer/platforms/adapters/liko12.mjs",
  "pkgs/id-explorer/platforms/adapters/lowres-nx.mjs",
  "pkgs/id-explorer/platforms/adapters/makecode-arcade.mjs",
  "pkgs/id-explorer/platforms/adapters/microw8.mjs",
  "pkgs/id-explorer/platforms/adapters/nes.mjs",
  "pkgs/id-explorer/platforms/adapters/pico8.mjs",
  "pkgs/id-explorer/platforms/adapters/pyxel.mjs",
  "pkgs/id-explorer/platforms/adapters/tic80.mjs",
  "pkgs/id-explorer/platforms/adapters/uxn.mjs",
  "pkgs/id-explorer/platforms/adapters/vircon32.mjs",
  "pkgs/id-explorer/platforms/adapters/wasm4.mjs",
  "pkgs/id-explorer/platforms/adapters/zmachine.mjs",
  "pkgs/id-explorer/platforms/adapters/zzt.mjs",
]);

function budgetClassForDescriptor(descriptor) {
  if (descriptor.capabilities.stepMode === "turn") return "turn";
  if (descriptor.limits.targetHz <= 30) return "30hz";
  return "60hz";
}

test(
  oracleName(
    "ORA-DIAG-PRIVACY",
    "live adapter.getDiagnostics() across all 17 standalone adapters flows cleanly into diagnostics-panel.mjs with zero privacy leaks and unknown remote phases",
  ),
  async () => {
    const root = getRepoRoot();
    const { validateDiagnostics } = await importRepoModule(
      "pkgs/id-explorer/platforms/adapter-contract.mjs",
    );
    const {
      FORBIDDEN_TELEMETRY_KEYS,
      buildDiagnosticSnapshot,
      renderDiagnosticsText,
      renderDiagnosticsHtml,
    } = await importRepoModule("pkgs/id-explorer/platforms/diagnostics-panel.mjs");

    for (const systemId of STANDALONE_ADAPTERS) {
      const { adapter, descriptor } = await loadSystemAdapter(root, systemId);
      const fixtures = loadSystemFixtures(root, systemId);
      const primary = fixtures.positive.find((f) => f.bytes instanceof Uint8Array);
      assert.ok(primary, `${systemId}: missing positive fixture`);

      assert.equal(adapter.load(primary.bytes, { cartId: primary.entry?.cartridgeId || `${systemId}/fx` }).ok, true);
      assert.equal(adapter.runFrame().ok, true);

      const diag = adapter.getDiagnostics();
      const diagCheck = validateDiagnostics(diag);
      assert.equal(
        diagCheck.ok,
        true,
        `${systemId}: validateDiagnostics failed: ${diagCheck.errors?.join("; ")}`,
      );

      const budgetClass = budgetClassForDescriptor(descriptor);
      const snap = buildDiagnosticSnapshot({
        ...diag,
        runtimeId: diag.runtimeId ?? descriptor.runtimeId,
        runtimeVersion: "1.0.0",
        budgetClass,
        targetFrameMs: budgetClass === "turn" ? 250.0 : budgetClass === "30hz" ? 33.3 : 16.7,
        frameBudgetMisses: diag.budgetMisses ?? 0,
        memLimitBytes: descriptor.limits.maxMemoryBytes,
        fuelLimit: descriptor.limits.maxFuelPerFrame,
        remotePhases: { state: "unknown" },
      });

      assert.equal(Object.isFrozen(snap), true);
      assert.equal(snap.systemId, descriptor.systemId);
      assert.equal(snap.profileId, descriptor.profileId);
      assert.equal(snap.privacy.sanitized, true);
      assert.equal(
        snap.privacy.strippedCount,
        0,
        `${systemId}: live adapter diagnostics must not contain forbidden privacy keys`,
      );
      assert.equal(snap.remotePhases.state, "unknown");
      assert.equal(snap.remotePhases.wallEqualsCpuClaimed, false);
      for (const phase of ["workerMs", "doMs", "d1Ms", "queueMs", "networkMs"]) {
        assert.equal(snap.remotePhases[phase], null, `${systemId}: local remotePhases.${phase} must be null`);
      }

      const text = renderDiagnosticsText(snap);
      const html = renderDiagnosticsHtml(snap);
      assert.match(text, new RegExp(`System / Profile: ${descriptor.systemId} / ${descriptor.profileId}`));
      assert.match(text, /Remote State: unknown/);
      assert.match(text, /Remote Worker: unknown/);
      assert.match(html, /role="region"/);
      assert.match(html, /aria-label="VM Performance Diagnostics"/);
      for (const forbidden of FORBIDDEN_TELEMETRY_KEYS) {
        if (forbidden === "__proto__" || forbidden === "constructor" || forbidden === "prototype") continue;
        assert.equal(text.includes(forbidden), false, `${systemId}: forbidden key '${forbidden}' leaked in text`);
        assert.equal(html.includes(forbidden), false, `${systemId}: forbidden key '${forbidden}' leaked in HTML`);
      }
      adapter.eject();
    }
  },
);

test(
  oracleName(
    "ORA-PERF-31724",
    "run_vm_bench.mjs --workload all -> check_regression.py -> diagnostics-panel.mjs end-to-end telemetry chain",
  ),
  async () => {
    const {
      buildDiagnosticSnapshot,
      renderDiagnosticsText,
      renderDiagnosticsHtml,
    } = await importRepoModule("pkgs/id-explorer/platforms/diagnostics-panel.mjs");
    const schema = JSON.parse(
      readFileSync(repoPath("pkgs/id/benchmarks/vm/vm-result-v1.schema.json"), "utf8"),
    );

    const tmpDir = makeTrackedTempDir("e2e-t3-bench-chain-");
    try {
      const resultsPath = path.join(tmpDir, "bench-results.json");
      const benchRes = runCli(process.execPath, [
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
      assert.equal(benchRes.status, 0, `run_vm_bench.mjs failed: ${benchRes.stderr}`);

      const regRes = runPythonIsolated([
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
        regRes.status,
        0,
        `check_regression.py failed (exit ${regRes.status}):\nstdout: ${regRes.stdout}\nstderr: ${regRes.stderr}`,
      );

      const suite = JSON.parse(readFileSync(resultsPath, "utf8"));
      assert.equal(suite.schema, "id.vm-bench-suite/v1");
      assert.equal(suite.results.length, 2);
      assert.equal(suite.physicalPending.length, 3);

      for (const r of suite.results) {
        for (const reqKey of schema.required) {
          assert.ok(reqKey in r, `benchmark result missing schema key '${reqKey}'`);
        }
        assert.equal(r.workload.actualFinalDigest, r.workload.expectedFinalDigest);
        assert.equal(r.workload.ticksSkipped, 0);
        assert.equal(r.budget.passed, true);
        assert.equal(
          typeof r.target.buildId,
          "string",
          "benchmark result must include non-empty r.target.buildId",
        );
        assert.ok(r.target.buildId.length > 0, "r.target.buildId must be non-empty");
        assert.equal(
          typeof r.target.runtimeVersion,
          "string",
          "benchmark result must include non-empty r.target.runtimeVersion",
        );
        assert.ok(r.target.runtimeVersion.length > 0, "r.target.runtimeVersion must be non-empty");
        assert.match(
          String(r.target.guestHash ?? ""),
          /^sha256:[0-9a-f]{64}$/,
          `expected r.target.guestHash sha256:<64-hex>, got ${JSON.stringify(r.target.guestHash)}`,
        );

        const snap = buildDiagnosticSnapshot({
          buildId: r.target.buildId,
          runtimeId: r.target.tier,
          runtimeVersion: r.target.runtimeVersion,
          systemId: r.workload.systemId,
          profileId: r.workload.profileId,
          guestHash: r.target.guestHash,
          budgetClass: r.budget.budgetClass,
          targetFrameMs: r.budget.targetFrameMs,
          frameMs: r.timings.warmFrameP95Ms,
          guestMs: r.timings.guestMs,
          abiMs: r.timings.abiMs,
          renderMs: r.timings.renderMs,
          coldLaunchMs: r.timings.coldLaunchMs,
          saveMs: r.timings.snapshotMs,
          inputLatencyMs: r.timings.inputToVisibleMs,
          remotePhases: r.remotePhases,
        });
        assert.equal(snap.buildId, r.target.buildId);
        assert.equal(snap.runtimeVersion, r.target.runtimeVersion);
        assert.equal(snap.guestHash, r.target.guestHash);
        assert.equal(snap.privacy.sanitized, true);
        assert.equal(snap.privacy.strippedCount, 0);
        assert.equal(snap.remotePhases.state, "unknown");
        assert.equal(snap.remotePhases.wallEqualsCpuClaimed, false);

        const text = renderDiagnosticsText(snap);
        const html = renderDiagnosticsHtml(snap);
        assert.ok(
          text.includes(`Build ID: ${r.target.buildId}`),
          `renderDiagnosticsText missing Build ID '${r.target.buildId}'`,
        );
        assert.ok(
          text.includes(`Guest Hash: ${r.target.guestHash}`),
          `renderDiagnosticsText missing Guest Hash '${r.target.guestHash}'`,
        );
        assert.match(text, /Remote State: unknown/);
        assert.match(text, /Privacy Sanitized: yes \(stripped 0\)/);
        assert.match(html, /<section role="region" aria-label="VM Performance Diagnostics">/);
      }
    } finally {
      removeTrackedTempDir(tmpDir);
    }
  },
);

test(
  oracleName(
    "ORA-PERF-31724",
    "run_vm_bench.mjs --adapter executes all 16 standalone Contract #3 adapter modules under check_regression.py --strict-budgets",
  ),
  () => {
    const failures = [];
    const tmpDir = makeTrackedTempDir("e2e-t3-adapters-strict-");
    const baselinePath = repoPath("pkgs/id/benchmarks/vm/baselines.json");
    const thresholdsPath = repoPath("pkgs/id/benchmarks/vm/alerting-thresholds.json");
    const checkScript = repoPath("pkgs/id/benchmarks/vm/check_regression.py");

    try {
      for (const rel of STANDALONE_ADAPTER_MODULES) {
        const sys = path.basename(rel, ".mjs");
        const outPath = path.join(tmpDir, `${sys}.json`);
        const res = runCli(process.execPath, [
          repoPath("pkgs/id/benchmarks/vm/run_vm_bench.mjs"),
          "--adapter",
          repoPath(rel),
          "--frames",
          "35",
          "--reps",
          "2",
          "--out",
          outPath,
        ]);
        if (res.status !== 0) {
          failures.push(`${rel}: exit=${res.status} (${(res.stderr || res.stdout).trim()})`);
          continue;
        }
        const suite = JSON.parse(readFileSync(outPath, "utf8"));
        if (!suite?.results?.[0] || suite.results[0].status !== "ok") {
          failures.push(`${rel}: unexpected suite status ${JSON.stringify(suite?.results?.[0]?.status)}`);
          continue;
        }
        if (suite.results[0].budget?.passed !== true) {
          failures.push(`${rel}: budget failed (${JSON.stringify(suite.results[0].budget)})`);
          continue;
        }

        const regRes = runPythonIsolated([
          checkScript,
          "--results",
          outPath,
          "--baseline",
          baselinePath,
          "--thresholds",
          thresholdsPath,
          "--strict-budgets",
        ]);
        if (regRes.status !== 0) {
          failures.push(
            `${rel}: strict-budget gate failed (exit=${regRes.status}): ${(regRes.stderr || regRes.stdout).trim()}`,
          );
        }
      }

      // Also verify all 16 committed 120-frame adapter evidence files pass --strict-budgets
      // against baselines.json with 0 failures and 0 NO-BASELINE notices.
      for (const rel of STANDALONE_ADAPTER_MODULES) {
        const sys = path.basename(rel, ".mjs");
        const evidencePath = repoPath(`pkgs/id/benchmarks/vm/evidence/31893/adapters/${sys}.json`);
        const regRes = runPythonIsolated([
          checkScript,
          "--results",
          evidencePath,
          "--baseline",
          baselinePath,
          "--thresholds",
          thresholdsPath,
          "--strict-budgets",
        ]);
        const combined = `${regRes.stdout}\n${regRes.stderr}`;
        if (regRes.status !== 0) {
          failures.push(`${sys} evidence: strict-budget gate failed (exit=${regRes.status}): ${combined.trim()}`);
        } else if (combined.includes("NO-BASELINE")) {
          failures.push(`${sys} evidence: unexpected NO-BASELINE notice: ${combined.trim()}`);
        } else if (combined.includes("INCOMPARABLE")) {
          failures.push(`${sys} evidence: unexpected INCOMPARABLE notice: ${combined.trim()}`);
        }
      }
    } finally {
      removeTrackedTempDir(tmpDir);
    }

    assert.deepEqual(
      failures,
      [],
      `run_vm_bench.mjs --adapter Contract #3 strict-budget failures:\n${failures.join("\n")}`,
    );
  },
);

test(
  oracleName(
    "ORA-DIAG-PRIVACY",
    "adapter getDiagnostics() + validateDiagnostics() + diagnostics-panel.mjs reject and strip injected privacy secrets",
  ),
  async () => {
    const root = getRepoRoot();
    const { validateDiagnostics } = await importRepoModule(
      "pkgs/id-explorer/platforms/adapter-contract.mjs",
    );
    const {
      buildDiagnosticSnapshot,
      renderDiagnosticsText,
      renderDiagnosticsHtml,
    } = await importRepoModule("pkgs/id-explorer/platforms/diagnostics-panel.mjs");

    const { adapter } = await loadSystemAdapter(root, "wasm4");
    const fixtures = loadSystemFixtures(root, "wasm4");
    const primary = fixtures.positive.find((f) => f.bytes instanceof Uint8Array);
    assert.equal(adapter.load(primary.bytes, { cartId: primary.entry.cartridgeId }).ok, true);
    assert.equal(adapter.runFrame().ok, true);

    const liveDiag = adapter.getDiagnostics();
    assert.equal(validateDiagnostics(liveDiag).ok, true);

    const secrets = [
      "SECRET_ROM_PAYLOAD_999",
      "SECRET_USER_TRANSCRIPT_888",
      "sk-live-secret-api-key-777",
      "SAVE_BLOB_CONFIDENTIAL_666",
      "user_private_email@example.invalid",
      "Bearer top-secret-auth-555",
    ];
    const poisoned = {
      ...liveDiag,
      romBytes: secrets[0],
      inputTranscript: secrets[1],
      apiKey: secrets[2],
      savePayload: secrets[3],
      email: secrets[4],
      "auth-header": secrets[5],
    };

    const contractCheck = validateDiagnostics(poisoned);
    assert.equal(
      contractCheck.ok,
      false,
      "validateDiagnostics() MUST reject diagnostics containing forbidden privacy keys",
    );

    const snap = buildDiagnosticSnapshot(poisoned);
    assert.equal(snap.privacy.sanitized, true);
    assert.ok(
      snap.privacy.strippedCount >= 6,
      `expected >=6 stripped privacy keys, got ${snap.privacy.strippedCount}`,
    );
    assert.equal(poisoned.apiKey, secrets[2], "buildDiagnosticSnapshot must not mutate caller object");

    const text = renderDiagnosticsText(snap);
    const html = renderDiagnosticsHtml(snap);
    for (const secret of secrets) {
      assert.equal(text.includes(secret), false, `secret '${secret}' leaked into diagnostics text`);
      assert.equal(html.includes(secret), false, `secret '${secret}' leaked into diagnostics HTML`);
    }
    adapter.eject();
  },
);

test(
  oracleName(
    "ORA-PERF-31724",
    "alerting-thresholds.json budgets align with real adapter targetHz/stepMode and vm_observability.rs BudgetClass constants",
  ),
  async () => {
    const root = getRepoRoot();
    const thresholds = JSON.parse(
      readFileSync(repoPath("pkgs/id/benchmarks/vm/alerting-thresholds.json"), "utf8"),
    );
    const obsRs = readFileSync(
      repoPath("pkgs/id/crates/id-worlds/src/vm_observability.rs"),
      "utf8",
    );

    // Cross-check Rust BudgetClass constants against alerting-thresholds.json.
    assert.match(obsRs, /Self::Hz60\s*=>\s*16\.7/);
    assert.match(obsRs, /Self::Hz30\s*=>\s*33\.3/);
    assert.match(obsRs, /Self::Turn\s*=>\s*250\.0/);
    assert.match(obsRs, /Self::Hz60\s*=>\s*10\.0/);
    assert.match(obsRs, /Self::Hz30\s*=>\s*20\.0/);
    assert.match(obsRs, /Self::Turn\s*=>\s*150\.0/);

    assert.equal(thresholds.frameBudgets["60hz"].fullFrameMs, 16.7);
    assert.equal(thresholds.frameBudgets["60hz"].guestP95Ms, 10.0);
    assert.equal(thresholds.frameBudgets["30hz"].fullFrameMs, 33.3);
    assert.equal(thresholds.frameBudgets["30hz"].guestP95Ms, 20.0);
    assert.equal(thresholds.frameBudgets.turn.fullFrameMs, 250.0);
    assert.equal(thresholds.frameBudgets.turn.guestP95Ms, 150.0);

    // Cross-check all 20 adapters' declared targetHz/stepMode against a valid budget class.
    const seenClasses = new Set();
    for (const systemId of [...STANDALONE_ADAPTERS, ...CHIP8_FAMILY_SYSTEMS]) {
      const { descriptor } = await loadSystemAdapter(root, systemId);
      const cls = budgetClassForDescriptor(descriptor);
      seenClasses.add(cls);
      const budget = thresholds.frameBudgets[cls];
      assert.ok(budget, `${systemId}: mapped budget class '${cls}' missing in alerting-thresholds.json`);
      if (cls === "60hz") {
        assert.equal(descriptor.limits.targetHz, 60);
        assert.ok(1000 / descriptor.limits.targetHz <= budget.fullFrameMs);
      } else if (cls === "30hz") {
        assert.equal(descriptor.limits.targetHz, 30);
        assert.ok(1000 / descriptor.limits.targetHz <= budget.fullFrameMs + 0.05);
      } else if (cls === "turn") {
        assert.equal(descriptor.capabilities.stepMode, "turn");
        assert.equal(budget.actionLatencyMs, 250.0);
      }
    }
    assert.deepEqual(
      [...seenClasses].sort(),
      ["30hz", "60hz", "turn"],
      "registered adapters must cover all three budget classes (60hz, 30hz, turn)",
    );
  },
);

test(
  oracleName(
    "ORA-PERF-31724",
    "run_vm_bench.mjs chip8-micro-js and wasm4-micro-wasm produce bit-for-bit repeatable digests and non-zero timings across two runs",
  ),
  () => {
    const benchPath = repoPath("pkgs/id/benchmarks/vm/run_vm_bench.mjs");
    for (const workload of ["chip8-micro-js", "wasm4-micro-wasm"]) {
      const run1 = runCli(process.execPath, [
        benchPath,
        "--workload",
        workload,
        "--frames",
        "120",
        "--reps",
        "2",
      ]);
      const run2 = runCli(process.execPath, [
        benchPath,
        "--workload",
        workload,
        "--frames",
        "120",
        "--reps",
        "2",
      ]);
      assert.equal(run1.status, 0, `${workload} run 1 failed: ${run1.stderr}`);
      assert.equal(run2.status, 0, `${workload} run 2 failed: ${run2.stderr}`);

      const r1 = JSON.parse(run1.stdout).results[0];
      const r2 = JSON.parse(run2.stdout).results[0];
      assert.equal(r1.workload.actualFinalDigest, r2.workload.actualFinalDigest);
      assert.equal(r1.workload.actualFinalDigest, r1.workload.expectedFinalDigest);
      assert.equal(r1.workload.ticksSkipped, 0);
      assert.equal(r2.workload.ticksSkipped, 0);
      assert.ok(Number.isFinite(r1.timings.warmFrameP50Ms) && r1.timings.warmFrameP50Ms > 0);
      assert.ok(Number.isFinite(r2.timings.warmFrameP50Ms) && r2.timings.warmFrameP50Ms > 0);
      assert.ok(r1.timings.warmFrameP95Ms >= r1.timings.warmFrameP50Ms);
      assert.ok(r2.timings.warmFrameP95Ms >= r2.timings.warmFrameP50Ms);
    }
  },
);

test(
  oracleName(
    "ORA-DIAG-PRIVACY",
    "renderDiagnosticsDom matches renderDiagnosticsHtml structurally across all 30 rows with zero innerHTML writes",
  ),
  async () => {
    const {
      buildDiagnosticSnapshot,
      renderDiagnosticsHtml,
      renderDiagnosticsDom,
      escapeHtml,
    } = await importRepoModule("pkgs/id-explorer/platforms/diagnostics-panel.mjs");

    const snap = buildDiagnosticSnapshot({
      buildId: "build-<safe>&1",
      runtimeId: "wasm4",
      runtimeVersion: "1.0.0",
      systemId: "wasm4",
      profileId: "wasm4-v1",
      guestHash: "f5bfd2be3af8",
      budgetClass: "60hz",
      targetFrameMs: 16.7,
      fps: 60,
      frameMs: 0.912,
      guestMs: 0.451,
      abiMs: 0.095,
      renderMs: 0.184,
      remotePhases: { state: "unknown" },
    });

    const html = renderDiagnosticsHtml(snap);

    const syntheticDoc = {
      createElement(tag) {
        const el = {
          tag,
          attrs: {},
          children: [],
          textContent: "",
          setAttribute(k, v) {
            this.attrs[k] = String(v);
          },
          appendChild(child) {
            this.children.push(child);
            return child;
          },
        };
        Object.defineProperty(el, "innerHTML", {
          get() {
            throw new Error("renderDiagnosticsDom must NEVER read innerHTML");
          },
          set() {
            throw new Error("renderDiagnosticsDom must NEVER assign innerHTML");
          },
          enumerable: false,
        });
        return el;
      },
    };

    const dom = renderDiagnosticsDom(snap, syntheticDoc);
    assert.equal(dom.tag, "section");
    assert.equal(dom.attrs.role, "region");
    assert.equal(dom.attrs["aria-label"], "VM Performance Diagnostics");
    assert.equal(dom.children.length, 2);
    assert.equal(dom.children[0].tag, "h2");
    assert.equal(dom.children[0].textContent, "VM Performance Diagnostics");

    const dl = dom.children[1];
    assert.equal(dl.tag, "dl");
    assert.equal(dl.children.length, 60, "expected 30 dt + 30 dd nodes");

    // Serialize synthetic DOM using escapeHtml and verify exact parity with renderDiagnosticsHtml.
    const serializedItems = [];
    for (let i = 0; i < dl.children.length; i += 2) {
      const dt = dl.children[i];
      const dd = dl.children[i + 1];
      assert.equal(dt.tag, "dt");
      assert.equal(dd.tag, "dd");
      serializedItems.push(`<dt>${escapeHtml(dt.textContent)}</dt><dd>${escapeHtml(dd.textContent)}</dd>`);
    }
    const serialized = `<section role="${escapeHtml(dom.attrs.role)}" aria-label="${escapeHtml(dom.attrs["aria-label"])}"><h2>${escapeHtml(dom.children[0].textContent)}</h2><dl>${serializedItems.join("")}</dl></section>`;
    assert.equal(serialized, html, "renderDiagnosticsDom structure must exactly match renderDiagnosticsHtml");
  },
);
