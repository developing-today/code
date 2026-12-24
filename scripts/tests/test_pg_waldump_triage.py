"""pg_waldump triage invocation tests (#27144)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "pg_waldump_triage.py"
spec = importlib.util.spec_from_file_location("pg_waldump_triage", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

R = mod.WaldumpRequest


class WaldumpTest(unittest.TestCase):
    def test_filtered_argv_fixed_order(self):
        argv = mod.build_argv(
            R(
                "/wal/0001",
                relation=16384,
                block=7,
                fork="fsm",
                wait=True,
                stats="record",
            )
        )
        self.assertEqual(
            argv,
            [
                "pg_waldump",
                "-R",
                "16384",
                "-B",
                "7",
                "-F",
                "fsm",
                "-w",
                "-z",
                "record",
                "/wal/0001",
            ],
        )

    def test_block_without_relation_rejected(self):
        with self.assertRaises(ValueError):
            mod.build_argv(R("/wal/0001", block=7))

    def test_unknown_fork_and_stats_rejected(self):
        text = " ".join(mod.validate(R("/w", relation=1, fork="bogus", stats="bogus")))
        self.assertIn("fork", text)
        self.assertIn("stats", text)

    def test_quiet_stats_conflict(self):
        self.assertTrue(mod.validate(R("/w", quiet=True, stats="relation")))

    def test_save_fullpage_requires_absolute_tmpdir(self):
        self.assertTrue(mod.validate(R("/w", save_fullpage=True)))
        self.assertTrue(mod.validate(R("/w", save_fullpage=True, tmpdir="relative")))
        self.assertEqual(
            mod.validate(R("/w", save_fullpage=True, tmpdir="/tmp/triage")), []
        )

    def test_fullpage_tar_path_deterministic(self):
        req = R(
            "/wal/000000010000000000000001", save_fullpage=True, tmpdir="/tmp/triage/"
        )
        self.assertEqual(
            mod.fullpage_tar_path(req),
            "/tmp/triage/pg_waldump-fullpage-000000010000000000000001.tar",
        )
        self.assertIn("--save-fullpage", mod.build_argv(req))


if __name__ == "__main__":
    unittest.main()
