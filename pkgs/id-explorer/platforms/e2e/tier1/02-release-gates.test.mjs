// Tier 1 — Area 2: Release Gates, Platform Declarations & Licensing (Happy Path).
// Covers Feature Inventory #2, #4, #6 (#23132, #31691, #31678, #21467).

import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { getRepoRoot, oracleName, repoPath, runCli } from "../helpers/env.mjs";
import { ALL_20_SYSTEMS, resolveFirstRepoFile, SYSTEM_SPECS } from "../helpers/systems.mjs";

test(
  oracleName(
    "ORA-DEC-PLATFORMS",
    "check_declarations.py exits 0 with CHECK_OK across repo cartridge-machine TOML declarations",
  ),
  () => {
    const res = runCli("python3", [
      "-I",
      repoPath("pkgs/id/platforms/fantasy-console/check_declarations.py"),
    ]);
    assert.equal(
      res.status,
      0,
      `check_declarations.py failed (exit ${res.status}):\nstdout: ${res.stdout}\nstderr: ${res.stderr}`,
    );
    assert.match(res.stdout, /^CHECK_OK\b/);
  },
);

test(
  oracleName(
    "ORA-DEC-PLATFORMS",
    "#23132 tic80.toml and pyxel.toml exist and pyxel.toml honestly declares fixed_bytecode_vm = false",
  ),
  () => {
    const script = [
      "import json, pathlib, sys, tomllib",
      "root = pathlib.Path(sys.argv[1])",
      "tic = tomllib.loads((root / 'pkgs/id/platforms/fantasy-console/tic80.toml').read_text('utf-8'))",
      "pyx = tomllib.loads((root / 'pkgs/id/platforms/fantasy-console/pyxel.toml').read_text('utf-8'))",
      "print(json.dumps({'tic_name': tic['name'], 'pyx_name': pyx['name'], 'pyx_fixed_vm': pyx['components']['cartridge']['fixed_bytecode_vm']}))",
    ].join("\n");
    const res = runCli("python3", ["-c", script, getRepoRoot()]);
    assert.equal(res.status, 0, `TOML parse failed: ${res.stderr}`);
    const parsed = JSON.parse(res.stdout);
    assert.equal(parsed.tic_name, "tic-80");
    assert.equal(parsed.pyx_name, "pyxel");
    assert.equal(parsed.pyx_fixed_vm, false);
  },
);

test(
  oracleName(
    "ORA-DEC-PLATFORMS",
    "all 20 Epic #31813 systems have corresponding cartridge-machine TOML declarations",
  ),
  () => {
    const root = getRepoRoot();
    const missing = [];
    for (const systemId of ALL_20_SYSTEMS) {
      const spec = SYSTEM_SPECS[systemId];
      if (!resolveFirstRepoFile(root, spec.tomlPaths)) {
        missing.push(`${systemId} (${spec.tomlPaths.join(" | ")})`);
      }
    }
    assert.deepEqual(
      missing,
      [],
      `Missing cartridge-machine TOML declarations for ${missing.length}/20 systems: ${missing.join(", ")}`,
    );
  },
);

test(
  oracleName(
    "ORA-LIC-POLICY",
    "check_licenses.py --check passes on pkgs/id-explorer/platforms/notices",
  ),
  () => {
    const res = runCli("python3", [
      "-I",
      repoPath("pkgs/id/scripts/check_licenses.py"),
      "--check",
      "--notices-dir",
      repoPath("pkgs/id-explorer/platforms/notices"),
    ]);
    assert.equal(
      res.status,
      0,
      `check_licenses.py --check failed (exit ${res.status}):\nstdout: ${res.stdout}\nstderr: ${res.stderr}`,
    );
    assert.match(res.stdout, /^LICENSES_OK\b/);
  },
);

test(
  oracleName(
    "ORA-LIC-POLICY",
    "unified THIRD_PARTY_NOTICES.md exists and passes check_licenses.py --check --output",
  ),
  () => {
    const candidates = [
      repoPath("pkgs/id-explorer/platforms/notices/THIRD_PARTY_NOTICES.md"),
      repoPath("THIRD_PARTY_NOTICES.md"),
    ];
    const existing = candidates.find((p) => existsSync(p));
    assert.ok(
      existing,
      `Unified THIRD_PARTY_NOTICES.md not yet generated (M7 release gate pending); checked: ${candidates.join(", ")}`,
    );
    const res = runCli("python3", [
      "-I",
      repoPath("pkgs/id/scripts/check_licenses.py"),
      "--check",
      "--notices-dir",
      repoPath("pkgs/id-explorer/platforms/notices"),
      "--output",
      existing,
    ]);
    assert.equal(
      res.status,
      0,
      `Unified THIRD_PARTY_NOTICES.md is stale or invalid (exit ${res.status}): ${res.stderr}`,
    );
  },
);

test(
  oracleName(
    "ORA-LIC-POLICY",
    "check_licenses.py --write-notices produces deterministic output with Integrity SHA-256 verified by --check",
  ),
  () => {
    const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-notices-gen-"));
    try {
      const outPath = path.join(tmpDir, "THIRD_PARTY_NOTICES.md");
      const writeRes = runCli("python3", [
        "-I",
        repoPath("pkgs/id/scripts/check_licenses.py"),
        "--write-notices",
        "--notices-dir",
        repoPath("pkgs/id-explorer/platforms/notices"),
        "--output",
        outPath,
      ]);
      assert.equal(writeRes.status, 0, `write-notices failed: ${writeRes.stderr}`);
      assert.match(writeRes.stdout, /^LICENSES_WROTE\b/);

      const body = readFileSync(outPath, "utf8");
      assert.match(body, /^# Third-Party Notices\b/);
      assert.match(body, /Integrity SHA-256: `[0-9a-f]{64}`/);

      const checkRes = runCli("python3", [
        "-I",
        repoPath("pkgs/id/scripts/check_licenses.py"),
        "--check",
        "--notices-dir",
        repoPath("pkgs/id-explorer/platforms/notices"),
        "--output",
        outPath,
      ]);
      assert.equal(checkRes.status, 0, `freshness check failed: ${checkRes.stderr}`);
    } finally {
      rmSync(tmpDir, { recursive: true, force: true });
    }
  },
);

test(
  oracleName(
    "ORA-CONF-21467",
    "sync_cabinet_registry.py --check exits 0 verifying append-only cabinet registry",
  ),
  () => {
    const res = runCli("python3", [
      "-I",
      repoPath("pkgs/id/scripts/sync_cabinet_registry.py"),
      "--check",
    ]);
    assert.equal(
      res.status,
      0,
      `sync_cabinet_registry.py --check failed (exit ${res.status}): ${res.stdout} ${res.stderr}`,
    );
    assert.match(res.stdout, /cabinet-registry ok/i);
  },
);

test(
  oracleName(
    "ORA-CONF-21467",
    "app_roster.py --check exits 0 verifying app-roster.md and app-receipts.toml",
  ),
  () => {
    const res = runCli("python3", [
      "-I",
      repoPath("pkgs/id/scripts/app_roster.py"),
      "--check",
    ]);
    assert.equal(
      res.status,
      0,
      `app_roster.py --check failed (exit ${res.status}): ${res.stdout} ${res.stderr}`,
    );
  },
);

test(
  oracleName(
    "ORA-CONF-21467",
    "check_capability_catalogue.py validates capability-catalogue.csv with exit 0",
  ),
  () => {
    const res = runCli("python3", [
      "-I",
      repoPath("pkgs/id/scripts/check_capability_catalogue.py"),
    ]);
    assert.equal(
      res.status,
      0,
      `check_capability_catalogue.py failed (exit ${res.status}): ${res.stdout} ${res.stderr}`,
    );
  },
);
