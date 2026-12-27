// Offline unit tests for the live-deployment E2E CLI argument contract (#3352).
// Verifies strict option parsing and exit code 2 before any network or browser side effects.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  DEFAULT_LIVE_BASE_URL,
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
