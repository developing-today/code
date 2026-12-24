#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Oracle: exact argv round trip to a fixture source, never real Nix/sudo."""

import json
import os
from pathlib import Path
import subprocess
import shutil
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).with_name("mac-switch.py").resolve()


class AdapterTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.home = Path(self.tmp.name)
        self.source = self.home / "source with spaces"
        (self.source / "scripts").mkdir(parents=True)
        (self.source / "scripts/darwin_switch.py").write_text(
            "import json\ndef main(argv):\n print(json.dumps(argv))\n return 0\n"
        )

    def run_adapter(self, args, source=None):
        env = dict(os.environ, HOME=str(self.home))
        if source is not None:
            env["DREWRY_NIX_SOURCE"] = str(source)
        else:
            env.pop("DREWRY_NIX_SOURCE", None)
        return subprocess.run(
            [sys.executable, "-I", str(SCRIPT), *args],
            env=env,
            text=True,
            capture_output=True,
        )

    def test_explicit_source_and_argv_are_not_shell_text(self):
        args = [
            "--dry-run",
            "--build-only",
            "--hostname",
            "YW20NCW40V",
            "--repo",
            "path with spaces;$(exit 99)",
        ]
        result = self.run_adapter(args, self.source)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout), ["--repo", str(self.source), *args])

    def test_default_is_home_config_nix(self):
        (self.home / ".config").mkdir()
        (self.home / ".config/nix").symlink_to(self.source)
        result = self.run_adapter(["--help"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            json.loads(result.stdout), ["--repo", str(self.source), "--help"]
        )

    def test_missing_source_refuses_without_fallback_deployment(self):
        result = self.run_adapter(["--dry-run"], self.home / "absent")
        self.assertEqual(result.returncode, 1)
        self.assertIn("DREWRY_NIX_SOURCE", result.stderr)
        self.assertEqual(result.stdout, "")

    def test_just_recipe_forwards_spaces_and_metacharacters_without_eval(self):
        if not shutil.which("just"):
            self.skipTest("just not installed; direct adapter argv oracle still runs")
        args = ["--dry-run", "--repo", "path with spaces;$(exit 99)"]
        result = subprocess.run(
            ["just", "mac-switch", *args],
            cwd=SCRIPT.parent.parent,
            env=dict(
                os.environ, HOME=str(self.home), DREWRY_NIX_SOURCE=str(self.source)
            ),
            text=True,
            capture_output=True,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout), ["--repo", str(self.source), *args])


if __name__ == "__main__":
    unittest.main()
