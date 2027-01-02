#!/usr/bin/env python3
"""Tests for switchover.py. Oracle: the plan dict is the exact
NS change; invalid input is a usage error before any network."""

import subprocess
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import switchover  # noqa: E402

ZONE = "a" * 32
GOOD = [
    "--subzone",
    "ai.developing.today",
    "--parent-zone-id",
    ZONE,
    "--nameserver",
    "ada.ns.cloudflare.com",
    "--nameserver",
    "bob.ns.cloudflare.com",
]


class TestSwitchover(unittest.TestCase):
    def test_plan_is_exact_ns_change(self) -> None:
        args = switchover.parse_args(GOOD)
        self.assertEqual(
            switchover.plan(args),
            {
                "subzone": "ai.developing.today",
                "parent_zone_id": ZONE,
                "set_ns_records": ["ada.ns.cloudflare.com", "bob.ns.cloudflare.com"],
                "execute": False,
            },
        )

    def test_dry_run_default_exit_zero(self) -> None:
        proc = subprocess.run(
            [sys.executable, "-I", str(HERE / "switchover.py"), *GOOD],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertIn("dry-run", proc.stdout)

    def test_bad_subzone_and_single_ns_are_usage_errors(self) -> None:
        for argv in (
            [
                "--subzone",
                "example.com",
                "--parent-zone-id",
                ZONE,
                "--nameserver",
                "ada.ns.cloudflare.com",
                "--nameserver",
                "bob.ns.cloudflare.com",
            ],
            [
                "--subzone",
                "ai.developing.today",
                "--parent-zone-id",
                ZONE,
                "--nameserver",
                "ada.ns.cloudflare.com",
            ],
            [*GOOD, "--bogus"],
        ):
            proc = subprocess.run(
                [sys.executable, "-I", str(HERE / "switchover.py"), *argv],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 2, argv)


if __name__ == "__main__":
    unittest.main()
