"""Regression tests ensuring recovery importers reject abbreviated --apply (#29546)."""

from __future__ import annotations

import os
from pathlib import Path
import subprocess
import sys
import unittest

RECOVERY_DIR = Path(__file__).resolve().parent

CASES = [
    (
        "import_runtime.py",
        ["nonexistent.sqlite", "--expected-missing-parents", "0", "--app"],
    ),
    ("import_aa_missing.py", ["nonexistent.sqlite", "--app"]),
    ("import_platform_missing.py", ["nonexistent.sqlite", "--app"]),
    ("import_config_sources.py", ["nonexistent.sqlite", "--app"]),
    ("import_mirror_history.py", ["prepare", "nonexistent.sqlite", "--app"]),
]


class TestImportNoAbbrev(unittest.TestCase):
    def test_rejects_abbreviated_apply_flag(self) -> None:
        env = dict(os.environ, PYTHONDONTWRITEBYTECODE="1")
        for script_name, args in CASES:
            with self.subTest(script=script_name):
                script = RECOVERY_DIR / script_name
                proc = subprocess.run(
                    [sys.executable, "-B", str(script), *args],
                    env=env,
                    capture_output=True,
                    text=True,
                    check=False,
                )
                self.assertEqual(proc.returncode, 2, msg=proc.stderr)
                self.assertIn("unrecognized arguments: --app", proc.stderr)


if __name__ == "__main__":
    unittest.main()
