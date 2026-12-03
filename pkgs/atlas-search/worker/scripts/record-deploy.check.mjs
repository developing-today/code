import assert from "node:assert/strict";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { spawnSync } from "node:child_process";
import test from "node:test";

const SCRIPT = new URL("./record-deploy.mjs", import.meta.url);
const VERSION = "c6c26eb4-96b1-4f72-b800-e51e737905b0";
const COMMIT = "a".repeat(40);

test("record-deploy uses the explicit pinned Wrangler binary for D1 writes", () => {
  const directory = mkdtempSync(join(tmpdir(), "atlas-record-deploy-"));
  try {
    const log = join(directory, "args.log");
    const wrangler = join(directory, "wrangler");
    writeFileSync(wrangler, "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$RECORD_DEPLOY_LOG\"\n");
    chmodSync(wrangler, 0o700);
    const result = spawnSync(process.execPath, [
      SCRIPT.pathname,
      "--version-id", VERSION,
      "--commit", COMMIT,
      "--event", "promotion",
      "--wrangler-bin", wrangler,
    ], { encoding: "utf8", env: { ...process.env, RECORD_DEPLOY_LOG: log } });
    assert.equal(result.status, 0, result.stderr);
    const args = readFileSync(log, "utf8").trim().split("\n");
    assert.deepEqual(args.slice(0, 5), ["d1", "execute", "atlas-hot-cache", "--remote", "--command"]);
    assert.match(args[5], /INSERT INTO atlas_versions/);
    assert.match(args[5], new RegExp(VERSION));
    assert.match(args[5], new RegExp(COMMIT));
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});

test("invalid Wrangler path fails before any external command", () => {
  const directory = mkdtempSync(join(tmpdir(), "atlas-record-deploy-invalid-"));
  try {
    const log = join(directory, "args.log");
    const result = spawnSync(process.execPath, [
      SCRIPT.pathname,
      "--version-id", VERSION,
      "--commit", COMMIT,
      "--event", "upload",
      "--wrangler-bin", join(directory, "missing-wrangler"),
    ], { encoding: "utf8", env: { ...process.env, RECORD_DEPLOY_LOG: log } });
    assert.equal(result.status, 2);
    assert.match(result.stderr, /must name an executable/);
    assert.throws(() => readFileSync(log));
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});
