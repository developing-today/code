// Offline unit tests for the live-deployment E2E CLI argument contract (#3352).
// Verifies strict option parsing and exit code 2 before any network or browser side effects.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  DEFAULT_LIVE_BASE_URL,
  LIVE_CABINET_TARGETS,
  checkPhaseProbe,
  retryTimingCohort,
  checkCabinetEvidence,
  verifyVersion,
  UsageError,
  parseCliArgs,
} from "./live_deployment_e2e.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const SCRIPT_PATH = path.join(HERE, "live_deployment_e2e.mjs");

function runCli(args, env = process.env) {
  return spawnSync(process.execPath, [SCRIPT_PATH, ...args], {
    encoding: "utf8",
    timeout: 15000,
    env,
  });
}

test("ORA-CLI-3352: default options honor LIVE_BASE_URL and strip trailing slashes", () => {
  const defaultOpts = parseCliArgs([], {});
  assert.equal(defaultOpts.baseUrl, DEFAULT_LIVE_BASE_URL);
  assert.equal(defaultOpts.timeoutMs, 20000);
  assert.equal(defaultOpts.jsonPath, null);
  assert.equal(defaultOpts.help, false);

  const envOpts = parseCliArgs([], { LIVE_BASE_URL: "https://example.workers.dev///" });
  assert.equal(envOpts.baseUrl, "https://example.workers.dev");

  const cliOverride = parseCliArgs(
    ["--base-url", "https://override.example.com/", "--timeout-ms", "15000"],
    { LIVE_BASE_URL: "https://ignored.example.com" },
  );
  assert.equal(cliOverride.baseUrl, "https://override.example.com");
  assert.equal(cliOverride.timeoutMs, 15000);
});

test("ORA-CLI-3352: --help prints usage and exits 0 without network calls", () => {
  const res = runCli(["--help"]);
  assert.equal(res.status, 0);
  assert.match(res.stdout, /Usage:/);
  assert.match(res.stdout, /--base-url/);
});

test("ORA-CLI-3352: rejects unknown flags, --opt=value, duplicates, positionals, bad URLs, bad timeouts, and --help combos with exit 2", () => {
  const invalidCases = [
    ["--bogus"],
    ["--expected-sha", "abcd123"],
    ["--expected-sha", "a".repeat(39) + "g"],
    ["--expected-sha", "a".repeat(40), "--expected-sha", "b".repeat(40)],
    ["-h"],
    ["--base-url=https://example.com"],
    ["--timeout-ms=5000"],
    ["--base-url", "https://example.com", "--base-url", "https://other.com"],
    ["--help", "--base-url", "https://example.com"],
    ["stray-positional"],
    ["--base-url"],
    ["--base-url", "--timeout-ms"],
    ["--base-url", "ftp://example.com"],
    ["--base-url", "https://example.com/?q=1"],
    ["--timeout-ms", "500"],
    ["--timeout-ms", "abc"],
    ["--json", os.tmpdir()],
  ];

  for (const args of invalidCases) {
    assert.throws(
      () => parseCliArgs(args, {}),
      UsageError,
      `parseCliArgs(${JSON.stringify(args)}) must throw UsageError`,
    );
    const res = runCli(args);
    assert.equal(
      res.status,
      2,
      `CLI ${JSON.stringify(args)} must exit 2, got ${res.status} (stderr=${res.stderr})`,
    );
  }
});

test("ORA-LIVE-VERSION: full revision before and after, no prefixes or drift", () => {
  const sha = "1a".repeat(20);
  assert.equal(parseCliArgs(["--expected-sha", sha], {}).expectedSha, sha);
  assert.equal(verifyVersion(sha, sha), sha);
  assert.throws(() => verifyVersion(sha.slice(0, 12), null));
  assert.throws(() => verifyVersion("7d4ac7130" + "a".repeat(31), null));
  assert.throws(() => verifyVersion(sha, "2b".repeat(20)));
});

test("ORA-LIVE-CABINET: every reviewed ID, profile and label agrees with the registry", async () => {
  const { BUILTIN_SYSTEMS } = await import("../../system-registry.mjs");
  const ids = LIVE_CABINET_TARGETS.map(t => t.systemId);
  assert.equal(new Set(ids).size, 25);
  assert.equal(BUILTIN_SYSTEMS.length, 25);
  for (const machine of BUILTIN_SYSTEMS) {
    assert.deepEqual(LIVE_CABINET_TARGETS.find(t => t.systemId === machine.systemId), {
      systemId: machine.systemId, profileId: machine.profileId, heading: machine.displayName,
    });
  }
});

test("ORA-LIVE-TIMING: only fresh, attributed, finite anonymous reads count", () => {
  const sha = "a".repeat(40);
  const fields = 'compute;dur=1.20, id-release;desc="' + sha + '"';
  const sample = { phase: "runs", status: 200, transferSize: 42, workerStart: 0,
    toFirstByteMs: 2.2, header: fields + ", id-d1;dur=0.01" };
  const runs = checkPhaseProbe(sample, sha);
  assert.equal(runs.d1Ms, 0.01);
  assert.equal(runs.doMs, null);
  assert.ok(Math.abs(runs.networkEstimateMs - 1) < 1e-6);
  const catalog = checkPhaseProbe({ ...sample, phase: "catalog", toFirstByteMs: 0.5,
    header: fields + ", catalog;dur=1, id-do;dur=0, extra;desc=private" }, sha);
  assert.equal(catalog.doMs, 0);
  assert.equal(catalog.catalogRoundTripMs, 1);
  assert.equal(catalog.d1Ms, null);
  assert.equal(catalog.networkEstimateMs, null);
  assert.equal(JSON.stringify(catalog).includes("private"), false);
  for (const change of [
    { status: 304 }, { transferSize: 0 }, { workerStart: 1 }, { toFirstByteMs: NaN },
    { phase: "catalog" }, { header: fields }, { header: fields + ", id-d1;dur=-1" },
    { header: fields + ", id-d1;dur=NaN" }, { header: sample.header + ", compute;dur=3" },
  ]) assert.throws(() => checkPhaseProbe({ ...sample, ...change }, sha));
  assert.throws(() => checkPhaseProbe(sample, "b".repeat(40)));
});

test("ORA-LIVE-CABINET: empty notices, wrong attribution, stale frames and disconnected controls fail", () => {
  const expected = name => JSON.parse(readFileSync(new URL("../../notices/" + name + ".json", import.meta.url), "utf8"));
  const gb = expected("gb");
  const item = { title: "gb — " + gb.component, spdx: "(" + gb.spdx + ")", credit: gb.attribution };
  const sample = {
    firstTitle: "Demo", firstMeta: "License: MIT · Author: Example",
    notices: [item, ...Array.from({ length: 21 }, () => ({ title: "other" }))],
    licenseText: expected("chip8-archive").licenseText.trim(),
    saved: true, stepDraws: 1, restoreDraws: 1, sameFrame: true, restored: true,
  };
  assert.equal(checkCabinetEvidence("gbc", sample).family, "gb");
  assert.throws(() => checkCabinetEvidence("gba", sample));
  for (const swap of [
    { firstTitle: " " }, { firstMeta: "License: " }, { licenseText: "" }, { notices: [] },
    { notices: [{ ...item, credit: "" }, ...sample.notices.slice(1)] },
    { stepDraws: 0 }, { stepDraws: 2 }, { restoreDraws: 0 },
    { saved: false }, { sameFrame: false }, { restored: false },
  ]) assert.throws(() => checkCabinetEvidence("gbc", { ...sample, ...swap }));
});


test("ORA-LIVE-TIMING: revision propagation retries a complete cohort and never skips a different release", async () => {
  const sha = "a".repeat(40);
  const sample = { phase: "runs", status: 200, transferSize: 42, workerStart: 0, toFirstByteMs: 5,
    header: 'compute;dur=1, id-d1;dur=0, id-release;desc="' + sha + '"' };
  const stale = { ...sample, header: sample.header.replace(sha, "b".repeat(40)) };
  let calls = 0;
  const waits = [];
  const result = await retryTimingCohort(async () => {
    calls++;
    return [checkPhaseProbe(calls === 1 ? stale : sample, sha)];
  }, async delay => waits.push(delay));
  assert.equal(calls, 2);
  assert.deepEqual(waits, [2000]);
  assert.equal(result.probes.length, 1);
  assert.equal(result.revisionRetries.length, 1);
  calls = 0;
  await assert.rejects(retryTimingCohort(async () => {
    calls++;
    return [checkPhaseProbe(stale, sha)];
  }, async () => {}), /wrong release/);
  assert.equal(calls, 4);
  calls = 0;
  await assert.rejects(retryTimingCohort(async () => {
    calls++;
    return [checkPhaseProbe({ ...stale, status: 500 }, sha)];
  }, async () => {}), /fresh 200/);
  assert.equal(calls, 1);
});
