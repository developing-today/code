#!/usr/bin/env python3
"""Unit tests for pkgs/id/scripts/generate_holistic_matrix.py (#3352 CLI + drift checks)."""

from __future__ import annotations

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
SCRIPT_PATH = SCRIPT_DIR / "generate_holistic_matrix.py"
REPO_ROOT = SCRIPT_DIR.parents[2]
DEFAULT_DOC = REPO_ROOT / "doc" / "holistic-platform-matrix-2026-12-31.md"

sys.path.insert(0, str(SCRIPT_DIR))
import generate_holistic_matrix as ghm  # noqa: E402


class TestGenerateHolisticMatrixCli(unittest.TestCase):
    def _run(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, "-I", str(SCRIPT_PATH), *args],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            check=False,
        )

    def test_help_exits_zero(self) -> None:
        res = self._run("--help")
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assertIn("--write", res.stdout)
        self.assertIn("--check", res.stdout)

    def test_unknown_flag_exits_two(self) -> None:
        res = self._run("--bogus-flag")
        self.assertEqual(res.returncode, 2)
        self.assertIn("unknown option", res.stderr)

    def test_positional_arg_exits_two(self) -> None:
        res = self._run("unexpected")
        self.assertEqual(res.returncode, 2)
        self.assertIn("unexpected positional", res.stderr)

    def test_missing_out_value_exits_two(self) -> None:
        res = self._run("--out")
        self.assertEqual(res.returncode, 2)
        self.assertIn("--out requires", res.stderr)

    def test_empty_out_equals_exits_two(self) -> None:
        res = self._run("--out=")
        self.assertEqual(res.returncode, 2)
        self.assertIn("--out= requires", res.stderr)

    def test_conflicting_write_and_check_exits_two(self) -> None:
        res = self._run("--write", "--check")
        self.assertEqual(res.returncode, 2)
        self.assertIn("mutually exclusive", res.stderr)

    def test_duplicate_check_exits_two(self) -> None:
        res = self._run("--check", "--check")
        self.assertEqual(res.returncode, 2)
        self.assertIn("duplicate option", res.stderr)

    def test_catalog_breakdown_matches_static_caps(self) -> None:
        breakdown = ghm.load_catalog_breakdown()
        self.assertEqual(breakdown["host"] + breakdown["client"], breakdown["total"])
        self.assertEqual(
            breakdown["request"]
            + breakdown["subscription"]
            + breakdown["event"]
            + breakdown["platform_module"],
            breakdown["host"],
        )
        self.assertEqual(
            breakdown["included"] + breakdown["excluded"], breakdown["host"]
        )
        self.assertGreaterEqual(breakdown["total"], 112)

    def test_default_path_remains_explicitly_checkable(self) -> None:
        self.assertEqual(ghm.parse_args(["--check"]).out_path, DEFAULT_DOC)
        self.assertEqual(ghm.parse_args(["--check"]).mode, "check")

    def test_fresh_report_matches_and_detects_drift(self) -> None:
        # The dated report is historical evidence, not a moving CI fixture.
        # The checked-out revision is the source of the generated report.
        with tempfile.TemporaryDirectory() as tmpdir:
            current = Path(tmpdir) / "current.md"
            res_write = self._run("--write", "--out", str(current))
            self.assertEqual(res_write.returncode, 0, res_write.stderr)
            self.assertIn("OK:", res_write.stdout)
            first = current.read_bytes()
            self.assertIn(b"Holistic Platform Integration Matrix", first)
            self.assertIn(b"Complete 1-by-1 App", first)
            self.assertIn(b"`tic-tac-toe`", first)
            res_ok = self._run("--check", "--out", str(current))
            self.assertEqual(res_ok.returncode, 0, res_ok.stderr)
            self.assertIn("OK:", res_ok.stdout)
            res_repeat = self._run("--write", "--out", str(current))
            self.assertEqual(res_repeat.returncode, 0, res_repeat.stderr)
            self.assertEqual(current.read_bytes(), first)

            drifted = Path(tmpdir) / "drifted.md"
            drifted.write_text("# stale\n", encoding="utf-8")
            res_drift = self._run("--check", "--out", str(drifted))
            self.assertEqual(res_drift.returncode, 1)
            self.assertIn("DRIFT:", res_drift.stderr)

            missing = Path(tmpdir) / "missing.md"
            res_missing = self._run("--check", "--out", str(missing))
            self.assertEqual(res_missing.returncode, 1)
            self.assertIn("DRIFT:", res_missing.stderr)


if __name__ == "__main__":
    unittest.main()
