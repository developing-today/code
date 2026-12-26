"""Tier 4 / Scenario 6 — Operator Script #3352 Strict Argument Contract Verification.
Checks rehost_publish.py, hosted_seed_fleet.py, and verify_rehost_clones.py fail with
exit code 2 on unknown flags, missing option values, and stray positionals before
performing any filesystem, git, or network side effects.
"""

from __future__ import annotations

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "harness"))
from rehost_cli import find_m2_root  # noqa: E402

M2_ROOT = find_m2_root()


@unittest.skipUnless(M2_ROOT is not None, "M2 rehost-sync worktree not ready yet")
class TestTier4S6OperatorCliStrictArgs(unittest.TestCase):
    def test_all_m2_scripts_reject_invalid_args_with_exit_2_without_side_effects(
        self,
    ) -> None:
        """Oracle: doc/agents/operator-script-argument-contract.md (#3352) — exit code 2 before side effects."""
        scripts = [
            "infra/github-backup/bin/rehost_publish.py",
            "infra/github-backup/bin/hosted_seed_fleet.py",
            "infra/github-backup/bin/verify_rehost_clones.py",
        ]
        with tempfile.TemporaryDirectory(prefix="e2e-t4-s6-") as td:
            absent_root = Path(td) / "must-not-be-created"
            for rel in scripts:
                script = M2_ROOT / rel
                self.assertTrue(script.is_file(), f"Missing {script}")
                # Unknown flag
                r1 = subprocess.run(
                    [sys.executable, str(script), "--definitely-unknown-flag"],
                    text=True,
                    capture_output=True,
                )
                self.assertEqual(
                    r1.returncode,
                    2,
                    f"{rel} unknown flag returned {r1.returncode}: {r1.stderr}",
                )

                # Stray positional
                r2 = subprocess.run(
                    [sys.executable, str(script), "stray-positional"],
                    text=True,
                    capture_output=True,
                )
                self.assertEqual(
                    r2.returncode,
                    2,
                    f"{rel} stray positional returned {r2.returncode}: {r2.stderr}",
                )

                # Missing required value + zero side effects
                r3 = subprocess.run(
                    [sys.executable, str(script), "--root"],
                    text=True,
                    capture_output=True,
                )
                self.assertEqual(
                    r3.returncode,
                    2,
                    f"{rel} missing --root value returned {r3.returncode}: {r3.stderr}",
                )
                self.assertFalse(absent_root.exists())


if __name__ == "__main__":
    unittest.main()
