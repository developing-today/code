// Tier 2 — Area 2: Release Gates, License Policy & #3352 CLI Bounds.
// Tests negative license probes in isolated temp directories (cleaned in finally)
// and strict #3352 exit 2 argument enforcement across release gate CLIs.

import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { oracleName, repoPath, runCli } from "../helpers/env.mjs";

function makeValidNotice(overrides = {}) {
  return {
    schema: "id.license-notice/v1",
    systemId: "probe-sys",
    component: "probe-core",
    spdx: "MIT",
    upstreamUrl: "https://example.com/probe-core",
    revision: "deadbeef1234",
    attribution: "Copyright (c) 2026 Probe Author",
    evidence: "Verified LICENSE file in upstream repo",
    commercialUse: true,
    copyleftFamily: "none",
    licenseText: "Permission is hereby granted, free of charge, to any person obtaining a copy.",
    ...overrides,
  };
}

const activeTempDirs = new Set();
process.on("exit", () => {
  for (const dir of activeTempDirs) {
    try {
      rmSync(dir, { recursive: true, force: true });
    } catch {
      // best-effort cleanup
    }
  }
  activeTempDirs.clear();
});

function makeTrackedTempDir(prefix) {
  const dir = mkdtempSync(path.join(os.tmpdir(), prefix));
  activeTempDirs.add(dir);
  return dir;
}

function removeTrackedTempDir(dir) {
  activeTempDirs.delete(dir);
  rmSync(dir, { recursive: true, force: true });
}

function runLicenseCheckInTemp(noticesMap, extraArgs = []) {
  const tmpDir = makeTrackedTempDir("e2e-lic-bounds-");
  try {
    for (const [name, obj] of Object.entries(noticesMap)) {
      writeFileSync(path.join(tmpDir, name), JSON.stringify(obj, null, 2), "utf8");
    }
    return runCli("python3", [
      "-I",
      "-B",
      repoPath("pkgs/id/scripts/check_licenses.py"),
      "--check",
      "--notices-dir",
      tmpDir,
      ...extraArgs,
    ]);
  } finally {
    removeTrackedTempDir(tmpDir);
  }
}

test(
  oracleName(
    "ORA-LIC-POLICY",
    "check_licenses.py rejects CC-BY-NC-SA-4.0 and NC compound expressions with exit 1",
  ),
  () => {
    for (const spdx of ["CC-BY-NC-SA-4.0", "CC-BY-NC-4.0", "MIT OR CC-BY-NC-4.0"]) {
      const res = runLicenseCheckInTemp({
        "nc.json": makeValidNotice({ spdx }),
      });
      assert.equal(res.status, 1, `must reject NC SPDX '${spdx}' (got ${res.status})`);
      assert.match(res.stderr, /FAIL/);
    }
  },
);

test(
  oracleName(
    "ORA-LIC-POLICY",
    "check_licenses.py rejects GPL-3.0, LGPL-2.1, and AGPL-3.0 even inside OR compounds with exit 1",
  ),
  () => {
    for (const spdx of [
      "GPL-3.0-only",
      "LGPL-2.1-or-later",
      "AGPL-3.0-only",
      "MIT OR GPL-3.0-only",
      "Apache-2.0 OR LGPL-3.0-only",
    ]) {
      const res = runLicenseCheckInTemp({
        "gpl.json": makeValidNotice({ spdx }),
      });
      assert.equal(res.status, 1, `must reject GPL-family SPDX '${spdx}' (got ${res.status})`);
      assert.match(res.stderr, /FAIL/);
    }
  },
);

test(
  oracleName(
    "ORA-LIC-POLICY",
    "check_licenses.py rejects MPL-2.0 without sourceOfferUrl/correspondingSourceNote or wrong copyleftFamily",
  ),
  () => {
    const missingOffer = runLicenseCheckInTemp({
      "mpl-no-offer.json": makeValidNotice({
        spdx: "MPL-2.0",
        copyleftFamily: "weak-mpl2",
      }),
    });
    assert.equal(missingOffer.status, 1);

    const wrongFamily = runLicenseCheckInTemp({
      "mpl-wrong-family.json": makeValidNotice({
        spdx: "MPL-2.0",
        copyleftFamily: "none",
        sourceOfferUrl: "https://example.com/source",
      }),
    });
    assert.equal(wrongFamily.status, 1);
  },
);

test(
  oracleName(
    "ORA-LIC-POLICY",
    "check_licenses.py accepts valid M0 Zlib (LowRes NX >=v1.1), Unlicense (MicroW8), and compliant MPL-2.0 (weak-mpl2 + sourceOfferUrl) while rejecting LowRes NX v1.0 LGPL-3.0 (d45b99c63d8f)",
  ),
  () => {
    const positiveRes = runLicenseCheckInTemp({
      "lowres-nx-zlib.json": makeValidNotice({
        systemId: "lowres-nx",
        component: "lowres-nx-v1.1-core",
        spdx: "Zlib",
        upstreamUrl: "https://github.com/timoinutilis/lowres-nx",
        revision: "63d5988f74e1",
        copyleftFamily: "none",
        evidence: "LowRes NX >= v1.1 relicensed under Zlib",
      }),
      "microw8-unlicense.json": makeValidNotice({
        systemId: "microw8",
        component: "microw8-runtime",
        spdx: "Unlicense",
        upstreamUrl: "https://github.com/exoticorn/microw8",
        revision: "pinned-unlicense-sha",
        copyleftFamily: "none",
        evidence: "Verified Unlicense closure with zero NC/GPL transitive deps",
      }),
      "gba-mpl2.json": makeValidNotice({
        systemId: "gba",
        component: "mgba-core",
        spdx: "MPL-2.0",
        upstreamUrl: "https://github.com/mgba-emu/mgba",
        revision: "85da8d5b88a2dbb3dc8b49f6c4011942e7d8427b",
        copyleftFamily: "weak-mpl2",
        sourceOfferUrl: "https://github.com/mgba-emu/mgba/tree/85da8d5b88a2dbb3dc8b49f6c4011942e7d8427b",
        evidence: "MPL-2.0 §3.2 Corresponding Source offer documented; firmware-free HLE mode",
      }),
    });
    assert.equal(
      positiveRes.status,
      0,
      `check_licenses.py must accept valid Zlib, Unlicense, and compliant MPL-2.0 notices (exit ${positiveRes.status}): ${positiveRes.stderr}`,
    );

    const v1LgplRes = runLicenseCheckInTemp({
      "lowres-nx-v1-lgpl.json": makeValidNotice({
        systemId: "lowres-nx",
        component: "lowres-nx-v1.0-core",
        spdx: "LGPL-3.0-only",
        upstreamUrl: "https://github.com/timoinutilis/lowres-nx",
        revision: "d45b99c63d8f",
        copyleftFamily: "none",
        evidence: "LowRes NX v1.0 LGPL-3.0 must be rejected",
      }),
    });
    assert.equal(
      v1LgplRes.status,
      1,
      "check_licenses.py must reject LowRes NX v1.0 LGPL-3.0 (d45b99c63d8f)",
    );
    assert.match(v1LgplRes.stderr, /FAIL/);
  },
);

test(
  oracleName(
    "ORA-LIC-POLICY",
    "check_licenses.py rejects path-escaping licenseFile and stale --output THIRD_PARTY_NOTICES.md",
  ),
  () => {
    const escapeRes = runLicenseCheckInTemp({
      "escape.json": makeValidNotice({
        licenseText: undefined,
        licenseFile: "../../../../etc/passwd",
      }),
    });
    assert.equal(escapeRes.status, 1);

    const tmpDir = makeTrackedTempDir("e2e-lic-stale-");
    try {
      writeFileSync(path.join(tmpDir, "ok.json"), JSON.stringify(makeValidNotice()), "utf8");
      const staleOut = path.join(tmpDir, "THIRD_PARTY_NOTICES.md");
      writeFileSync(staleOut, "# Third-Party Notices\nstale content\n", "utf8");
      const res = runCli("python3", [
        "-I",
        "-B",
        repoPath("pkgs/id/scripts/check_licenses.py"),
        "--check",
        "--notices-dir",
        tmpDir,
        "--output",
        staleOut,
      ]);
      assert.equal(res.status, 1, "stale THIRD_PARTY_NOTICES.md must exit 1");
    } finally {
      removeTrackedTempDir(tmpDir);
    }
  },
);

test(
  oracleName(
    "ORA-LIC-POLICY",
    "check_licenses.py rejects commercialUse=false, duplicate (systemId, component), and control characters",
  ),
  () => {
    const nonCommercial = runLicenseCheckInTemp({
      "noncomm.json": makeValidNotice({ commercialUse: false }),
    });
    assert.equal(nonCommercial.status, 1);

    const dupes = runLicenseCheckInTemp({
      "a.json": makeValidNotice({ systemId: "dup", component: "core" }),
      "b.json": makeValidNotice({ systemId: "dup", component: "core" }),
    });
    assert.equal(dupes.status, 1);

    const ctrl = runLicenseCheckInTemp({
      "ctrl.json": makeValidNotice({ attribution: "Bad\u0007Bell" }),
    });
    assert.equal(ctrl.status, 1);
  },
);

test(
  oracleName(
    "ORA-CLI-3352",
    "check_licenses.py enforces #3352 exit 2 on missing, conflicting, abbreviated, and unknown flags",
  ),
  () => {
    const script = repoPath("pkgs/id/scripts/check_licenses.py");
    for (const args of [
      [],
      ["--check", "--write-notices"],
      ["--che"],
      ["--unknown-flag"],
      ["--check", "stray-positional"],
    ]) {
      const res = runCli("python3", ["-I", "-B", script, ...args]);
      assert.equal(res.status, 2, `check_licenses.py ${args.join(" ")} must exit 2 (got ${res.status})`);
    }
  },
);

test(
  oracleName(
    "ORA-CLI-3352",
    "check_declarations.py enforces #3352 exit 2 on any CLI argument",
  ),
  () => {
    const script = repoPath("pkgs/id/platforms/fantasy-console/check_declarations.py");
    for (const args of [["--bogus"], ["--check"], ["extra"]]) {
      const res = runCli("python3", ["-I", "-B", script, ...args]);
      assert.equal(res.status, 2, `check_declarations.py ${args.join(" ")} must exit 2 (got ${res.status})`);
    }
  },
);

test(
  oracleName(
    "ORA-CLI-3352",
    "sync_cabinet_registry.py, app_roster.py, and check_capability_catalogue.py enforce #3352 exit 2 on unknown/abbreviated/missing flags",
  ),
  () => {
    const syncScript = repoPath("pkgs/id/scripts/sync_cabinet_registry.py");
    for (const args of [[], ["--check", "--write"], ["--che"], ["--bogus"]]) {
      const res = runCli("python3", ["-I", "-B", syncScript, ...args]);
      assert.equal(res.status, 2, `sync_cabinet_registry.py ${args.join(" ")} must exit 2`);
    }

    const rosterScript = repoPath("pkgs/id/scripts/app_roster.py");
    for (const args of [["--bogus"], ["--che"]]) {
      const res = runCli("python3", ["-I", "-B", rosterScript, ...args]);
      assert.equal(res.status, 2, `app_roster.py ${args.join(" ")} must exit 2`);
    }

    const capScript = repoPath("pkgs/id/scripts/check_capability_catalogue.py");
    for (const args of [["--bogus"], ["--registry"], ["a.csv", "extra-positional"]]) {
      const res = runCli("python3", ["-I", "-B", capScript, ...args]);
      assert.equal(
        res.status,
        2,
        `check_capability_catalogue.py ${args.join(" ")} must exit 2 (got ${res.status})`,
      );
    }
  },
);
