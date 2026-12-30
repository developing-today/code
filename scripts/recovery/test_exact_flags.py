"""Recovery operators accept only exact option spellings (#29546).

Oracle: argparse expands unique prefixes by default, so a typo such as `--app`
would turn a dry run into a write. Each operator must instead exit 2 naming the
unknown option, before it reads its input. The input path does not exist, so a
run that got past parsing fails with a missing-file error and not exit 2.
"""

import pathlib
import subprocess
import sys
import unittest

HERE = pathlib.Path(__file__).resolve().parent
MISSING = "/nonexistent/recovery-input"

IMPORTERS = {
    "import_aa_missing.py": [MISSING],
    "import_config_sources.py": [MISSING],
    "import_mirror_history.py": ["run", MISSING],
    "import_platform_missing.py": [MISSING],
    "import_runtime.py": [MISSING, "--expected-missing-parents", "0"],
}


def run(script, *args):
    return subprocess.run(
        [sys.executable, "-B", str(HERE / script), *args],
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )


class ExactFlagTests(unittest.TestCase):
    def test_abbreviated_apply_is_a_usage_error(self):
        for script, args in IMPORTERS.items():
            for typo in ("--a", "--app", "--appl"):
                with self.subTest(script=script, flag=typo):
                    result = run(script, *args, typo)
                    self.assertEqual(result.returncode, 2, result.stderr)
                    self.assertIn(f"unrecognized arguments: {typo}", result.stderr)

    def test_every_recovery_parser_disables_abbreviations(self):
        for path in sorted(HERE.glob("*.py")):
            if path.name.startswith("test_"):
                continue
            source = path.read_text()
            with self.subTest(script=path.name):
                self.assertEqual(
                    source.count("ArgumentParser("),
                    source.count("allow_abbrev=False"),
                )


if __name__ == "__main__":
    unittest.main()
