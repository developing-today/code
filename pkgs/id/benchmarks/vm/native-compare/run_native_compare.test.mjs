/**
 * Tests for native-compare/run_native_compare.mjs (#31893). Every test names its oracle.
 */
import assert from "node:assert/strict";
import test from "node:test";
import { parseArgs } from "./run_native_compare.mjs";

test("parseArgs accepts the declared contract and applies documented defaults", () => {
  // Oracle: header contract (#3352) — defaults frames=120, reps=3, fuel=10,000,000.
  const o = parseArgs(["--bin", "b", "--workdir", "w", "--out", "o"]);
  assert.equal(o.frames, 120);
  assert.equal(o.reps, 3);
  assert.equal(o.fuel, 10_000_000);
});

test("parseArgs rejects unknown, duplicate, valueless, =form, positional and non-integer args", () => {
  // Oracle: operator script argument contract (#3352) — every unaccounted-for arg is a UsageError.
  const base = ["--bin", "b", "--workdir", "w", "--out", "o"];
  for (const bad of [
    [...base, "--nope", "1"],
    [...base, "--reps", "2", "--reps", "3"],
    ["--bin", "b", "--workdir", "w", "--out"],
    [...base, "--frames=5"],
    [...base, "stray"],
    [...base, "--reps", "0"],
    [...base, "--frames", "1.5"],
    ["--bin", "b", "--workdir", "w"],
  ]) {
    assert.throws(() => parseArgs(bad), /./, JSON.stringify(bad));
  }
});

test("Pulley must not silently use the native compiler or Wasmi", async () => {
  const { checkEngineIdentity } = await import("./run_native_compare.mjs");
  const engine = "wasmtime-interp";
  const runtimeVersion = "wasmtime-49.0.7-pulley";
  checkEngineIdentity(engine, {engine, runtimeVersion});
  assert.throws(() => checkEngineIdentity(engine, {engine: "wasmi", runtimeVersion}));
  assert.throws(() => checkEngineIdentity(engine, {engine, runtimeVersion: "wasmtime-49.0.7-cranelift-aot"}));
  assert.throws(() => checkEngineIdentity("other", {engine: "other", runtimeVersion}));
});
