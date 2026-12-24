"""Tests that recovery importer CLIs reject abbreviated flags such as --app.

oracle: Python argparse with allow_abbrev=False exits with status 2 and emits
"unrecognized arguments" on stderr before attempting to open any candidate file
or resolve credentials.
"""

import subprocess
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
NONEXISTENT = str(HERE / "__nonexistent_candidate_must_not_be_opened__")


class ImportNoAbbrevTests(unittest.TestCase):
    """Verify all five recovery importers reject abbreviated --apply (--app)."""

    CASES = [
        ("import_runtime.py", ["--expected-missing-parents", "0", NONEXISTENT, "--app"]),
        ("import_aa_missing.py", [NONEXISTENT, "--app"]),
        ("import_platform_missing.py", [NONEXISTENT, "--app"]),
        ("import_config_sources.py", [NONEXISTENT, "--app"]),
        ("import_mirror_history.py", ["verify", NONEXISTENT, "--app"]),
    ]

    def test_abbreviated_apply_rejected(self):
        # oracle: each script exits 2 with an argparse usage error mentioning
        # "unrecognized arguments: --app", never opening the nonexistent path.
        for script_name, args in self.CASES:
            with self.subTest(script=script_name):
                script = HERE / script_name
                proc = subprocess.run(
                    [sys.executable, "-B", str(script), *args],
                    capture_output=True,
                    text=True,
                    timeout=30,
                )
                self.assertEqual(
                    proc.returncode,
                    2,
                    f"{script_name} exited {proc.returncode}; stdout={proc.stdout!r} stderr={proc.stderr!r}",
                )
                self.assertIn("unrecognized arguments", proc.stderr)
                self.assertIn("--app", proc.stderr)
                self.assertNotIn("FileNotFoundError", proc.stderr)
                self.assertNotIn("No such file", proc.stderr)


if __name__ == "__main__":
    unittest.main()
