import assert from "node:assert/strict";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { spawnSync } from "node:child_process";
import test from "node:test";

const SCRIPT = new URL("./record-deploy.mjs", import.meta.url);
const VERSION = "c6c26eb4-96b1-4f72-b800-e51e737905b0";
const COMMIT = "a".repeat(40);

test("record-deploy uses the explicit pinned cf binary for D1 writes", () => {
  const directory = mkdtempSync(join(tmpdir(), "atlas-record-deploy-"));
  try {
    const log = join(directory, "args.log");
    const cf = join(directory, "cf");
    writeFileSync(cf, "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$RECORD_DEPLOY_LOG\"\n");
    chmodSync(cf, 0o700);
    const result = spawnSync(process.execPath, [
      SCRIPT.pathname,
      "--version-id", VERSION,
      "--commit", COMMIT,
      "--event", "promotion",
      "--cf-bin", cf,
    ], { encoding: "utf8", env: { ...process.env, RECORD_DEPLOY_LOG: log } });
    assert.equal(result.status, 0, result.stderr);
    const args = readFileSync(log, "utf8").trim().split("\n");
    assert.deepEqual(args.slice(0, 4), ["d1", "query", "38a3e95d-163b-49f9-abf4-eeea4cf77cbb", "--sql"]);
    assert.match(args[4], /INSERT INTO atlas_versions/);
    assert.match(args[4], new RegExp(VERSION));
    assert.match(args[4], new RegExp(COMMIT));
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});

test("invalid cf path fails before any external command", () => {
  const directory = mkdtempSync(join(tmpdir(), "atlas-record-deploy-invalid-"));
  try {
    const log = join(directory, "args.log");
    const result = spawnSync(process.execPath, [
      SCRIPT.pathname,
      "--version-id", VERSION,
      "--commit", COMMIT,
      "--event", "upload",
      "--cf-bin", join(directory, "missing-cf"),
    ], { encoding: "utf8", env: { ...process.env, RECORD_DEPLOY_LOG: log } });
    assert.equal(result.status, 2);
    assert.match(result.stderr, /must name an executable/);
    assert.throws(() => readFileSync(log));
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});
