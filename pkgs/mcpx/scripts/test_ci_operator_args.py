"""Exercise MCPX operator parsing without any checkout, compiler or network."""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


class OperatorArgumentTests(unittest.TestCase):
    def reject(self, script, args, expected):
        with tempfile.TemporaryDirectory() as directory:
            result = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    str(Path(__file__).resolve().with_name(script)),
                    *args,
                ],
                cwd=directory,
                env={},
                text=True,
                capture_output=True,
                timeout=10,
            )
            self.assertEqual(result.returncode, 2, result.stderr)
            self.assertIn(expected, result.stderr)
            self.assertIn("usage:", result.stderr.lower())
            self.assertEqual(list(Path(directory).iterdir()), [])

    def test_installer_has_no_options_or_positionals(self):
        for arg in ("--typo", "extra"):
            with self.subTest(arg=arg):
                self.reject("ci-roc.py", [arg], arg)

    def test_plugin_modes_are_exact_and_exclusive(self):
        for args, expected in (
            ([], "choose --run-standalone or --check-e2e"),
            (["--run-st"], "unrecognized arguments: --run-st"),
            (["--check-e", "events"], "unrecognized arguments: --check-e"),
            (["--run-standalone", "extra"], "extra"),
            (["--run-standalone", "--run-standalone"], "duplicate --run-standalone"),
            (["--run-standalone", "--check-e2e", "events"], "--check-e2e"),
            (["--check-e2e", "a", "--check-e2e=b"], "duplicate --check-e2e"),
            (["--check-e2e"], "--check-e2e"),
            (["--check-e2e", ""], "--check-e2e"),
            (["--check-e2e="], "--check-e2e"),
            (["--check-e2e=--typo"], "--typo"),
        ):
            with self.subTest(args=args):
                self.reject("ci-plugin-suites.py", args, expected)


if __name__ == "__main__":
    unittest.main()
