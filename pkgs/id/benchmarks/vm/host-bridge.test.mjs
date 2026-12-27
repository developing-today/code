/**
 * Tests for pkgs/id/benchmarks/vm/host-bridge.mjs (#32784 caveat 2, refs #31724/#31893).
 * Every test names its oracle.
 */

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  CHIP8_STDIO_BINARY_DEFAULT,
  HOST_BRIDGE_WORKLOAD_IDS,
  HostBridgeUnavailableError,
  getHostBridgeWorkloads,
  resolveChip8StdioBinary,
} from "./host-bridge.mjs";
import { parseArgs, runBenchmarkSuite } from "./run_vm_bench.mjs";

const THIS_DIR = path.dirname(fileURLToPath(import.meta.url));
const RUNNER_PATH = path.join(THIS_DIR, "run_vm_bench.mjs");
const CHECK_REGRESSION_PATH = path.join(THIS_DIR, "check_regression.py");
const BASELINES_PATH = path.join(THIS_DIR, "baselines.json");
const THRESHOLDS_PATH = path.join(THIS_DIR, "alerting-thresholds.json");
const FIXTURES_DIR = path.resolve(THIS_DIR, "../../../id-explorer/platforms/fixtures/chip8");

const ACTIVE_BINARY = process.env.CHIP8_STDIO_BINARY || CHIP8_STDIO_BINARY_DEFAULT;
const HAS_CHIP8_STDIO = fs.existsSync(ACTIVE_BINARY);

test("resolveChip8StdioBinary throws HostBridgeUnavailableError and CLI exits 2 when binary is missing", async () => {
  // Oracle: Fail-closed host-bridge contract & #3352 strict CLI exit code 2
  // when CHIP8_STDIO_BINARY points to a nonexistent path.
  const missingBin = path.join(os.tmpdir(), `nonexistent-chip8-stdio-${process.pid}-${Date.now()}`);
  assert.equal(fs.existsSync(missingBin), false);

  assert.throws(
    () => resolveChip8StdioBinary({ CHIP8_STDIO_BINARY: missingBin }),
    (err) => err instanceof HostBridgeUnavailableError && err.message.includes(missingBin),
  );

  await assert.rejects(
    () => getHostBridgeWorkloads({ CHIP8_STDIO_BINARY: missingBin }),
    (err) => err instanceof HostBridgeUnavailableError && err.message.includes(missingBin),
  );

  for (const workloadId of HOST_BRIDGE_WORKLOAD_IDS) {
    const proc = spawnSync(
      process.execPath,
      [RUNNER_PATH, "--workload", workloadId, "--frames", "4", "--reps", "1"],
      {
        encoding: "utf8",
        env: { ...process.env, CHIP8_STDIO_BINARY: missingBin },
      },
    );
    assert.equal(proc.status, 2, `expected exit 2 for missing binary on ${workloadId}, got ${proc.status}`);
    assert.ok(
      proc.stderr.includes("usage error:") && proc.stderr.includes(missingBin),
      `expected stderr to report usage error naming ${missingBin}, got: ${proc.stderr}`,
    );
  }
});

test("HOST_BRIDGE_WORKLOAD_IDS covers chip8, superchip, and xochip and fixtures satisfy invariants", () => {
  // Oracle: All 3 CHIP-8 profiles are registered; schip_hires_bench.ch8 is a
  // looping Super-CHIP hires ROM (00FF, no 00FD exit); schip_hires_smoke.ch8
  // remains untouched at its pinned manifest SHA-256.
  assert.deepEqual(
    [...HOST_BRIDGE_WORKLOAD_IDS],
    ["chip8-roc-host", "superchip-roc-host", "xochip-roc-host"],
  );

  const benchRom = fs.readFileSync(path.join(FIXTURES_DIR, "schip_hires_bench.ch8"));
  assert.ok(benchRom.byteLength >= 32 && benchRom.byteLength % 2 === 0);
  // First instruction must be 00FF (Super-CHIP 128x64 hires mode).
  assert.equal(benchRom.readUInt16BE(0), 0x00ff);
  // Must not contain 00FD (EXIT) in the instruction header before the 16x16 sprite at offset 0x20.
  for (let off = 0; off < 0x20; off += 2) {
    assert.notEqual(
      benchRom.readUInt16BE(off),
      0x00fd,
      `unexpected 00FD EXIT opcode at offset 0x${off.toString(16)}`,
    );
  }

  // Verify schip_hires_smoke.ch8 was not modified (pinned SHA-256 from manifest.json).
  const smokeRom = fs.readFileSync(path.join(FIXTURES_DIR, "schip_hires_smoke.ch8"));
  const smokeHash = crypto.createHash("sha256").update(smokeRom).digest("hex");
  assert.equal(smokeRom.byteLength, 72);
  assert.equal(smokeHash, "8103f921655679445dbed529497ee0860a61402b60b90941b77385e8c4bebec7");
});

test(
  "chip8-roc-host, superchip-roc-host, and xochip-roc-host execute deterministically and pass check_regression.py --strict-budgets",
  { skip: HAS_CHIP8_STDIO ? false : `chip8-stdio binary not built at ${ACTIVE_BINARY}` },
  async () => {
    // Oracle: Real Game.roc VM via chip8-stdio executes all 3 profiles with
    // status='ok', ticksSkipped=0, deterministic snapshot/restore digests,
    // privacy cleanliness, intact physicalPending targets, and strict-budget
    // validation exit 0 from check_regression.py.
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "vm-host-bridge-test-"));
    try {
      for (const workloadId of HOST_BRIDGE_WORKLOAD_IDS) {
        const opts = parseArgs([
          "--workload",
          workloadId,
          "--frames",
          "12",
          "--reps",
          "2",
          "--tier",
          "native",
          "--isolation",
          "isolated",
          "--locality",
          "native",
        ]);
        const suite = await runBenchmarkSuite(opts);
        assert.equal(suite.schema, "id.vm-bench-suite/v1");
        assert.equal(suite.results.length, 1);

        const rec = suite.results[0];
        assert.equal(rec.workload.id, workloadId);
        assert.equal(rec.status, "ok", `${workloadId} failed budget: ${JSON.stringify(rec.budget.reasons)}`);
        assert.equal(rec.workload.frameCount, 12);
        assert.equal(rec.workload.ticksExecuted, 12);
        assert.equal(rec.workload.ticksSkipped, 0);
        assert.match(rec.workload.actualFinalDigest, /^sha256:[0-9a-f]{64}$/);
        assert.equal(rec.workload.actualFinalDigest, rec.workload.expectedFinalDigest);
        assert.equal(rec.budget.passed, true);
        assert.equal(rec.budget.noSilentTickSkip, true);
        assert.equal(rec.privacy.sanitized, true);
        assert.equal(rec.privacy.strippedFieldCount, 0);
        assert.equal(rec.repetitions, 2);
        assert.equal(rec.p95SamplesMs.length, 2);

        // Preserve the 3 physicalPending targets (#32784).
        assert.deepEqual(
          suite.physicalPending.map((p) => p.targetId),
          ["android-webview-midrange", "android-webview-lowend", "desktop-arm64"],
        );

        // Validate emitted suite JSON against check_regression.py --strict-budgets.
        const outPath = path.join(tmpDir, `${workloadId}.json`);
        fs.writeFileSync(outPath, `${JSON.stringify(suite, null, 2)}\n`, "utf8");
        const check = spawnSync(
          "python3",
          [
            CHECK_REGRESSION_PATH,
            "--results",
            outPath,
            "--baseline",
            BASELINES_PATH,
            "--thresholds",
            THRESHOLDS_PATH,
            "--strict-budgets",
          ],
          { encoding: "utf8" },
        );
        assert.equal(
          check.status,
          0,
          `check_regression.py --strict-budgets failed for ${workloadId}:\nstdout: ${check.stdout}\nstderr: ${check.stderr}`,
        );
      }
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  },
);
