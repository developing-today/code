import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

const HERE = dirname(fileURLToPath(import.meta.url));
const AUTOMATIONS = join(HERE, "agy-lane-automations.mjs");
const FIRE = join(HERE, "agy-lane-fire.mjs");

function run(script, args, home) {
  return spawnSync(process.execPath, [script, ...args], {
    encoding: "utf8",
    env: { ...process.env, HOME: home, AGY_LANE_SLOT: "" },
  });
}

test("automations rejects malformed, unknown, duplicate, and out-of-range options before writes", () => {
  const home = mkdtempSync(join(tmpdir(), "agy-args-"));
  try {
    for (const args of [
      ["--dry-rnu"], ["--target"], ["--target", "3junk"],
      ["--target", "65"], ["--target", "2", "--target", "3"],
    ]) {
      const result = run(AUTOMATIONS, args, home);
      assert.equal(result.status, 2, `${args}: ${result.stderr}`);
    }
    assert.equal(existsSync(join(home, ".gemini/config/config.json")), false);
    assert.equal(existsSync(join(home, ".gemini/config/sidecars")), false);
  } finally { rmSync(home, { recursive: true, force: true }); }
});

test("automations accepts canonical target bounds and --name=value values", () => {
  const home = mkdtempSync(join(tmpdir(), "agy-args-"));
  try {
    assert.equal(run(AUTOMATIONS, ["--dry-run", "--target", "0"], home).status, 0);
    assert.equal(run(AUTOMATIONS, ["--dry-run", "--target=0"], home).status, 0);
    assert.equal(run(AUTOMATIONS, ["--dry-run", "--target", "00"], home).status, 2);
  } finally { rmSync(home, { recursive: true, force: true }); }
});

test("fire rejects invalid modes and slot values before touching state", () => {
  const home = mkdtempSync(join(tmpdir(), "agy-args-"));
  try {
    for (const args of [
      ["--typo"], ["--slot"], ["--slot", "5junk"], ["--slot=5junk"],
      ["--slot", "64"], ["--slot", "00"], ["--slot", "1", "--slot", "2"],
      ["--release", "1", "--prompt-file", "prompt.txt"], ["--slot", "1", "--release", "1"],
      ["--status", "--slot", "1"],
    ]) {
      const result = run(FIRE, args, home);
      assert.equal(result.status, 2, `${args}: ${result.stderr}`);
    }
    assert.equal(existsSync(join(home, ".local/state/fleet/agy-lanes")), false);
    assert.equal(run(FIRE, ["--release=0"], home).status, 2,
      "oracle: release without a claim id is rejected before creating slot state");
    assert.equal(existsSync(join(home, ".local/state/fleet/agy-lanes/slot-0.json")), false);
    assert.equal(run(FIRE, ["--status"], home).status, 0);
  } finally { rmSync(home, { recursive: true, force: true }); }
});
