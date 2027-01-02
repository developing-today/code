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
  cpuModel,
  parseArgs,
  runBenchmarkSuite,
  sanitizePrivacy,
} from "./run_vm_bench.mjs";
import {
  BUDGET_PROFILES,
  buildWasm4MicroModule,
  generateInputStream,
  getBuiltinWorkloads,
  loadAdapterWorkload,
  summarizeIterations,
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
    [["--frames", "01"], "--frames"],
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

test("sanitizePrivacy strips prototype-pollution and newly aligned keys without mutating prototype", () => {
  // Oracle: Prototype-pollution & aligned FORBIDDEN_PRIVACY_KEYS invariant —
  // __proto__/constructor/prototype and privateKey/sessionToken/authHeader are
  // stripped cleanly and Object.prototype / clean's prototype are untouched.
  const protoInput = JSON.parse(
    '{"__proto__":{"polluted":true},"constructor":{"bad":1},"prototype":{"bad":2},"keep":1}',
  );
  const protoRes = sanitizePrivacy(protoInput);
  assert.equal(protoRes.strippedFieldCount, 3);
  assert.equal(Object.getPrototypeOf(protoRes.clean), Object.prototype);
  assert.equal(protoRes.clean.polluted, undefined);
  assert.equal(({}).polluted, undefined);
  assert.equal(protoRes.clean.keep, 1);

  const secretRes = sanitizePrivacy({
    privateKey: "pk",
    sessionToken: "st",
    authHeader: "Bearer x",
    safe: "ok",
  });
  assert.equal(secretRes.strippedFieldCount, 3);
  assert.equal(secretRes.clean.safe, "ok");
  assert.equal("privateKey" in secretRes.clean, false);
  assert.equal("sessionToken" in secretRes.clean, false);
  assert.equal("authHeader" in secretRes.clean, false);
});

test("sanitizePrivacy handles circular objects and arrays while preserving shared DAG references", () => {
  // Oracle: Cycle-safety invariant — cyclic references never throw RangeError
  // and serialize safely to JSON as "[circular]"; shared non-cyclic refs stay intact.
  const shared = { tag: "shared" };
  const circObj = { a: 1, left: shared, right: shared };
  circObj.self = circObj;
  const circArr = [1, shared];
  circArr.push(circArr);
  circObj.arr = circArr;

  const { clean } = sanitizePrivacy(circObj);
  assert.equal(clean.a, 1);
  assert.equal(clean.self, "[circular]");
  assert.equal(clean.arr[2], "[circular]");
  assert.deepEqual(clean.left, { tag: "shared" });
  assert.deepEqual(clean.right, { tag: "shared" });
  assert.doesNotThrow(() => JSON.stringify(clean));
});

test("summarizeIterations enforces guestP95Ms rather than mean guestMs against maxGuestP95Ms", () => {
  // Oracle: 60 Hz budget contract — guestP95Ms <= 10.0 ms governs budget pass/fail
  // even when mean guestMs stays below 10.0 ms.
  const frameTimes = new Array(20).fill(2.0);
  const guestTimes = [...new Array(18).fill(1.0), 12.0, 14.0]; // mean = 2.2ms, p95 = 12.0ms
  const summary = summarizeIterations(
    [
      {
        validateMs: 0.1,
        compileMs: 0,
        coldLaunchMs: 1.0,
        frameTimes,
        guestTimes,
        guestMsAvg: guestTimes.reduce((a, b) => a + b, 0) / guestTimes.length,
        abiMsAvg: 0.1,
        renderMsAvg: 0.2,
        snapshotMs: 0.1,
        restoreMs: 0.1,
        inputToVisibleMsAvg: 2.0,
        finalDigest: "sha256:" + "a".repeat(64),
        ticksExecuted: 20,
        ticksSkipped: 0,
        peakMemoryBytes: 1024,
        fuelUsedMaxPerFrame: 10,
        artifactBytes: 16,
        audioUnderruns: 0,
      },
    ],
    BUDGET_PROFILES["60hz"],
  );
  assert.ok(summary.timings.guestMs < 10.0);
  assert.equal(summary.timings.guestP95Ms, 12);
  assert.equal(summary.budget.passed, false);
  assert.ok(summary.budget.reasons.some((r) => r.includes("guestP95Ms")));
});

test("loadAdapterWorkload verifies snapshot/restore consistency and reports honest lastFrameIsTypedArray", async () => {
  // Oracle: Contract #3 adapter honesty — corrupt restore throws, and non-typed-array
  // frame yields lastFrameIsTypedArray=false.
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "vm-bench-adapter-fix1-"));
  const badRestoreFile = path.join(tmpDir, "bad-restore.mjs");
  fs.writeFileSync(
    badRestoreFile,
    `export function createAdapter() {
      let n = 0;
      return {
        describe: () => ({ systemId: "bad-restore", profileId: "p", runtimeId: "r" }),
        validate: () => ({ ok: true }),
        load: () => { n = 1; },
        setInput: () => {},
        runFrame: () => { n += 1; return { ok: true }; },
        getFrame: () => [n, n + 1],
        snapshot: () => new Uint8Array([n]),
        restore: () => { n = 255; },
        getDiagnostics: () => ({ audioUnderruns: 0, fuelUsed: 1, memBytes: 1 }),
      };
    }\n`,
    "utf8",
  );
  const plainFrameFile = path.join(tmpDir, "plain-frame.mjs");
  fs.writeFileSync(
    plainFrameFile,
    `export function createAdapter() {
      let n = 0;
      return {
        describe: () => ({ systemId: "plain-frame", profileId: "p", runtimeId: "r" }),
        validate: () => ({ ok: true }),
        load: () => { n = 7; },
        setInput: () => {},
        runFrame: () => { n += 1; return { ok: true }; },
        getFrame: () => ({ width: 1, height: 1, pixels: [n] }),
        snapshot: () => new Uint8Array([n]),
        restore: (blob) => { n = blob[0]; },
        getDiagnostics: () => ({ audioUnderruns: 0, fuelUsed: 1, memBytes: 1 }),
      };
    }\n`,
    "utf8",
  );
  try {
    const badWorkload = await loadAdapterWorkload(badRestoreFile);
    await assert.rejects(
      () => badWorkload.runIteration(1, generateInputStream(1, 4)),
      /snapshot\/restore digest mismatch/,
    );
    const plainWorkload = await loadAdapterWorkload(plainFrameFile);
    const res = await plainWorkload.runIteration(1, generateInputStream(1, 4));
    assert.equal(res.lastFrameIsTypedArray, false);
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});

test("loadAdapterWorkload recognizes frame.rgba, unwraps { ok, envelope }, and fails closed on load/snapshot/restore errors", async () => {
  // Oracle: Contract #3 real adapter bridge — rgba Uint8Array yields
  // lastFrameIsTypedArray=true, envelope unwrapping round-trips, and any
  // { ok: false } from load/snapshot/restore throws instead of being ignored.
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "vm-bench-adapter-m7-"));
  const rgbaEnvelopeFile = path.join(tmpDir, "rgba-envelope.mjs");
  fs.writeFileSync(
    rgbaEnvelopeFile,
    `export function createAdapter() {
      let n = 0;
      const rgba = new Uint8Array(16);
      return {
        describe: () => ({ systemId: "rgba-env", profileId: "p", runtimeId: "r", limits: { maxFuelPerFrame: 5000 } }),
        validate: () => ({ ok: true }),
        load: () => { n = 3; return { ok: true }; },
        setInput: () => {},
        runFrame: () => { n += 1; rgba[0] = n & 0xff; return { ok: true, fuelUsed: 123 }; },
        getFrame: () => ({ width: 2, height: 2, rgba, dirty: true }),
        snapshot: () => ({ ok: true, envelope: { schema: "id.vm-save/v1", payload: { n } } }),
        restore: (env) => {
          if (!env || env.schema !== "id.vm-save/v1") return { ok: false, code: "bad_env" };
          n = env.payload.n;
          return { ok: true };
        },
        getDiagnostics: () => ({ audioUnderruns: 0, fuelUsed: 123, memBytes: 64 }),
      };
    }\n`,
    "utf8",
  );
  const failLoadFile = path.join(tmpDir, "fail-load.mjs");
  fs.writeFileSync(
    failLoadFile,
    `export function createAdapter() {
      return {
        describe: () => ({ systemId: "fail-load", profileId: "p", runtimeId: "r" }),
        validate: () => ({ ok: true }),
        load: () => ({ ok: false, code: "corrupt_rom", reason: "rejected" }),
        setInput: () => {},
        runFrame: () => ({ ok: true }),
        getFrame: () => new Uint8Array(4),
        snapshot: () => ({ ok: true, envelope: {} }),
        restore: () => ({ ok: true }),
        getDiagnostics: () => ({ audioUnderruns: 0, fuelUsed: 0, memBytes: 0 }),
      };
    }\n`,
    "utf8",
  );
  const failRestoreFile = path.join(tmpDir, "fail-restore.mjs");
  fs.writeFileSync(
    failRestoreFile,
    `export function createAdapter() {
      return {
        describe: () => ({ systemId: "fail-restore", profileId: "p", runtimeId: "r" }),
        validate: () => ({ ok: true }),
        load: () => ({ ok: true }),
        setInput: () => {},
        runFrame: () => ({ ok: true }),
        getFrame: () => new Uint8Array(4),
        snapshot: () => ({ ok: true, envelope: { v: 1 } }),
        restore: () => ({ ok: false, code: "digest_mismatch", reason: "mismatch" }),
        getDiagnostics: () => ({ audioUnderruns: 0, fuelUsed: 0, memBytes: 0 }),
      };
    }\n`,
    "utf8",
  );
  try {
    const okWorkload = await loadAdapterWorkload(rgbaEnvelopeFile);
    assert.equal(okWorkload.fuelLimit, 5000);
    const okRes = await okWorkload.runIteration(1, generateInputStream(1, 4));
    assert.equal(okRes.lastFrameIsTypedArray, true);
    assert.equal(okRes.fuelUsedMaxPerFrame, 123);

    const loadWorkload = await loadAdapterWorkload(failLoadFile);
    await assert.rejects(
      () => loadWorkload.runIteration(1, generateInputStream(1, 2)),
      /adapter load failed: corrupt_rom/,
    );

    const restoreWorkload = await loadAdapterWorkload(failRestoreFile);
    await assert.rejects(
      () => restoreWorkload.runIteration(1, generateInputStream(1, 2)),
      /restore failed: digest_mismatch/,
    );
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});

test("runBenchmarkSuite executes real repo adapters (wasm4, zmachine, nes, gb, gba) with fixture & core auto-resolution", async () => {
  // Oracle: M7 #31724 integration — real repo adapters auto-resolve positive
  // fixtures and Zig WASM cores, emit lastFrameIsTypedArray=true, and pass budgets.
  const repoRoot = path.resolve(path.dirname(new URL(import.meta.url).pathname), "../../../..");
  for (const name of ["wasm4", "zmachine", "nes", "gb", "gba"]) {
    const adapterPath = path.join(repoRoot, "pkgs/id-explorer/platforms/adapters", `${name}.mjs`);
    const suite = await runBenchmarkSuite({
      workload: null,
      adapter: adapterPath,
      frames: 8,
      reps: 2,
      tier: "browser-wasm",
      isolation: "isolated",
      locality: "local",
      out: null,
      help: false,
    });
    assert.equal(suite.results.length, 1);
    const rec = suite.results[0];
    assert.equal(rec.workload.systemId, name);
    assert.equal(rec.workload.ticksSkipped, 0);
    if (name === "zmachine") {
      // Oracle: the shipped Beacon story must consume guest instructions on
      // the real Zig core. A stub returning successful idle frames must fail.
      assert.equal(rec.workload.ticksExecuted, 8);
      assert.ok(rec.timings.fuelUsed > 0, "Z-machine ran no guest instructions");
      assert.equal(
        rec.workload.fixtureDigest,
        "sha256:db8c6c64b30be7fc3c9b0882cba6827a7c12710816e8df29e7ba8e9e3ffb6e65",
      );
    }
    assert.equal(rec.status, "ok", `${name} failed budget: ${JSON.stringify(rec.budget.reasons)}`);
    assert.equal(rec.workload.actualFinalDigest, rec.workload.expectedFinalDigest);
  }
});

test("run_vm_bench rejects display:'framebuffer' adapters returning non-TypedArray pixels with budget-exceeded and exit 1 while allowing text-stream adapters", async () => {
  // Oracle: Contract #3/#5 typed-framebuffer invariant — explicit framebuffer
  // adapters must return a TypedArray frame (no JSON pixel arrays), whereas
  // text-stream/tile adapters remain unaffected.
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "vm-bench-fb-typed-"));
  const jsonPixelAdapter = path.join(tmpDir, "hostile-json-pixels.mjs");
  fs.writeFileSync(
    jsonPixelAdapter,
    `export function createAdapter() {
      let n = 0;
      return {
        describe: () => ({
          systemId: "h-jsonpix",
          profileId: "p",
          runtimeId: "r",
          capabilities: { display: "framebuffer", stepMode: "frame" },
          limits: { targetHz: 60, maxFuelPerFrame: 1000 },
        }),
        validate: () => ({ ok: true }),
        load: () => { n = 1; return { ok: true }; },
        setInput: () => {},
        runFrame: () => { n += 1; return { ok: true, fuelUsed: 10 }; },
        getFrame: () => ({ width: 2, height: 2, pixels: [[255, 0, 0, 255]] }),
        snapshot: () => ({ ok: true, envelope: { n } }),
        restore: (env) => { n = env.n; return { ok: true }; },
        getDiagnostics: () => ({ audioUnderruns: 0, fuelUsed: 10, memBytes: 64 }),
      };
    }\n`,
    "utf8",
  );
  const textStreamAdapter = path.join(tmpDir, "text-stream.mjs");
  fs.writeFileSync(
    textStreamAdapter,
    `export function createAdapter() {
      let n = 0;
      return {
        describe: () => ({
          systemId: "text-ok",
          profileId: "p",
          runtimeId: "r",
          capabilities: { display: "text-stream", stepMode: "turn" },
          limits: { targetHz: 60, maxFuelPerFrame: 1000 },
        }),
        validate: () => ({ ok: true }),
        load: () => { n = 1; return { ok: true }; },
        setInput: () => {},
        sendText: () => { n += 1; return { ok: true }; },
        runFrame: () => { n += 1; return { ok: true, fuelUsed: 10 }; },
        getFrame: () => ({ text: "Room " + n }),
        snapshot: () => ({ ok: true, envelope: { n } }),
        restore: (env) => { n = env.n; return { ok: true }; },
        getDiagnostics: () => ({ audioUnderruns: 0, fuelUsed: 10, memBytes: 64 }),
      };
    }\n`,
    "utf8",
  );
  try {
    const proc = spawnSync(
      process.execPath,
      [RUNNER_PATH, "--adapter", jsonPixelAdapter, "--frames", "4", "--reps", "2"],
      { encoding: "utf8" },
    );
    assert.equal(proc.status, 1, `expected exit 1 for non-TypedArray framebuffer adapter, got ${proc.status}`);
    const parsed = JSON.parse(proc.stdout);
    const rec = parsed.results[0];
    assert.equal(rec.status, "budget-exceeded");
    assert.equal(rec.budget.passed, false);
    assert.ok(
      rec.budget.reasons.some((r) => r.includes("framebuffer adapter returned non-TypedArray frame")),
      `expected typed-framebuffer failure reason, got ${JSON.stringify(rec.budget.reasons)}`,
    );

    const textProc = spawnSync(
      process.execPath,
      [RUNNER_PATH, "--adapter", textStreamAdapter, "--frames", "4", "--reps", "2"],
      { encoding: "utf8" },
    );
    assert.equal(textProc.status, 0, `expected exit 0 for text-stream adapter: ${textProc.stderr}`);
    const textParsed = JSON.parse(textProc.stdout);
    assert.equal(textParsed.results[0].status, "ok");
    assert.equal(textParsed.results[0].budget.passed, true);

    // Intermittent bypass defense (oracle: R3 C1-R2-5 per-frame TypedArray gate):
    // JSON pixel arrays on frames 1..3 + Uint8Array on final frame 4 MUST still fail with exit 1.
    const intermittentAdapter = path.join(tmpDir, "hostile-intermittent-fb.mjs");
    fs.writeFileSync(
      intermittentAdapter,
      `export function createAdapter() {
        let n = 0;
        const finalRgba = new Uint8Array(16);
        return {
          describe: () => ({
            systemId: "h-intermittent",
            profileId: "p",
            runtimeId: "r",
            capabilities: { display: "framebuffer", stepMode: "frame" },
            limits: { targetHz: 60, maxFuelPerFrame: 1000 },
          }),
          validate: () => ({ ok: true }),
          load: () => { n = 0; return { ok: true }; },
          setInput: () => {},
          runFrame: () => { n += 1; return { ok: true, fuelUsed: 10 }; },
          getFrame: () => (n < 4 ? { width: 2, height: 2, pixels: [[255, 0, 0, 255]] } : { width: 2, height: 2, rgba: finalRgba }),
          snapshot: () => ({ ok: true, envelope: { n } }),
          restore: (env) => { n = env.n; return { ok: true }; },
          getDiagnostics: () => ({ audioUnderruns: 0, fuelUsed: 10, memBytes: 64 }),
        };
      }\n`,
      "utf8",
    );
    const interProc = spawnSync(
      process.execPath,
      [RUNNER_PATH, "--adapter", intermittentAdapter, "--frames", "4", "--reps", "2"],
      { encoding: "utf8" },
    );
    assert.equal(
      interProc.status,
      1,
      `expected exit 1 for intermittent non-TypedArray framebuffer adapter, got ${interProc.status}`,
    );
    const interParsed = JSON.parse(interProc.stdout);
    assert.equal(interParsed.results[0].status, "budget-exceeded");
    assert.equal(interParsed.results[0].budget.passed, false);
    assert.ok(
      interParsed.results[0].budget.reasons.some((r) =>
        r.includes("framebuffer adapter returned non-TypedArray frame"),
      ),
    );
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});

test("summarizeIterations budget bounds are inclusive: exactly-at-target passes, above target fails", () => {
  // Oracle: threshold policy in doc/2026-12-25_vm-native-tiers-and-perf-budgets.md §4 —
  // budgets are `<=` ceilings; only a strictly greater value exceeds the budget.
  const iteration = (frameMs, guestMs) => ({
    validateMs: 0.1, compileMs: 0, coldLaunchMs: 1.0,
    frameTimes: new Array(20).fill(frameMs),
    guestTimes: new Array(20).fill(guestMs),
    guestMsAvg: guestMs, abiMsAvg: 0.1, renderMsAvg: 0.2, snapshotMs: 0.1, restoreMs: 0.1,
    inputToVisibleMsAvg: frameMs,
    finalDigest: "sha256:" + "b".repeat(64),
    ticksExecuted: 20, ticksSkipped: 0, peakMemoryBytes: 1024,
    fuelUsedMaxPerFrame: 10, artifactBytes: 16, audioUnderruns: 0,
  });
  const p = BUDGET_PROFILES["60hz"];
  const atBound = summarizeIterations([iteration(p.targetFrameMs, p.maxGuestP95Ms)], p);
  assert.equal(atBound.budget.passed, true);
  assert.equal(atBound.timings.frameDeadlineMisses, 0);
  const frameOver = summarizeIterations([iteration(p.targetFrameMs + 0.001, 1.0)], p);
  assert.equal(frameOver.budget.passed, false);
  const guestOver = summarizeIterations([iteration(2.0, p.maxGuestP95Ms + 0.001)], p);
  assert.equal(guestOver.budget.passed, false);
});

test("CPU reference exposes only the allowed ARM fields and rejects ambiguous names", () => {
  const info = "CPU implementer : 0x41\nCPU part : 0xD0c\nSerial : private";
  assert.equal(cpuModel("unknown", "arm64", () => info), "arm64 0x41/0xd0c");
  assert.equal(cpuModel("unknown", "arm64", () => info + "\n\nCPU part : 0xd01"), "arm64 unknown");
  assert.equal(cpuModel("", "arm64", () => info.replace("0x41", "0x41private")), "arm64 unknown");
  assert.equal(cpuModel("", "arm64", () => { throw Error("unavailable"); }), "arm64 unknown");
  assert.equal(cpuModel("known CPU", "x64", () => assert.fail("unexpected read")), "known CPU");
});

test("runBenchmarkSuite emits honest nullable hostSensors without synthesizing unavailable readings", async () => {
  // Oracle: vm-result-v1.schema.json hostSensors contract — cpuTempC,
  // batteryDischargeW, and thermalStatus are present and null when unreadable.
  const { summarizeHostSensors } = await import("./resources.mjs");
  const missingRoot = path.join(os.tmpdir(), `nonexistent-sysfs-${process.pid}-${Date.now()}`);
  assert.deepEqual(summarizeHostSensors([], missingRoot), {
    cpuTempC: null,
    batteryDischargeW: null,
    thermalStatus: null,
  });
  assert.deepEqual(
    summarizeHostSensors([
      { before: { cpuTempC: 48.5, batteryDischargeW: 2.1 }, after: { cpuTempC: 51.0, batteryDischargeW: 2.4 } },
    ]),
    {
      cpuTempC: 51.0,
      batteryDischargeW: 2.4,
      thermalStatus: null,
    },
  );

  const opts = parseArgs(["--workload", "wasm4-micro-wasm", "--frames", "12", "--reps", "2"]);
  const suite = await runBenchmarkSuite(opts);
  const rec = suite.results[0];
  assert.ok(rec.hostSensors && typeof rec.hostSensors === "object");
  assert.deepEqual(Object.keys(rec.hostSensors).sort(), ["batteryDischargeW", "cpuTempC", "thermalStatus"]);
  assert.ok(
    rec.hostSensors.cpuTempC === null ||
      (typeof rec.hostSensors.cpuTempC === "number" &&
        rec.hostSensors.cpuTempC >= -40 &&
        rec.hostSensors.cpuTempC <= 150),
  );
  assert.ok(
    rec.hostSensors.batteryDischargeW === null ||
      (typeof rec.hostSensors.batteryDischargeW === "number" && rec.hostSensors.batteryDischargeW >= 0),
  );
  assert.equal(rec.hostSensors.thermalStatus, null);
});

