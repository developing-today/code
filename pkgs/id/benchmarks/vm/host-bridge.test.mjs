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
        assert.equal(rec.timings.cpuWallRatio, null, "Node CPU cannot stand in for the native process");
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


function withTestHost(program, exercise, readTimeoutMs = 5000) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "vm-bridge-lines-"));
  const script = path.join(dir, "fake.cjs");
  const before = listVmbenchHostDirs();
  let host;
  try {
    fs.writeFileSync(
      script,
      `#!${process.execPath}
const fs = require("node:fs");
function reply(text) {
  const bytes = Buffer.from(text);
  let sent = 0;
  while (sent < bytes.length) sent += fs.writeSync(1, bytes, sent, bytes.length - sent);
}
function request() {
  const buf = Buffer.alloc(4096);
  let total = 0;
  for (;;) {
    const n = fs.readSync(0, buf);
    if (!n) process.exit(1);
    total += n;
    if (buf[n - 1] === 10) return total - 1;
  }
}
function wait(ms) { Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms); }
reply("READY chip8\\r\\n");
${program}
`,
      { mode: 0o700 },
    );
    host = createStdioVmHost(script, { readTimeoutMs });
    exercise(host, script + ".ready");
  } finally {
    host?.close();
    fs.rmSync(dir, { recursive: true, force: true });
    assert.deepEqual(listVmbenchHostDirs(), before, "fixture leaked a host directory");
  }
}

test("stdio bridge preserves fragmented UTF-8 and large replies without leaking stale bytes", () => {
  // A code point straddles 64 KiB. A short line follows the largest allowed
  // reply, so scanning the old newline would incorrectly terminate it.
  withTestHost(
    String.raw`
      request(); reply("a".repeat(65535) + "⋆end\r\n");
      request(); reply("b".repeat(1024 * 1024) + "\n");
      request(); reply("c".repeat(1024 * 1024 - 1) + "\r\n");
      request(); reply("short"); wait(10); reply("er\r\n");
      const n = request(); reply(n + "\n");
      request(); reply("ERR invalid_snapshot\n");
      request(); reply("BYE\n");
    `,
    (host) => {
      assert.equal(host.banner, "READY chip8");
      assert.equal(host.records(), "a".repeat(65535) + "⋆end");
      assert.equal(host.snapshot(), "b".repeat(1024 * 1024));
      assert.equal(host.records(), "c".repeat(1024 * 1024 - 1));
      assert.equal(host.dispatch("help"), "shorter");
      assert.equal(host.dispatch("x".repeat(1024 * 1024)), "1048576");
      assert.throws(() => host.restore("bad"), /restore refused: ERR invalid_snapshot/);
    },
  );
});

test("stdio bridge rejects adjacent replies, oversized lines and EOF after partial data", () => {
  // With a single outstanding command, extra bytes must never be interpreted
  // as the reply to a future request. A failed stream cannot be reused.
  for (const [body, error] of [
    [String.raw`reply("first\nsecond\n");`, /unexpected data after chip8-stdio reply/],
    [`reply("x".repeat(1024 * 1024 + 1));`, /reply exceeds maximum length/],
    [String.raw`reply("x".repeat(1024 * 1024) + "\r\n");`, /reply exceeds maximum length/],
    [`reply("partial");`, /closed its output unexpectedly/],
  ]) {
    withTestHost(`request(); ${body}`, (host) => {
      assert.throws(() => host.records(), error);
      assert.throws(() => host.snapshot(), /already closed/);
    });
  }
  for (const request of ["multiple\ncommands", "é".repeat(524289)]) {
    withTestHost("request();", (host) => {
      assert.throws(() => host.dispatch(request), /invalid chip8-stdio input line/);
    });
  }
});

test("stdio bridge rejects queued bytes and EOF at the exact scratch buffer boundary", () => {
  // A second response cannot fit in the read that consumes the first.
  for (const [tail, error] of [
    [String.raw`reply("stale\n");`, /unexpected data after chip8-stdio reply/],
    ["fs.closeSync(1);", /closed its output unexpectedly/],
  ]) {
    withTestHost(
      String.raw`
        request(); reply("z".repeat(65535) + "\n");
        ${tail}
        fs.writeFileSync(__filename + ".ready", "");
        request();
      `,
      (host, ready) => {
        assert.equal(host.records(), "z".repeat(65535));
        const wait = new Int32Array(new SharedArrayBuffer(4));
        const deadline = performance.now() + 3000;
        while (!fs.existsSync(ready) && performance.now() < deadline) Atomics.wait(wait, 0, 0, 5);
        assert.ok(fs.existsSync(ready), "child did not signal a queued line or EOF");
        assert.throws(() => host.snapshot(), error);
        assert.throws(() => host.records(), /already closed/);
      },
    );
  }
});

test("stdio bridge bounds partial replies and writes to stalled readers", () => {
  // Even continuous fragments must not reset the original timeout.
  for (const [body, command, error] of [
    [`request(); for (let i = 0; i < 350; i++) { reply("x"); wait(10); }`, "records", /timed out waiting/],
    [`wait(3500);`, "x".repeat(1024 * 1024), /timed out writing/],
  ]) {
    withTestHost(
      body,
      (host) => {
        const start = performance.now();
        assert.throws(() => host.dispatch(command), error);
        assert.ok(performance.now() - start < 3000, "stalled child held parent past deadline");
      },
      1000,
    );
  }
});
