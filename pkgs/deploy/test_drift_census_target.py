#!/usr/bin/env python3
"""Contract test for the sandbox drift census deploy target (#14134 U1).

Oracle: the #14134 acceptance criterion and design §4 require a scheduled,
read-only pinned-vs-running census that reports held or drifted findings.
The sandbox timer must invoke the packaged command daily, and the package
must run the sandbox plane and send only non-silent reports to #14134.

This test reads the repo declarations; it does not build or activate a
deploy target.
"""

from __future__ import annotations

import pathlib
import re
import unittest


ROOT = pathlib.Path(__file__).resolve().parents[2]
DEPLOY = ROOT / "pkgs" / "deploy"


class SandboxDriftCensusTargetTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.services = (DEPLOY / "services.nix").read_text()
        cls.deploy_default = (DEPLOY / "default.nix").read_text()
        cls.lib_default = (ROOT / "lib" / "default.nix").read_text()
        cls.registry = (ROOT / "doc" / "fleet-schedule-registry.md").read_text()

    def test_target_declares_a_daily_persistent_sandbox_timer(self):
        match = re.search(
            r"\n  sandbox-drift-census = \{(.*?)\n  \};", self.services, re.S
        )
        self.assertIsNotNone(match, "services.nix has no sandbox-drift-census target")
        block = match.group(1)
        self.assertIn("package = driftCensus;", block)
        self.assertIn('entryPoint = "bin/sandbox-drift-census";', block)
        self.assertIn('targets = [ "sandbox" ];', block)
        self.assertIn('class = "sandbox";', block)
        self.assertRegex(block, r'onCalendar = "\*-\*-\* 06:47:00";')
        self.assertIn("persistent = true;", block)
        self.assertIn("randomizedDelaySec = 600;", block)
        self.assertIn('grep -q "sandbox-drift-census" list.txt', self.lib_default)

    def test_package_runs_the_read_only_sandbox_census_and_reports_findings(self):
        self.assertIn(
            "driftCensus = callPackage ./drift-census.nix", self.deploy_default
        )
        package = (DEPLOY / "drift-census.nix").read_text()
        self.assertIn("scripts/drift-census.py", package)
        self.assertIn("scripts/fleet/drift-census-report.py", package)
        self.assertIn("--plane sandbox", package)
        self.assertIn("--format json", package)
        self.assertIn("/home/hatch/.local/share/muse-bootstrap/bin", package)
        self.assertIn("/home/hatch/tools/bin/fleet gh issue comment 14134", package)
        self.assertIn("# Command line: no arguments.", package)
        self.assertIn("if (($# != 0)); then", package)

    def test_registry_records_the_sandbox_timer(self):
        self.assertIn("`sandbox-drift-census.timer`", self.registry)
        self.assertIn("OnCalendar=*-*-* 06:47:00", self.registry)
        self.assertIn("RandomizedDelaySec=600", self.registry)


if __name__ == "__main__":
    unittest.main()
