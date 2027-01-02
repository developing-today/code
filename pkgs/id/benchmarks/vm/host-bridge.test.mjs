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
import { performance } from "node:perf_hooks";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  HOST_BRIDGE_WORKLOAD_IDS,
  HostBridgeUnavailableError,
  createStdioVmHost,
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
  async () => {
    // Oracle: an executable matching this Linux runner's ELF architecture
    // is mandatory. Do not let binfmt emulation masquerade as a native result.
    const binary = resolveChip8StdioBinary();
    if (process.platform === "linux") {
      const machine = { x64: 62, arm64: 183 }[process.arch]; // EM_X86_64, EM_AARCH64
      assert.ok(machine, `unsupported native architecture: ${process.arch}`);
      const elf = fs.readFileSync(binary);
      assert.equal(elf.subarray(0, 6).toString("hex"), "7f454c460201", "expected ELF64 little endian");
      assert.equal(elf.readUInt16LE(18), machine, "chip8-stdio target differs from runner");
    }
    // Oracle: Real Game.roc VM via chip8-stdio executes all 3 profiles with
    // status='ok', ticksSkipped=0, deterministic snapshot/restore digests,
    // privacy cleanliness, intact physicalPending targets, and strict-budget
    // validation exit 0 from check_regression.py.
    // In CI, retain validated benchmark records for comparison and review.
    const evidenceDir = process.env.VM_BENCH_STDIO_DIR;
    const frames = evidenceDir ? 120 : 12;
    const repetitions = evidenceDir ? 3 : 2;
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "vm-host-bridge-test-"));
    try {
      for (const workloadId of HOST_BRIDGE_WORKLOAD_IDS) {
        const opts = parseArgs([
          "--workload",
          workloadId,
          "--frames",
          String(frames),
          "--reps",
          String(repetitions),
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
        assert.equal(rec.workload.frameCount, frames);
        if (process.platform === "linux") {
          assert.ok(
            typeof rec.timings.cpuWallRatio === "number" &&
              Number.isFinite(rec.timings.cpuWallRatio) &&
              rec.timings.cpuWallRatio >= 0,
            `expected genuine child cpuWallRatio on Linux, got ${rec.timings.cpuWallRatio}`,
          );
        } else {
          assert.ok(
            rec.timings.cpuWallRatio === null ||
              (typeof rec.timings.cpuWallRatio === "number" && rec.timings.cpuWallRatio >= 0),
          );
        }
        assert.equal(rec.workload.ticksExecuted, frames);
        assert.equal(rec.workload.ticksSkipped, 0);
        assert.match(rec.workload.actualFinalDigest, /^sha256:[0-9a-f]{64}$/);
        assert.equal(rec.workload.actualFinalDigest, rec.workload.expectedFinalDigest);
        assert.equal(rec.budget.passed, true);
        assert.equal(rec.budget.noSilentTickSkip, true);
        assert.equal(rec.privacy.sanitized, true);
        assert.equal(rec.privacy.strippedFieldCount, 0);
        assert.equal(rec.repetitions, repetitions);
        assert.equal(rec.p95SamplesMs.length, repetitions);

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
        if (evidenceDir) {
          fs.mkdirSync(evidenceDir, { recursive: true });
          fs.copyFileSync(outPath, path.join(evidenceDir, `${workloadId}.json`));
        }
      }
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  },
);

function listVmbenchHostDirs() {
  return fs
    .readdirSync(os.tmpdir())
    .filter((name) => name.startsWith("vmbench-host-"))
    .sort();
}

test("resolveChip8StdioBinary rejects directories and non-executable files with HostBridgeUnavailableError and CLI exit 2", () => {
  // Oracle: #3352 strict CLI contract requires exit 2 (HostBridgeUnavailableError)
  // when CHIP8_STDIO_BINARY points to a directory (/tmp) or non-executable file (chmod 644).
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "vm-host-bridge-broken-bin-"));
  try {
    // 1. Directory path (/tmp)
    const dirBin = os.tmpdir();
    assert.throws(
      () => resolveChip8StdioBinary({ CHIP8_STDIO_BINARY: dirBin }),
      (err) => err instanceof HostBridgeUnavailableError && err.message.includes(dirBin),
    );
    const dirProc = spawnSync(
      process.execPath,
      [RUNNER_PATH, "--workload", "chip8-roc-host", "--frames", "4", "--reps", "1"],
      {
        encoding: "utf8",
        env: { ...process.env, CHIP8_STDIO_BINARY: dirBin },
        timeout: 5000,
      },
    );
    assert.equal(dirProc.status, 2, `expected exit 2 for directory binary, got ${dirProc.status}: ${dirProc.stderr}`);
    assert.ok(
      dirProc.stderr.includes("usage error:") && dirProc.stderr.includes(dirBin),
      `expected usage error naming ${dirBin}, got: ${dirProc.stderr}`,
    );

    // 2. Non-executable file (chmod 644)
    const nonExecBin = path.join(tmpDir, "non-exec.sh");
    fs.writeFileSync(nonExecBin, "#!/bin/sh\necho 'READY chip8'\n", { mode: 0o644 });
    fs.chmodSync(nonExecBin, 0o644);
    assert.throws(
      () => resolveChip8StdioBinary({ CHIP8_STDIO_BINARY: nonExecBin }),
      (err) => err instanceof HostBridgeUnavailableError && err.message.includes(nonExecBin),
    );
    const nonExecProc = spawnSync(
      process.execPath,
      [RUNNER_PATH, "--workload", "chip8-roc-host", "--frames", "4", "--reps", "1"],
      {
        encoding: "utf8",
        env: { ...process.env, CHIP8_STDIO_BINARY: nonExecBin },
        timeout: 5000,
      },
    );
    assert.equal(
      nonExecProc.status,
      2,
      `expected exit 2 for non-executable binary, got ${nonExecProc.status}: ${nonExecProc.stderr}`,
    );
    assert.ok(
      nonExecProc.stderr.includes("usage error:") && nonExecProc.stderr.includes(nonExecBin),
      `expected usage error naming ${nonExecBin}, got: ${nonExecProc.stderr}`,
    );
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});

test("createStdioVmHost fails fast without hanging or leaking /tmp/vmbench-host-* on bad banner, immediate crash, and mid-session crash", () => {
  // Oracle: Parent holds no write handle to outPath FIFO and cleans up FDs/dir in
  // try/catch + close(), so bad banners, immediate crashes, and mid-session crashes
  // all fail in <2s with 0 leaked /tmp/vmbench-host-* directories.
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "vm-host-bridge-crash-"));
  try {
    // 1. Bad banner script
    const badBannerScript = path.join(tmpDir, "bad-banner.sh");
    fs.writeFileSync(badBannerScript, '#!/bin/sh\necho "BOGUS BANNER"\nsleep 30\n', { mode: 0o700 });
    fs.chmodSync(badBannerScript, 0o700);
    const beforeBadBanner = listVmbenchHostDirs();
    const t0 = performance.now();
    assert.throws(
      () => createStdioVmHost(badBannerScript),
      /unexpected chip8-stdio banner: "BOGUS BANNER"/,
    );
    assert.ok(
      performance.now() - t0 < 2000,
      `bad-banner failure took too long: ${(performance.now() - t0).toFixed(1)}ms`,
    );
    assert.deepEqual(listVmbenchHostDirs(), beforeBadBanner, "bad-banner leaked /tmp/vmbench-host-* dir");

    // 2. Immediate crash script (exit 1)
    const immediateCrashScript = path.join(tmpDir, "immediate-crash.sh");
    fs.writeFileSync(immediateCrashScript, "#!/bin/sh\nexit 1\n", { mode: 0o700 });
    fs.chmodSync(immediateCrashScript, 0o700);
    const beforeCrash = listVmbenchHostDirs();
    const t1 = performance.now();
    assert.throws(
      () => createStdioVmHost(immediateCrashScript),
      /chip8-stdio closed its output unexpectedly/,
    );
    assert.ok(
      performance.now() - t1 < 2000,
      `immediate-crash failure took too long: ${(performance.now() - t1).toFixed(1)}ms`,
    );
    assert.deepEqual(listVmbenchHostDirs(), beforeCrash, "immediate-crash leaked /tmp/vmbench-host-* dir");

    // 3. Mid-session crash script
    const midCrashScript = path.join(tmpDir, "mid-crash.sh");
    fs.writeFileSync(
      midCrashScript,
      '#!/bin/sh\necho "READY chip8"\nread -r line\nexit 1\n',
      { mode: 0o700 },
    );
    fs.chmodSync(midCrashScript, 0o700);
    const beforeMid = listVmbenchHostDirs();
    const host = createStdioVmHost(midCrashScript);
    try {
      const t2 = performance.now();
      assert.throws(
        () => host.dispatch("records"),
        /chip8-stdio closed its output unexpectedly/,
      );
      assert.ok(
        performance.now() - t2 < 2000,
        `mid-session crash took too long: ${(performance.now() - t2).toFixed(1)}ms`,
      );
    } finally {
      host.close();
    }
    assert.deepEqual(listVmbenchHostDirs(), beforeMid, "mid-session crash leaked /tmp/vmbench-host-* dir");
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});

test("readChildProcessCpuUs parses Linux /proc/<pid>/schedstat and /proc/<pid>/stat and returns null when unreadable", async () => {
  // Oracle: Genuine child CPU reader prefers nanosecond schedstat, falls back to
  // stat utime+stime ticks, and returns null when neither file exists (never synthesizes).
  const { readChildProcessCpuUs } = await import("./host-bridge.mjs");
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "vm-proc-cpu-"));
  try {
    assert.equal(readChildProcessCpuUs(0, root), null);
    assert.equal(readChildProcessCpuUs(99999, root), null);

    fs.mkdirSync(path.join(root, "101"), { recursive: true });
    fs.writeFileSync(path.join(root, "101", "schedstat"), "2500000 100000 5\n", "utf8");
    assert.equal(readChildProcessCpuUs(101, root), 2500);

    fs.mkdirSync(path.join(root, "102"), { recursive: true });
    // Field 2 has spaces/parens to verify lastIndexOf(')') parsing; fields 14 (utime)=12, 15 (stime)=3.
    fs.writeFileSync(
      path.join(root, "102", "stat"),
      "102 (chip8 (stdio)) R 1 1 1 0 -1 0 0 0 0 0 12 3 0 0 20 0 1 0 0\n",
      "utf8",
    );
    const statUs = readChildProcessCpuUs(102, root);
    assert.ok(typeof statUs === "number" && statUs > 0);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});


