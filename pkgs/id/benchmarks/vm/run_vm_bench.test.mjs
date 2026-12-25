/**
 * Tests for pkgs/id/benchmarks/vm/run_vm_bench.mjs and workloads.mjs (#31724).
 * Every test names its oracle.
 */

import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  UsageError,
  parseArgs,
  runBenchmarkSuite,
  sanitizePrivacy,
} from "./run_vm_bench.mjs";
import {
  buildWasm4MicroModule,
  generateInputStream,
  getBuiltinWorkloads,
} from "./workloads.mjs";

const THIS_DIR = path.dirname(fileURLToPath(import.meta.url));
const RUNNER_PATH = path.join(THIS_DIR, "run_vm_bench.mjs");

test("wasm4-micro-wasm module passes WebAssembly.validate and executes with real typed framebuffer", async () => {
  // Oracle: WebAssembly MVP specification validator (WebAssembly.validate) and
  // deterministic typed-array output (no JSON/base64 per pixel).
  const bytes = buildWasm4MicroModule();
  assert.ok(bytes instanceof Uint8Array);
  assert.ok(bytes.byteLength > 0);
  assert.equal(WebAssembly.validate(bytes), true);

  const wasm4 = getBuiltinWorkloads().find((w) => w.id === "wasm4-micro-wasm");
  assert.ok(wasm4);
  const inputs = generateInputStream(wasm4.seed, 120);
  const run1 = await wasm4.runIteration(wasm4.seed, inputs);
  const run2 = await wasm4.runIteration(wasm4.seed, inputs);

  assert.equal(run1.lastFrameIsTypedArray, true);
  assert.equal(run1.finalDigest, wasm4.pinnedExpectedDigests[120]);
  assert.equal(run2.finalDigest, run1.finalDigest);
  assert.equal(run1.peakMemoryBytes, 65536);
  assert.equal(run1.ticksExecuted, 120);
  assert.equal(run1.ticksSkipped, 0);
  assert.ok(run1.coldLaunchMs >= 0 && run1.compileMs >= 0 && run1.validateMs >= 0);
});

test("chip8-micro-js produces deterministic golden SHA-256 across repeated runs", async () => {
  // Oracle: Pinned golden 120-frame SHA-256 digest and snapshot/restore roundtrip.
  const chip8 = getBuiltinWorkloads().find((w) => w.id === "chip8-micro-js");
  assert.ok(chip8);
  const inputs = generateInputStream(chip8.seed, 120);
  const run1 = await chip8.runIteration(chip8.seed, inputs);
  const run2 = await chip8.runIteration(chip8.seed, inputs);

  assert.equal(run1.lastFrameIsTypedArray, true);
  assert.equal(run1.finalDigest, chip8.pinnedExpectedDigests[120]);
  assert.equal(run2.finalDigest, run1.finalDigest);
  assert.equal(run1.ticksExecuted, 120);
  assert.equal(run1.ticksSkipped, 0);
});

test("external --adapter plugin matching Contract #3 executes end-to-end", async () => {
  // Oracle: Contract #3 adapter interface produces a valid vm-bench-result/v1
  // record with deterministic final digest across repetitions.
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "vm-bench-adapter-"));
  const adapterFile = path.join(tmpDir, "tiny-adapter.mjs");
  fs.writeFileSync(
    adapterFile,
    `export function createAdapter({ seed = 1 } = {}) {
      let state = seed >>> 0;
      let input = 0;
      const fb = new Uint8Array(16);
      return {
        fixtureBytes: new Uint8Array([0x01, 0x02, 0x03, 0x04]),
        describe() {
          return {
            systemId: "tiny-test",
            profileId: "default",
            runtimeId: "tiny-js",
            runtimeVersion: "0.1.0",
            limits: { targetHz: 60 },
            capabilities: { stepMode: "frame" },
          };
        },
        validate(bytes) {
          return bytes instanceof Uint8Array && bytes.byteLength === 4
            ? { ok: true }
            : { ok: false, code: "bad-len", reason: "expected 4 bytes" };
        },
        load(_bytes, meta) {
          state = (meta.seed ?? 1) >>> 0;
          fb.fill(0);
        },
        setInput(v) { input = v & 0xff; },
        runFrame() {
          state = (Math.imul(state ^ input, 1664525) + 1013904223) >>> 0;
          fb[0] = state & 0xff;
          return { ok: true, cycles: 1, frameDirty: true, halted: false };
        },
        getFrame() { return fb; },
        snapshot() {
          const out = new Uint8Array(20);
          new DataView(out.buffer).setUint32(0, state, true);
          out.set(fb, 4);
          return out;
        },
        restore(blob) {
          state = new DataView(blob.buffer, blob.byteOffset, blob.byteLength).getUint32(0, true);
          fb.set(blob.subarray(4, 20));
        },
        getDiagnostics() {
          return { audioUnderruns: 0, fuelUsed: 1, memBytes: 16 };
        },
      };
    }\n`,
    "utf8",
  );
  try {
    const out = execFileSync(
      process.execPath,
      [RUNNER_PATH, "--adapter", adapterFile, "--frames", "20", "--reps", "3"],
      { encoding: "utf8" },
    );
    const parsed = JSON.parse(out);
    assert.equal(parsed.schema, "id.vm-bench-suite/v1");
    assert.equal(parsed.results.length, 1);
    const rec = parsed.results[0];
    assert.equal(rec.workload.id, "adapter-tiny-test");
    assert.equal(rec.workload.actualFinalDigest, rec.workload.expectedFinalDigest);
    assert.equal(rec.remotePhases.state, "unknown");
    assert.equal(rec.remotePhases.wallEqualsCpuClaimed, false);
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});

test("sanitizePrivacy strips nested forbidden keys and counts stripped fields accurately", () => {
  // Oracle: Privacy invariant — forbidden keys never remain anywhere in output.
  const input = {
    ok: true,
    romBytes: [1, 2, 3],
    nested: {
      inputTranscript: "up,up,down",
      save_payload: "abc",
      list: [{ apiKey: "k", secret: "s", password: "p", username: "u", replayData: "r", keep: 42 }],
    },
  };
  const { clean, strippedFieldCount } = sanitizePrivacy(input);
  assert.equal(strippedFieldCount, 8);
  assert.equal(clean.ok, true);
  assert.equal(clean.nested.list[0].keep, 42);
  const serialized = JSON.stringify(clean);
  for (const forbidden of ["romBytes", "inputTranscript", "save_payload", "apiKey", "secret", "password", "username", "replayData"]) {
    assert.equal(serialized.includes(forbidden), false, `leaked key ${forbidden}`);
  }
});

test("runBenchmarkSuite emits honest unknown remotePhases and physicalPending entries", async () => {
  // Oracle: Contract #5 remote-phase honesty (wallEqualsCpuClaimed=false, nulls
  // when state='unknown') and physicalPending never extrapolated.
  const opts = parseArgs(["--workload", "wasm4-micro-wasm", "--frames", "120", "--reps", "3"]);
  const suite = await runBenchmarkSuite(opts);
  const rec = suite.results[0];
  assert.equal(rec.remotePhases.state, "unknown");
  assert.equal(rec.remotePhases.workerMs, null);
  assert.equal(rec.remotePhases.doMs, null);
  assert.equal(rec.remotePhases.d1Ms, null);
  assert.equal(rec.remotePhases.queueMs, null);
  assert.equal(rec.remotePhases.networkMs, null);
  assert.equal(rec.remotePhases.wallEqualsCpuClaimed, false);
  assert.ok(Array.isArray(suite.physicalPending) && suite.physicalPending.length === 3);
  assert.ok(suite.physicalPending.every((p) => p.status === "physical-pending" && p.measured === null));
});

test("strict #3352 CLI rejects unknown flags, positionals, valueless options, --opt=val, duplicates, bad ints, and bad tier with exit 2", () => {
  // Oracle: Operator script argument contract (#3352) — every unaccounted or
  // invalid CLI argument fails with UsageError / exit code 2 naming offending arg.
  const badCases = [
    [["--bogus"], "--bogus"],
    [["extra-positional"], "extra-positional"],
    [["--frames"], "--frames"],
    [["--frames=60"], "--frames=60"],
    [["--frames", "0"], "--frames"],
    [["--frames", "-5"], "--frames"],
    [["--frames", "abc"], "--frames"],
    [["--reps", "1", "--reps", "2"], "--reps"],
    [["--tier", "mars-vm"], "mars-vm"],
    [["--workload", "chip8-micro-js", "--adapter", "./foo.mjs"], "--adapter"],
  ];

  for (const [args, expectedToken] of badCases) {
    assert.throws(
      () => parseArgs(args),
      (err) => err instanceof UsageError && err.message.includes(expectedToken),
      `expected UsageError mentioning ${expectedToken} for args ${JSON.stringify(args)}`,
    );
    const proc = spawnSync(process.execPath, [RUNNER_PATH, ...args], { encoding: "utf8" });
    assert.equal(proc.status, 2, `expected exit 2 for args ${JSON.stringify(args)}, got ${proc.status}`);
    assert.ok(proc.stderr.includes(expectedToken), `expected stderr to mention ${expectedToken}`);
  }

  const helpProc = spawnSync(process.execPath, [RUNNER_PATH, "--help"], { encoding: "utf8" });
  assert.equal(helpProc.status, 0);
  assert.match(helpProc.stdout, /usage: run_vm_bench\.mjs/);
});
