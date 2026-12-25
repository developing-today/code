// Operator contract oracle: invalid argv exits 2 before any lane state,
// sidecar config, worktree, log, or detached process can be created.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

const BIN = dirname(fileURLToPath(import.meta.url));

function withHome(fn) {
  const home = mkdtempSync(join(tmpdir(), "agy-lane-argv-"));
  try {
    return fn(home);
  } finally {
    rmSync(home, { recursive: true, force: true });
  }
}

function run(home, script, args, extraEnv = {}) {
  return spawnSync(process.execPath, [join(BIN, script), ...args], {
    cwd: home,
    encoding: "utf8",
    timeout: 10_000,
    env: {
      ...process.env,
      HOME: home,
      AGY_LANE_SLOT: "",
      AGY_PROJECT_ID: "",
      ...extraEnv,
    },
  });
}

function assertUsage(home, script, args, expected) {
  const result = run(home, script, args);
  assert.equal(result.status, 2, `oracle: malformed argv exits 2; stderr=${result.stderr}`);
  assert.match(result.stderr, /usage error:/);
  if (expected) assert.match(result.stderr, expected);
}

function assertNoRuntimeWrites(home) {
  for (const relative of [
    ".local/state/fleet/agy-lanes",
    ".local/state/fleet/agy-lane-keeper-state.json",
    ".local/state/fleet/agy-lane-keeper.log",
    ".local/state/fleet/agy-lane-fire.log",
    ".gemini/config",
    "git",
  ]) {
    assert.equal(existsSync(join(home, relative)), false, `oracle: no side effect at ${relative}`);
  }
}

function launchArgs() {
  return ["--slot", "0", "--letter", "A", "--key", "1200-A", "--effort", "medium"];
}

test("agy-lane-launch rejects unknown, stray, duplicate, missing and malformed options before side effects", () => {
  const invalid = [
    [...launchArgs(), "--dry-rnu"],
    [...launchArgs(), "extra"],
    [...launchArgs(), "--slot", "1"],
    ["--slot", "--letter", "A", "--key", "1200-A", "--effort", "medium"],
    ["--slot=", "--letter=A", "--key=1200-A", "--effort=medium"],
    ["--slot=4x", "--letter=A", "--key=1200-A", "--effort=medium"],
    ["--slot=0", "--letter=A", "--key=1200-A", "--effort=bogus"],
    [...launchArgs(), "--dry-run=true"],
  ];
  for (const args of invalid) {
    withHome((home) => {
      assertUsage(home, "agy-lane-launch.mjs", args);
      assertNoRuntimeWrites(home);
    });
  }
});

test("agy-lane-launch accepts equals-form values and dry-run writes no worktree or state", () => {
  withHome((home) => {
    const worktree = join(home, "git", "wt-test");
    const result = run(home, "agy-lane-launch.mjs", [
      "--slot=0", "--letter=A", "--key=1200-A", "--effort=medium",
      `--worktree=${worktree}`, "--dry-run",
    ]);
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /dry-run: brief built/);
    assert.equal(existsSync(worktree), false, "oracle: dry-run does not create its requested worktree");
    assertNoRuntimeWrites(home);
  });
});

test("agy-lane-keeper rejects typos, positionals, duplicates and values before reading or writing state", () => {
  const invalid = [["--dry-rnu"], ["--dry-run", "--dry-run"], ["--dry-run=true"], ["stray"]];
  for (const args of invalid) {
    withHome((home) => {
      assertUsage(home, "agy-lane-keeper.mjs", args);
      assertNoRuntimeWrites(home);
    });
  }
});

test("agy-lane-keeper dry-run honors its safety flag without writing state or logs", () => {
  withHome((home) => {
    const targetFile = join(home, ".config/fleet/agy-lanes-target");
    mkdirSync(dirname(targetFile), { recursive: true });
    writeFileSync(targetFile, "0\n");
    const before = readFileSync(targetFile, "utf8");
    const result = run(home, "agy-lane-keeper.mjs", ["--dry-run"]);
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /target=0/);
    assert.equal(readFileSync(targetFile, "utf8"), before, "oracle: dry-run leaves its input unchanged");
    for (const relative of [
      ".local/state/fleet/agy-lane-keeper-state.json",
      ".local/state/fleet/agy-lane-keeper.log",
      ".local/state/fleet/agy-lanes",
    ]) assert.equal(existsSync(join(home, relative)), false, `oracle: dry-run creates no ${relative}`);
  });
});

test("agy-lane-fire rejects invalid mode combinations and release values before state writes", () => {
  const invalid = [
    ["--release", "abc"],
    ["--release"],
    ["--release", "64"],
    ["--release", "0"],
    ["--release", "0", "--claim-id", "not-a-uuid"],
    ["--claim-id", "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"],
    ["--status", "--slot", "0"],
    ["--status=1"],
    ["--slot=64"],
    ["--slot", "0", "--release", "0"],
    ["--slot", "0", "--prompt-file"],
    ["--stauts"],
  ];
  for (const args of invalid) {
    withHome((home) => {
      assertUsage(home, "agy-lane-fire.mjs", args);
      assertNoRuntimeWrites(home);
    });
  }
});

test("agy-lane-fire release requires and matches the current live claim", () => {
  const claimId = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
  const otherClaimId = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
  withHome((home) => {
    const status = run(home, "agy-lane-fire.mjs", ["--status"]);
    assert.equal(status.status, 0, status.stderr);
    assert.match(status.stdout, /no slot claims/);
    assertNoRuntimeWrites(home);

    const absent = run(home, "agy-lane-fire.mjs", ["--release=0", "--claim-id", claimId]);
    assert.equal(absent.status, 1, "oracle: absent claim is refused");
    assert.equal(existsSync(join(home, ".local/state/fleet/agy-lanes/slot-0.json")), false,
      "oracle: absent claim does not create a slot file");
  });

  for (const claim of [
    { slot: 0, key: "1200-A", claimId, claimedAt: new Date().toISOString(), endedAt: "2026-12-14T08:00:00.000Z" },
    { slot: 0, key: "1200-A", claimId: otherClaimId, claimedAt: new Date().toISOString(), endedAt: null },
    { slot: 0, key: "1200-A", claimId, claimedAt: "2020-01-01T00:00:00.000Z", endedAt: null },
  ]) {
    withHome((home) => {
      const claimPath = join(home, ".local/state/fleet/agy-lanes/slot-0.json");
      mkdirSync(dirname(claimPath), { recursive: true });
      writeFileSync(claimPath, JSON.stringify(claim, null, 2));
      const before = readFileSync(claimPath, "utf8");
      const release = run(home, "agy-lane-fire.mjs", ["--release", "0", "--claim-id", claimId]);
      assert.equal(release.status, 1, "oracle: ended, mismatched, and expired claims are refused");
      assert.equal(readFileSync(claimPath, "utf8"), before,
        "oracle: refused release leaves the slot file byte-for-byte unchanged");
    });
  }

  withHome((home) => {
    const claimPath = join(home, ".local/state/fleet/agy-lanes/slot-0.json");
    mkdirSync(dirname(claimPath), { recursive: true });
    writeFileSync(claimPath, JSON.stringify({
      slot: 0, key: "1200-A", claimId, claimedAt: new Date().toISOString(), endedAt: null,
    }));
    const release = run(home, "agy-lane-fire.mjs", ["--release=0", "--claim-id", claimId]);
    assert.equal(release.status, 0, release.stderr);
    const updated = JSON.parse(readFileSync(claimPath, "utf8"));
    assert.equal(updated.releasedByLane, true, "oracle: matching claim is released");
    assert.ok(updated.endedAt, "oracle: matching live claim receives an end timestamp");
    assert.equal(existsSync(join(home, ".local/state/fleet/agy-lanes/slot-NaN.json")), false);
  });
});

test("agy-lane-automations rejects typos, malformed values and incoherent options before writes", () => {
  const invalid = [
    ["--dr-run", "--target", "1"],
    ["--target", "1x"],
    ["--target="],
    ["--target"],
    ["--target", "65"],
    ["--project-id", "--dry-run"],
    ["--project-id", "one", "--project-id", "two"],
    ["--uninstall", "--target", "1"],
    ["--uninstall", "--project-id=project"],
    ["--dry-run=true"],
    ["stray"],
  ];
  for (const args of invalid) {
    withHome((home) => {
      assertUsage(home, "agy-lane-automations.mjs", args);
      assertNoRuntimeWrites(home);
    });
  }
});

test("agy-lane-automations accepts equals-form values and dry-run writes no sidecars or config", () => {
  withHome((home) => {
    const result = run(home, "agy-lane-automations.mjs", [
      "--dry-run", "--target=1", "--project-id=local-project",
    ]);
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /dry-run slot 0/);
    assert.match(result.stdout, /local-project/);
    assert.equal(existsSync(join(home, ".gemini/config/config.json")), false);
    assert.equal(existsSync(join(home, ".gemini/config/sidecars")), false);

    const zeroTarget = run(home, "agy-lane-automations.mjs", ["--dry-run", "--target=0"]);
    assert.equal(zeroTarget.status, 0, zeroTarget.stderr);
    assert.match(zeroTarget.stdout, /dry-run: config\.json sidecars would become/,
      "oracle: explicit target zero is honored instead of falling back to the saved/default target");
    assert.equal(existsSync(join(home, ".gemini/config/config.json")), false);

    const installed = run(home, "agy-lane-automations.mjs", ["--target=1", "--project-id=local-project"]);
    assert.equal(installed.status, 0, installed.stderr);
    const prompt = readFileSync(join(home, ".gemini/config/sidecars/agy-lane-0/prompt.txt"), "utf8");
    assert.match(prompt, /--release 0 --claim-id \{\{CLAIM_ID\}\}/,
      "oracle: generated release command carries the per-run claim identity placeholder");
  });
});
